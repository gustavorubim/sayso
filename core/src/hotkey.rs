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
use crate::mouse::{self, Button};
use crate::rpc;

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
pub const SLOTS: usize = 5;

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
    mouse: mouse::Watcher,
    slots: [Option<Trigger>; SLOTS],
    /// While paused, when to stop waiting and take the shortcuts back.
    paused_until: Option<Instant>,
}

impl Registered {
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
        let _ = self.mouse.watch(Vec::new());
    }

    fn resume(&mut self) {
        if self.paused_until.take().is_none() {
            return;
        }
        for trigger in self.slots.into_iter().flatten() {
            if let Trigger::Key(hotkey) = trigger {
                if let Err(e) = self.register(hotkey, &hotkey.to_string()) {
                    rpc::emit("hotkey-error", e);
                }
            }
        }
        if let Err(e) = self.watch_mouse() {
            rpc::emit("hotkey-error", e);
        }
    }

    fn slot_of(&self, matches: impl Fn(&Trigger) -> bool) -> Option<usize> {
        self.slots.iter().position(|t| t.as_ref().is_some_and(&matches))
    }
}

pub fn run(app: Arc<App>, commands: Receiver<HotkeyCmd>) -> ! {
    let manager = match GlobalHotKeyManager::new() {
        Ok(m) => Some(m),
        Err(e) => {
            eprintln!("global hotkeys unavailable: {e}");
            None
        }
    };
    let (mouse_tx, mouse_events) = std::sync::mpsc::channel();
    let mut registered = Registered {
        manager,
        mouse: mouse::Watcher::new(mouse_tx),
        slots: [None; SLOTS],
        paused_until: None,
    };

    let shortcuts = app.settings.lock().unwrap().shortcuts();
    for (slot, shortcut) in shortcuts.into_iter().enumerate() {
        if let Some(shortcut) = shortcut {
            if let Err(e) = registered.set(slot, Some(&shortcut)) {
                rpc::emit("hotkey-error", e);
            }
        }
    }

    let events = GlobalHotKeyEvent::receiver();
    loop {
        pump();

        while let Ok((button, pressed)) = mouse_events.try_recv() {
            if let Some(slot) = registered.slot_of(|t| *t == Trigger::Mouse(button)) {
                app.on_hotkey(slot, pressed);
            }
        }
        while let Ok(event) = events.try_recv() {
            let same = |t: &Trigger| matches!(t, Trigger::Key(k) if k.id() == event.id);
            if let Some(slot) = registered.slot_of(same) {
                app.on_hotkey(slot, event.state == HotKeyState::Pressed);
            }
        }

        if registered.paused_until.is_some_and(|end| Instant::now() >= end) {
            registered.resume();
        }
        while let Ok(cmd) = commands.try_recv() {
            match cmd {
                HotkeyCmd::Set(slot, shortcut, reply) => {
                    let _ = reply.send(registered.set(slot, shortcut.as_deref()));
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
}
