//! Global shortcuts with press *and* release events (needed for hold-to-talk).
//!
//! Hotkeys must be registered and pumped on one thread — the main thread on
//! macOS — so this module owns the main thread for the life of the process.
//!
//! A shortcut is a key combination (`Ctrl+Shift+Space`) or a mouse button (`MouseBack`). There
//! is one slot for each thing a shortcut can do.

use std::str::FromStr;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};

use crate::app::App;
use crate::keyboard;
use crate::mouse::{self, Button};

/// Dictate, and write the usual way (see `Settings::output`).
pub const PASTE: usize = 0;
/// The same, tidied by a language model first.
pub const PASTE_REWRITE: usize = 1;
/// Write down what the computer is playing.
pub const CAPTURE: usize = 2;
/// Dictate, and type the text key by key.
pub const TYPE: usize = 3;
/// The same, tidied by a language model first.
pub const TYPE_REWRITE: usize = 4;
/// Throw away what is being recorded or written.
pub const CANCEL: usize = 5;
/// Write the last dictation once more.
pub const AGAIN: usize = 6;
pub const SLOTS: usize = 7;

/// Shortcuts come back by themselves this long after a pause, in case nobody ends it.
const LONGEST_PAUSE: Duration = Duration::from_secs(60);

pub enum HotkeyCmd {
    /// Register `shortcut` in a slot, or clear the slot with `None`. The result is sent back.
    Set(usize, Option<String>, Sender<Result<(), String>>),
    /// Let go of every shortcut (`true`), so the interface can see the keys while a new one is
    /// being recorded, or take them back (`false`). Answers when done.
    Pause(bool, Sender<()>),
}

/// What sets off a shortcut.
#[derive(Clone, Copy, Debug)]
pub enum Trigger {
    Key(HotKey),
    Mouse(Button),
}

impl PartialEq for Trigger {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Trigger::Key(a), Trigger::Key(b)) => a.id() == b.id(),
            (Trigger::Mouse(a), Trigger::Mouse(b)) => a == b,
            _ => false,
        }
    }
}

pub fn parse(shortcut: &str) -> Result<Trigger, String> {
    if let Some(button) = mouse::parse(shortcut) {
        return Ok(Trigger::Mouse(button));
    }
    HotKey::from_str(shortcut)
        .map(Trigger::Key)
        .map_err(|e| format!("\"{shortcut}\" is not a usable shortcut: {e}"))
}

struct Registered {
    manager: Option<GlobalHotKeyManager>,
    /// Hears the same keys when another program keeps them from `manager`.
    keyboard: keyboard::Watcher,
    key_events: Receiver<(u32, bool)>,
    mouse: mouse::Watcher,
    mouse_events: Receiver<(Button, bool)>,
    slots: [Option<Trigger>; SLOTS],
    /// While paused, when to stop waiting and take the shortcuts back.
    paused_until: Option<Instant>,
    /// Which shortcuts could not be registered, and why, since the last look. `None` for one
    /// that works (again).
    outcomes: Vec<(usize, Option<String>)>,
}

impl Registered {
    fn new() -> Self {
        let manager = match GlobalHotKeyManager::new() {
            Ok(m) => Some(m),
            Err(e) => {
                eprintln!("global hotkeys unavailable: {e}");
                None
            }
        };
        let (key_tx, key_events) = std::sync::mpsc::channel();
        let (mouse_tx, mouse_events) = std::sync::mpsc::channel();
        Self {
            manager,
            keyboard: keyboard::Watcher::new(key_tx),
            key_events,
            mouse: mouse::Watcher::new(mouse_tx),
            mouse_events,
            slots: [None; SLOTS],
            paused_until: None,
            outcomes: Vec::new(),
        }
    }

    /// What was pressed (`true`) and released since the last call, by slot.
    fn take_events(&self) -> Vec<(usize, bool)> {
        let key = |id: u32| self.slot_of(|t| matches!(t, Trigger::Key(k) if k.id() == id));
        let button = |b: Button| self.slot_of(|t| *t == Trigger::Mouse(b));
        let mut events = Vec::new();
        for (b, pressed) in self.mouse_events.try_iter() {
            events.extend(button(b).map(|slot| (slot, pressed)));
        }
        for (id, pressed) in self.key_events.try_iter() {
            events.extend(key(id).map(|slot| (slot, pressed)));
        }
        for event in GlobalHotKeyEvent::receiver().try_iter() {
            events.extend(key(event.id).map(|slot| (slot, event.state == HotKeyState::Pressed)));
        }
        events
    }

    fn set(&mut self, slot: usize, shortcut: Option<&str>) -> Result<(), String> {
        self.resume();
        let wanted = shortcut.map(parse).transpose()?;
        let old = self.slots[slot];
        if old == wanted {
            return Ok(());
        }
        if let Some(Trigger::Key(hotkey)) = wanted {
            self.register(hotkey, shortcut.unwrap_or_default())?;
        }
        self.slots[slot] = wanted;
        if let Err(e) = self.watch_mouse() {
            self.slots[slot] = old;
            let _ = self.watch_mouse();
            return Err(e);
        }
        if let Some(Trigger::Key(hotkey)) = old {
            self.unregister(hotkey);
        }
        self.watch_keyboard();
        Ok(())
    }

    fn register(&self, hotkey: HotKey, name: &str) -> Result<(), String> {
        self.manager
            .as_ref()
            .ok_or("Global shortcuts are not available in this session (on Linux, Wayland is not supported yet).")?
            .register(hotkey)
            .map_err(|e| format!("Could not register {name}. Another app may be using it. ({e})"))
    }

    fn unregister(&self, hotkey: HotKey) {
        if let Some(manager) = &self.manager {
            let _ = manager.unregister(hotkey);
        }
    }

    fn watch_keyboard(&mut self) {
        let keys = self.slots.iter().filter_map(|t| match t {
            Some(Trigger::Key(hotkey)) => Some(*hotkey),
            _ => None,
        });
        self.keyboard.watch(keys.collect());
    }

    fn watch_mouse(&mut self) -> Result<(), String> {
        let buttons = self.slots.iter().filter_map(|t| match t {
            Some(Trigger::Mouse(button)) => Some(*button),
            _ => None,
        });
        self.mouse.watch(buttons.collect())
    }

    fn pause(&mut self) {
        if self.paused_until.replace(Instant::now() + LONGEST_PAUSE).is_some() {
            return;
        }
        for trigger in self.slots.into_iter().flatten() {
            if let Trigger::Key(hotkey) = trigger {
                self.unregister(hotkey);
            }
        }
        self.keyboard.watch(Vec::new());
        let _ = self.mouse.watch(Vec::new());
    }

    fn resume(&mut self) {
        if self.paused_until.take().is_none() {
            return;
        }
        self.watch_keyboard();
        let mouse = self.watch_mouse().err();
        for (slot, trigger) in self.slots.into_iter().enumerate() {
            let outcome = match trigger {
                Some(Trigger::Key(hotkey)) => self.register(hotkey, &hotkey.to_string()).err(),
                Some(Trigger::Mouse(_)) => mouse.clone(),
                None => continue,
            };
            self.outcomes.push((slot, outcome));
        }
    }

    fn slot_of(&self, matches: impl Fn(&Trigger) -> bool) -> Option<usize> {
        self.slots.iter().position(|t| t.as_ref().is_some_and(&matches))
    }
}

pub fn run(app: Arc<App>, commands: Receiver<HotkeyCmd>) -> ! {
    let mut registered = Registered::new();
    let shortcuts = app.settings.lock().unwrap().shortcuts();
    for (slot, shortcut) in shortcuts.into_iter().enumerate() {
        if let Some(shortcut) = shortcut {
            if let Err(e) = registered.set(slot, Some(&shortcut)) {
                registered.outcomes.push((slot, Some(e)));
            }
        }
    }

    loop {
        for (slot, problem) in registered.outcomes.drain(..) {
            app.set_problem(&format!("shortcut-{slot}"), problem);
        }
        pump();
        for (slot, pressed) in registered.take_events() {
            app.on_hotkey(slot, pressed);
        }
        if registered.paused_until.is_some_and(|end| Instant::now() >= end) {
            registered.resume();
        }
        while let Ok(cmd) = commands.try_recv() {
            match cmd {
                HotkeyCmd::Set(slot, shortcut, reply) => {
                    let result = registered.set(slot, shortcut.as_deref());
                    if result.is_ok() {
                        registered.outcomes.push((slot, None));
                    }
                    let _ = reply.send(result);
                }
                HotkeyCmd::Pause(paused, reply) => {
                    if paused {
                        registered.pause();
                    } else {
                        registered.resume();
                    }
                    let _ = reply.send(());
                }
            }
        }
    }
}

/// Lets the OS deliver hotkey messages, then yields for a few milliseconds.
#[cfg(windows)]
fn pump() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, PeekMessageW, TranslateMessage, MSG, PM_REMOVE,
    };
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    std::thread::sleep(std::time::Duration::from_millis(8));
}

#[cfg(target_os = "macos")]
fn pump() {
    use core_foundation::runloop::{kCFRunLoopDefaultMode, CFRunLoop};
    CFRunLoop::run_in_mode(
        unsafe { kCFRunLoopDefaultMode },
        std::time::Duration::from_millis(10),
        false,
    );
}

#[cfg(not(any(windows, target_os = "macos")))]
fn pump() {
    // X11: global-hotkey listens on its own thread.
    std::thread::sleep(std::time::Duration::from_millis(8));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_shortcuts_built_by_the_ui() {
        for s in [
            "Ctrl+Shift+Space",
            "Alt+Space",
            "Ctrl+Alt+Space",
            "Ctrl+Alt+KeyD",
            "Super+Shift+F9",
            "Ctrl+Digit1",
            "F8",
            // What small programmable keypads can be set to send.
            "F13",
            "F24",
            "Ctrl+Shift+F13",
            "Pause",
            "ScrollLock",
            "Insert",
            "AudioVolumeUp",
            "AudioVolumeDown",
            "AudioVolumeMute",
            "MediaPlayPause",
            "MediaStop",
            "MediaTrackNext",
            "MediaTrackPrevious",
            "BrowserHome",
            "LaunchMail",
            "MouseBack",
        ] {
            assert!(parse(s).is_ok(), "{s} should parse");
        }
        assert!(parse("Ctrl+Shift").is_err());
        assert!(parse("").is_err());
    }

    #[test]
    fn shortcuts_are_compared_by_what_sets_them_off() {
        let same = |a: &str, b: &str| parse(a).unwrap() == parse(b).unwrap();
        assert!(same("Ctrl+Shift+Space", "Shift+Ctrl+Space"));
        assert!(same("MouseBack", "MouseBack"));
        assert!(!same("Ctrl+Shift+Space", "Ctrl+Alt+Space"));
        assert!(!same("MouseBack", "MouseForward"));
        assert!(!same("MouseBack", "BrowserBack"));
    }

    /// Some programs take every key while they are in front, and Windows then keeps quiet about
    /// registered shortcuts. Version 0.7.0 went deaf behind them.
    ///
    /// Presses a real (simulated) F24, so it needs a desktop session. CI runs it on Windows:
    /// `cargo test on_a_desktop -- --ignored --test-threads=1`
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn shortcuts_work_behind_a_program_that_takes_every_key_on_a_desktop() {
        use greedy::{press, Greedy};

        crate::rpc::set_quiet(true);
        let mut registered = Registered::new();
        registered.set(TYPE_REWRITE, Some("F24")).unwrap();
        let events = |registered: &Registered| {
            let mut seen = Vec::new();
            let end = Instant::now() + Duration::from_millis(400);
            while Instant::now() < end {
                pump();
                seen.extend(registered.take_events());
            }
            seen
        };
        let (down, up) = ((TYPE_REWRITE, true), (TYPE_REWRITE, false));

        // Registered with Windows only, the shortcut is lost. This is what the test is about: if
        // it ever fails here, the stand-in no longer behaves like such a program.
        registered.keyboard.watch(Vec::new());
        let other = Greedy::start();
        press(true);
        press(false);
        assert_eq!(events(&registered), [], "the stand-in should have taken the key");
        assert_eq!(other.taken(), 2);
        drop(other);

        registered.watch_keyboard();
        press(true);
        assert_eq!(events(&registered), [down], "nothing in the way");
        press(false);
        assert_eq!(events(&registered), [up], "nothing in the way");

        // The other program comes to the front and is now asked first.
        let other = Greedy::start();
        std::thread::sleep(Duration::from_millis(1200));
        press(true);
        assert_eq!(events(&registered), [down], "behind a program that takes every key");
        press(false);
        assert_eq!(events(&registered), [up], "behind a program that takes every key");
        assert_eq!(other.taken(), 0, "the shortcut also reached the other program");

        // While a new shortcut is recorded, the key must reach the window instead.
        registered.pause();
        press(true);
        press(false);
        assert_eq!(events(&registered), [], "paused");
        assert_eq!(other.taken(), 2, "paused");
        registered.resume();
        press(true);
        press(false);
        assert_eq!(events(&registered), [down, up], "resumed");
    }

    /// Stands in for a program that takes every key. It takes only F24, so that running the
    /// tests does not get in anyone's way.
    #[cfg(windows)]
    mod greedy {
        use std::sync::atomic::{AtomicUsize, Ordering};

        use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
        use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows_sys::Win32::System::Threading::GetCurrentThreadId;
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{keybd_event, KEYEVENTF_KEYUP, VK_F24};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            CallNextHookEx, GetMessageW, PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx, KBDLLHOOKSTRUCT,
            MSG, WH_KEYBOARD_LL, WM_QUIT,
        };

        static TAKEN: AtomicUsize = AtomicUsize::new(0);

        pub struct Greedy(u32);

        impl Greedy {
            pub fn start() -> Self {
                TAKEN.store(0, Ordering::SeqCst);
                let (tx, rx) = std::sync::mpsc::channel();
                std::thread::spawn(move || unsafe {
                    let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(take), GetModuleHandleW(std::ptr::null()), 0);
                    assert!(!hook.is_null());
                    tx.send(GetCurrentThreadId()).unwrap();
                    let mut msg: MSG = std::mem::zeroed();
                    while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {}
                    UnhookWindowsHookEx(hook);
                });
                Self(rx.recv().unwrap())
            }

            pub fn taken(&self) -> usize {
                TAKEN.load(Ordering::SeqCst)
            }
        }

        impl Drop for Greedy {
            fn drop(&mut self) {
                unsafe { PostThreadMessageW(self.0, WM_QUIT, 0, 0) };
            }
        }

        unsafe extern "system" fn take(code: i32, message: WPARAM, data: LPARAM) -> LRESULT {
            if code == 0 && (*(data as *const KBDLLHOOKSTRUCT)).vkCode == VK_F24 as u32 {
                TAKEN.fetch_add(1, Ordering::SeqCst);
                return 1;
            }
            CallNextHookEx(std::ptr::null_mut(), code, message, data)
        }

        pub fn press(down: bool) {
            unsafe { keybd_event(VK_F24 as u8, 0, if down { 0 } else { KEYEVENTF_KEYUP }, 0) };
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }
}
