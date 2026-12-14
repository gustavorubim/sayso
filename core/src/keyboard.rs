//! Keeps keyboard shortcuts working while another program takes every key.
//!
//! Windows hands a registered shortcut over only if no keyboard hook took the key first. Some
//! programs hook the keyboard while they are in front and keep everything that is typed, and
//! then registered shortcuts are never heard from. So the shortcut keys are also watched with
//! a low-level hook here. The newest hook is asked first, so this one is renewed all the time.
//!
//! The hook sees every key, so it does as little as possible: it compares the key with the
//! shortcuts and passes everything else on. Nothing that is typed is kept or written down.
//!
//! Other systems have no such problem, and `Watcher` does nothing there.

pub use platform::Watcher;

#[cfg(not(windows))]
mod platform {
    use std::sync::mpsc::Sender;

    use global_hotkey::hotkey::HotKey;

    pub struct Watcher;

    impl Watcher {
        pub fn new(_: Sender<(u32, bool)>) -> Self {
            Self
        }

        pub fn watch(&mut self, _: Vec<HotKey>) {}
    }
}

#[cfg(windows)]
mod platform {
    use std::cell::RefCell;
    use std::sync::mpsc::{self, Sender};
    use std::thread::JoinHandle;
    use std::time::{Duration, Instant};

    use global_hotkey::hotkey::{HotKey, Modifiers};
    use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Threading::{
        GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL,
    };
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, GetMessageW, PeekMessageW, PostThreadMessageW, SetTimer, SetWindowsHookExW,
        UnhookWindowsHookEx, HC_ACTION, HHOOK, KBDLLHOOKSTRUCT, MSG, PM_NOREMOVE, WH_KEYBOARD_LL, WM_KEYDOWN, WM_QUIT,
        WM_SYSKEYDOWN, WM_TIMER,
    };

    /// How often the hook is renewed, to get back in front of a program that hooked later.
    const RENEW_MS: u32 = 500;

    /// A modifier key not heard from for this long may have been let go while another program
    /// was taking the keys. A key that really is held repeats many times a second.
    const STALE: Duration = Duration::from_secs(5);

    const MODIFIER_KEYS: [(u32, Modifiers); 8] = [
        (0xA0, Modifiers::SHIFT),
        (0xA1, Modifiers::SHIFT),
        (0xA2, Modifiers::CONTROL),
        (0xA3, Modifiers::CONTROL),
        (0xA4, Modifiers::ALT),
        (0xA5, Modifiers::ALT),
        (0x5B, Modifiers::META),
        (0x5C, Modifiers::META),
    ];

    /// Keeps the watched keys in step with the settings.
    pub struct Watcher {
        events: Sender<(u32, bool)>,
        keys: Vec<HotKey>,
        hook: Option<Hook>,
    }

    impl Watcher {
        /// `events` gets a hotkey's id with `true` for each press and `false` for each release.
        pub fn new(events: Sender<(u32, bool)>) -> Self {
            Self {
                events,
                keys: Vec::new(),
                hook: None,
            }
        }

        /// Watches exactly these. A failure is not fatal: they are registered as well.
        pub fn watch(&mut self, keys: Vec<HotKey>) {
            if keys == self.keys {
                return;
            }
            self.hook = None; // stops the old one first
            if !keys.is_empty() {
                match Hook::start(&keys, self.events.clone()) {
                    Ok(hook) => self.hook = Some(hook),
                    Err(e) => eprintln!("could not watch the keyboard: {e}"),
                }
            }
            self.keys = keys;
        }
    }

    struct Wanted {
        vk: u32,
        modifiers: Modifiers,
        id: u32,
    }

    /// What to do with a key.
    #[derive(Debug, PartialEq)]
    pub enum Verdict {
        /// Not a shortcut: pass it on.
        Pass,
        /// A shortcut went down or up.
        Take(u32, bool),
        /// A shortcut that is being held repeats.
        Repeat,
    }

    /// Decides which keys are shortcuts.
    pub struct Matcher {
        wanted: Vec<Wanted>,
        /// Keys that went down as a shortcut, with its id.
        held: Vec<(u32, u32)>,
        /// When each of `MODIFIER_KEYS` was last reported as down. `GetAsyncKeyState` alone will
        /// not do: it does not know about keys that another program took.
        modifiers: [Option<Instant>; MODIFIER_KEYS.len()],
    }

    impl Matcher {
        pub fn new(keys: &[HotKey]) -> Self {
            let wanted = keys.iter().filter_map(|key| {
                Some(Wanted {
                    vk: virtual_key(key)?,
                    modifiers: key.mods,
                    id: key.id(),
                })
            });
            Self {
                wanted: wanted.collect(),
                held: Vec::new(),
                modifiers: [None; MODIFIER_KEYS.len()],
            }
        }

        /// `is_down` is what the system believes about a key.
        pub fn on_key(&mut self, vk: u32, down: bool, now: Instant, is_down: impl Fn(u32) -> bool) -> Verdict {
            if let Some(i) = MODIFIER_KEYS.iter().position(|(key, _)| *key == vk) {
                self.modifiers[i] = down.then_some(now);
                return Verdict::Pass;
            }
            let held = self.held.iter().position(|(key, _)| *key == vk);
            match (held, down) {
                (Some(_), true) => Verdict::Repeat,
                (Some(i), false) => Verdict::Take(self.held.swap_remove(i).1, false),
                // A release whose press came before the hook belongs to another app.
                (None, false) => Verdict::Pass,
                (None, true) => {
                    let mut modifiers = Modifiers::empty();
                    for (seen, (key, modifier)) in self.modifiers.iter().zip(MODIFIER_KEYS) {
                        if seen.is_some_and(|at| now.duration_since(at) < STALE || is_down(key)) {
                            modifiers |= modifier;
                        }
                    }
                    match self.wanted.iter().find(|w| w.vk == vk && w.modifiers == modifiers) {
                        Some(wanted) => {
                            self.held.push((vk, wanted.id));
                            Verdict::Take(wanted.id, true)
                        }
                        None => Verdict::Pass,
                    }
                }
            }
        }
    }

    struct Watched {
        matcher: Matcher,
        events: Sender<(u32, bool)>,
    }

    thread_local! {
        // The system calls the hook on the thread that installed it.
        static WATCHED: RefCell<Option<Watched>> = const { RefCell::new(None) };
    }

    struct Hook {
        thread_id: u32,
        thread: Option<JoinHandle<()>>,
    }

    impl Hook {
        fn start(keys: &[HotKey], events: Sender<(u32, bool)>) -> Result<Self, String> {
            let matcher = Matcher::new(keys);
            let (ready_tx, ready_rx) = mpsc::channel();
            let thread = std::thread::Builder::new()
                .name("keyboard".into())
                .spawn(move || run(Watched { matcher, events }, ready_tx))
                .map_err(|e| e.to_string())?;
            let thread_id = ready_rx.recv().map_err(|e| e.to_string())??;
            Ok(Self {
                thread_id,
                thread: Some(thread),
            })
        }
    }

    impl Drop for Hook {
        fn drop(&mut self) {
            unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, 0, 0) };
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
        }
    }

    fn is_down(vk: u32) -> bool {
        unsafe { GetAsyncKeyState(vk as i32) < 0 }
    }

    fn install() -> HHOOK {
        unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), GetModuleHandleW(std::ptr::null()), 0) }
    }

    fn run(mut watched: Watched, ready: Sender<Result<u32, String>>) {
        let now = Instant::now();
        for (seen, (key, _)) in watched.matcher.modifiers.iter_mut().zip(MODIFIER_KEYS) {
            *seen = is_down(key).then_some(now);
        }
        WATCHED.set(Some(watched));
        unsafe {
            // Recognition keeps every core busy; without this typing would stutter.
            SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
            // Creates the message queue, so a WM_QUIT sent right away is not lost.
            let mut msg: MSG = std::mem::zeroed();
            PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_NOREMOVE);

            let mut hook = install();
            if hook.is_null() {
                let _ = ready.send(Err(std::io::Error::last_os_error().to_string()));
                return;
            }
            let _ = ready.send(Ok(GetCurrentThreadId()));
            SetTimer(std::ptr::null_mut(), 0, RENEW_MS, None);
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                if msg.message == WM_TIMER {
                    // The new one first, so that no key slips through in between.
                    let renewed = install();
                    if !renewed.is_null() {
                        UnhookWindowsHookEx(hook);
                        hook = renewed;
                    }
                }
            }
            UnhookWindowsHookEx(hook);
        }
        // Turned off while a key was down: its release will not be seen any more.
        if let Some(watched) = WATCHED.take() {
            for (_, id) in watched.matcher.held {
                let _ = watched.events.send((id, false));
            }
        }
    }

    unsafe extern "system" fn on_key(code: i32, message: WPARAM, data: LPARAM) -> LRESULT {
        if code == HC_ACTION as i32 {
            let vk = (*(data as *const KBDLLHOOKSTRUCT)).vkCode;
            let down = matches!(message as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            let verdict = WATCHED.with(|watched| {
                // Never wait or panic in here: `mask_menu_keys` can bring the system back in.
                let Ok(mut watched) = watched.try_borrow_mut() else {
                    return Verdict::Pass;
                };
                let Some(w) = watched.as_mut() else {
                    return Verdict::Pass;
                };
                let verdict = w.matcher.on_key(vk, down, Instant::now(), is_down);
                if let Verdict::Take(id, pressed) = verdict {
                    let _ = w.events.send((id, pressed));
                }
                verdict
            });
            if verdict != Verdict::Pass {
                if matches!(verdict, Verdict::Take(_, true)) {
                    mask_menu_keys();
                }
                return 1; // keep it from every other program
            }
        }
        CallNextHookEx(std::ptr::null_mut(), code, message, data)
    }

    /// Alt or Win pressed and released with nothing in between opens a menu. The key in between
    /// was just taken, so press one that means nothing instead.
    fn mask_menu_keys() {
        const UNASSIGNED: u16 = 0xE8;
        if ![0xA4, 0xA5, 0x5B, 0x5C].into_iter().any(is_down) {
            return;
        }
        let key = |flags| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: UNASSIGNED,
                    wScan: 0,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        let inputs = [key(0), key(KEYEVENTF_KEYUP)];
        unsafe { SendInput(2, inputs.as_ptr(), std::mem::size_of::<INPUT>() as i32) };
    }

    /// The Windows key code for a shortcut's key, the same one it is registered with.
    pub fn virtual_key(hotkey: &HotKey) -> Option<u32> {
        let name = hotkey.key.to_string();
        let number = |prefix: &str| name.strip_prefix(prefix)?.parse::<u32>().ok();
        if let Some(letter) = name.strip_prefix("Key").filter(|l| l.len() == 1) {
            return Some(letter.as_bytes()[0] as u32);
        }
        if let Some(digit) = number("Digit") {
            return Some(0x30 + digit);
        }
        if let Some(digit) = number("Numpad") {
            return Some(0x60 + digit);
        }
        if let Some(n) = number("F").filter(|n| (1..=24).contains(n)) {
            return Some(0x6F + n);
        }
        Some(match name.as_str() {
            // With Ctrl, the Pause key reports itself as Break.
            "Pause" if hotkey.mods.contains(Modifiers::CONTROL) => 0x03,
            "Pause" => 0x13,
            "Backspace" => 0x08,
            "Tab" => 0x09,
            "Enter" | "NumpadEnter" => 0x0D,
            "CapsLock" => 0x14,
            "Space" => 0x20,
            "PageUp" => 0x21,
            "PageDown" => 0x22,
            "End" => 0x23,
            "Home" => 0x24,
            "ArrowLeft" => 0x25,
            "ArrowUp" => 0x26,
            "ArrowRight" => 0x27,
            "ArrowDown" => 0x28,
            "PrintScreen" => 0x2C,
            "Insert" => 0x2D,
            "Delete" => 0x2E,
            "ContextMenu" => 0x5D,
            "NumpadMultiply" => 0x6A,
            "NumpadAdd" => 0x6B,
            "NumpadSubtract" => 0x6D,
            "NumpadDecimal" => 0x6E,
            "NumpadDivide" => 0x6F,
            "NumLock" => 0x90,
            "ScrollLock" => 0x91,
            "BrowserBack" => 0xA6,
            "BrowserForward" => 0xA7,
            "BrowserRefresh" => 0xA8,
            "BrowserStop" => 0xA9,
            "BrowserSearch" => 0xAA,
            "BrowserFavorites" => 0xAB,
            "BrowserHome" => 0xAC,
            "AudioVolumeMute" => 0xAD,
            "AudioVolumeDown" => 0xAE,
            "AudioVolumeUp" => 0xAF,
            "MediaTrackNext" => 0xB0,
            "MediaTrackPrevious" => 0xB1,
            "MediaStop" => 0xB2,
            "MediaPlayPause" => 0xB3,
            "LaunchMail" => 0xB4,
            "MediaSelect" => 0xB5,
            "LaunchApp1" => 0xB6,
            "LaunchApp2" => 0xB7,
            "Semicolon" => 0xBA,
            "Equal" => 0xBB,
            "Comma" => 0xBC,
            "Minus" => 0xBD,
            "Period" => 0xBE,
            "Slash" => 0xBF,
            "Backquote" => 0xC0,
            "BracketLeft" => 0xDB,
            "Backslash" => 0xDC,
            "BracketRight" => 0xDD,
            "Quote" => 0xDE,
            "IntlBackslash" => 0xE2,
            // Anything rarer still works as a registered shortcut.
            _ => return None,
        })
    }
}

#[cfg(all(test, windows))]
mod tests {
    use std::str::FromStr;
    use std::time::{Duration, Instant};

    use global_hotkey::hotkey::HotKey;

    use super::platform::{virtual_key, Matcher, Verdict};

    const CTRL: u32 = 0xA2;
    const SHIFT: u32 = 0xA0;
    const SPACE: u32 = 0x20;
    const F13: u32 = 0x7C;

    fn key(shortcut: &str) -> HotKey {
        HotKey::from_str(shortcut).unwrap()
    }

    #[test]
    fn takes_a_shortcut_and_nothing_else() {
        let f13 = key("F13");
        let mut m = Matcher::new(&[f13]);
        let now = Instant::now();
        let mut press = |vk, down| m.on_key(vk, down, now, |_| false);
        assert_eq!(press(F13, true), Verdict::Take(f13.id(), true));
        assert_eq!(press(F13, true), Verdict::Repeat, "holding a key repeats it");
        assert_eq!(press(0x43, true), Verdict::Pass, "typing goes on");
        assert_eq!(press(F13, false), Verdict::Take(f13.id(), false));
        assert_eq!(press(F13, false), Verdict::Pass, "pressed before we were watching");
    }

    #[test]
    fn needs_exactly_the_right_modifiers() {
        let (paste, rewrite) = (key("Ctrl+Space"), key("Ctrl+Shift+Space"));
        let mut m = Matcher::new(&[paste, rewrite]);
        let now = Instant::now();
        let mut press = |vk, down| m.on_key(vk, down, now, |_| false);
        assert_eq!(press(SPACE, true), Verdict::Pass, "a plain space is typing");
        assert_eq!(press(CTRL, true), Verdict::Pass, "modifiers are never taken");
        assert_eq!(press(SPACE, true), Verdict::Take(paste.id(), true));
        // Letting go of Ctrl first must still end it when Space comes up.
        assert_eq!(press(CTRL, false), Verdict::Pass);
        assert_eq!(press(SPACE, false), Verdict::Take(paste.id(), false));

        press(CTRL, true);
        press(SHIFT, true);
        assert_eq!(press(SPACE, true), Verdict::Take(rewrite.id(), true));
    }

    #[test]
    fn knows_every_modifier_by_the_name_the_interface_uses() {
        for (name, left, right) in [
            ("Ctrl", 0xA2, 0xA3),
            ("Shift", 0xA0, 0xA1),
            ("Alt", 0xA4, 0xA5),
            ("Super", 0x5B, 0x5C),
        ] {
            for modifier in [left, right] {
                let shortcut = key(&format!("{name}+F13"));
                let mut m = Matcher::new(&[shortcut]);
                let now = Instant::now();
                m.on_key(modifier, true, now, |_| false);
                assert_eq!(
                    m.on_key(F13, true, now, |_| false),
                    Verdict::Take(shortcut.id(), true),
                    "{name}"
                );
            }
        }
    }

    #[test]
    fn a_modifier_whose_release_was_missed_does_not_stick() {
        let f13 = key("F13");
        let mut m = Matcher::new(&[f13]);
        let start = Instant::now();
        m.on_key(CTRL, true, start, |_| false);
        assert_eq!(m.on_key(F13, true, start, |_| false), Verdict::Pass, "Ctrl+F13");
        let later = start + Duration::from_secs(6);
        assert_eq!(m.on_key(F13, true, later, |_| true), Verdict::Pass, "really held");
        assert_eq!(m.on_key(F13, true, later, |_| false), Verdict::Take(f13.id(), true));
    }

    /// A key missing here would work only until another program takes the keyboard.
    #[test]
    fn knows_the_keys_the_interface_offers() {
        for (shortcut, vk) in [
            ("Ctrl+KeyA", 0x41),
            ("Ctrl+Digit7", 0x37),
            ("Ctrl+Numpad3", 0x63),
            ("F1", 0x70),
            ("F13", F13),
            ("F24", 0x87),
            ("Ctrl+Space", SPACE),
            ("Pause", 0x13),
            ("Ctrl+Pause", 0x03),
            ("ScrollLock", 0x91),
            ("Insert", 0x2D),
            ("AudioVolumeUp", 0xAF),
            ("AudioVolumeDown", 0xAE),
            ("AudioVolumeMute", 0xAD),
            ("MediaPlayPause", 0xB3),
            ("MediaStop", 0xB2),
            ("MediaTrackNext", 0xB0),
            ("MediaTrackPrevious", 0xB1),
            ("BrowserHome", 0xAC),
            ("LaunchMail", 0xB4),
            ("Ctrl+Backquote", 0xC0),
            ("Ctrl+Enter", 0x0D),
            ("Ctrl+ArrowUp", 0x26),
        ] {
            assert_eq!(virtual_key(&key(shortcut)), Some(vk), "{shortcut}");
        }
    }
}
