//! Mouse buttons as shortcuts.
//!
//! Windows only: the buttons are watched with a low-level mouse hook. The system calls the hook
//! for every mouse movement and waits for the answer, so it lives on its own thread that does
//! nothing else, and exists only while a button is chosen.

use std::sync::mpsc::Sender;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Middle,
    Back,
    Forward,
}

/// Reads a shortcut that is a mouse button. Left and right are missing on purpose: taking
/// those over would make the computer unusable.
pub fn parse(shortcut: &str) -> Option<Button> {
    match shortcut {
        "MouseMiddle" => Some(Button::Middle),
        "MouseBack" => Some(Button::Back),
        "MouseForward" => Some(Button::Forward),
        _ => None,
    }
}

/// Keeps the watched buttons in step with the settings.
pub struct Watcher {
    events: Sender<(Button, bool)>,
    buttons: Vec<Button>,
    hook: Option<platform::Hook>,
}

impl Watcher {
    /// `events` gets `true` for each press of a chosen button and `false` for each release.
    pub fn new(events: Sender<(Button, bool)>) -> Self {
        Self {
            events,
            buttons: Vec::new(),
            hook: None,
        }
    }

    /// Watches exactly these buttons. Does nothing when they are the same as before.
    pub fn watch(&mut self, buttons: Vec<Button>) -> Result<(), String> {
        if buttons == self.buttons {
            return Ok(());
        }
        self.hook = None; // stops the old one first
        self.buttons.clear();
        if !buttons.is_empty() {
            self.hook = Some(platform::Hook::start(buttons.clone(), self.events.clone())?);
        }
        self.buttons = buttons;
        Ok(())
    }
}

#[cfg(windows)]
mod platform {
    use std::cell::RefCell;
    use std::sync::mpsc::{self, Sender};
    use std::thread::JoinHandle;

    use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Threading::{
        GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, GetMessageW, PeekMessageW, PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx,
        HC_ACTION, MSG, MSLLHOOKSTRUCT, PM_NOREMOVE, WH_MOUSE_LL, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_QUIT,
        WM_XBUTTONDOWN, WM_XBUTTONUP,
    };

    use super::Button;

    struct Watched {
        buttons: Vec<Button>,
        events: Sender<(Button, bool)>,
        held: Vec<Button>,
    }

    thread_local! {
        // The system calls the hook on the thread that installed it.
        static WATCHED: RefCell<Option<Watched>> = const { RefCell::new(None) };
    }

    pub struct Hook {
        thread_id: u32,
        thread: Option<JoinHandle<()>>,
    }

    impl Hook {
        pub fn start(buttons: Vec<Button>, events: Sender<(Button, bool)>) -> Result<Self, String> {
            let (ready_tx, ready_rx) = mpsc::channel();
            let thread = std::thread::Builder::new()
                .name("mouse".into())
                .spawn(move || run(buttons, events, ready_tx))
                .map_err(|e| format!("Could not watch the mouse button: {e}"))?;
            let thread_id = ready_rx
                .recv()
                .map_err(|_| "Could not watch the mouse button.".to_string())??;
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

    fn run(buttons: Vec<Button>, events: Sender<(Button, bool)>, ready: Sender<Result<u32, String>>) {
        unsafe {
            // Recognition keeps every core busy; without this the pointer would stutter.
            SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
            // Creates the message queue, so a WM_QUIT sent right away is not lost.
            let mut msg: MSG = std::mem::zeroed();
            PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_NOREMOVE);

            WATCHED.set(Some(Watched {
                buttons,
                events,
                held: Vec::new(),
            }));
            let hook = SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), GetModuleHandleW(std::ptr::null()), 0);
            if hook.is_null() {
                let e = std::io::Error::last_os_error();
                let _ = ready.send(Err(format!("Could not watch the mouse button: {e}")));
                return;
            }
            let _ = ready.send(Ok(GetCurrentThreadId()));
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {}
            UnhookWindowsHookEx(hook);
        }
        // Turned off while the button was down: its release will not be seen any more.
        if let Some(watched) = WATCHED.take() {
            for button in watched.held {
                let _ = watched.events.send((button, false));
            }
        }
    }

    unsafe extern "system" fn on_mouse(code: i32, message: WPARAM, data: LPARAM) -> LRESULT {
        if code == HC_ACTION as i32 {
            let info = &*(data as *const MSLLHOOKSTRUCT);
            if let Some((button, pressed)) = decode(message as u32, info.mouseData) {
                let ours = WATCHED.with_borrow_mut(|watched| match watched {
                    Some(w) if w.buttons.contains(&button) => {
                        // A release whose press came before the hook belongs to another app.
                        let ours = pressed || w.held.contains(&button);
                        w.held.retain(|&b| b != button);
                        if pressed {
                            w.held.push(button);
                        }
                        if ours {
                            let _ = w.events.send((button, pressed));
                        }
                        ours
                    }
                    _ => false,
                });
                if ours {
                    return 1; // keep it from the window under the pointer
                }
            }
        }
        CallNextHookEx(std::ptr::null_mut(), code, message, data)
    }

    /// Which button a mouse message is about, and whether it went down.
    pub fn decode(message: u32, mouse_data: u32) -> Option<(Button, bool)> {
        let side = || match mouse_data >> 16 {
            1 => Some(Button::Back),
            2 => Some(Button::Forward),
            _ => None,
        };
        match message {
            WM_MBUTTONDOWN => Some((Button::Middle, true)),
            WM_MBUTTONUP => Some((Button::Middle, false)),
            WM_XBUTTONDOWN => side().map(|b| (b, true)),
            WM_XBUTTONUP => side().map(|b| (b, false)),
            _ => None,
        }
    }
}

#[cfg(not(windows))]
mod platform {
    use std::sync::mpsc::Sender;

    use super::Button;

    pub struct Hook;

    impl Hook {
        pub fn start(_: Vec<Button>, _: Sender<(Button, bool)>) -> Result<Self, String> {
            Err("Mouse buttons can only be shortcuts on Windows.".into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_setting() {
        assert_eq!(parse("MouseMiddle"), Some(Button::Middle));
        assert_eq!(parse("MouseBack"), Some(Button::Back));
        assert_eq!(parse("MouseForward"), Some(Button::Forward));
        assert_eq!(parse("Ctrl+Space"), None);
        assert_eq!(parse("MouseLeft"), None, "the left button must never be taken over");
    }

    #[cfg(windows)]
    #[test]
    fn tells_the_buttons_apart() {
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        assert_eq!(platform::decode(WM_MBUTTONDOWN, 0), Some((Button::Middle, true)));
        assert_eq!(platform::decode(WM_XBUTTONDOWN, 1 << 16), Some((Button::Back, true)));
        assert_eq!(platform::decode(WM_XBUTTONUP, 2 << 16), Some((Button::Forward, false)));
        assert_eq!(platform::decode(WM_LBUTTONDOWN, 0), None);
        assert_eq!(platform::decode(WM_MOUSEMOVE, 0), None);
    }

    /// Presses a real (simulated) button, so it needs a desktop session:
    /// `cargo test on_a_desktop -- --ignored --test-threads=1`
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn real_button_presses_arrive_on_a_desktop() {
        use enigo::{Button as Key, Direction, Enigo, Mouse, Settings};
        use std::time::Duration;

        let (tx, rx) = std::sync::mpsc::channel();
        let mut watcher = Watcher::new(tx);
        let mut enigo = Enigo::new(&Settings::default()).unwrap();
        let wait = Duration::from_secs(2);

        // Two at once, as when each has its own shortcut.
        watcher.watch(vec![Button::Forward, Button::Back]).unwrap();
        for (key, button) in [(Key::Forward, Button::Forward), (Key::Back, Button::Back)] {
            enigo.button(key, Direction::Press).unwrap();
            assert_eq!(rx.recv_timeout(wait), Ok((button, true)));
            enigo.button(key, Direction::Release).unwrap();
            assert_eq!(rx.recv_timeout(wait), Ok((button, false)));
        }

        // Turning it off while the button is down must not leave a recording running.
        enigo.button(Key::Forward, Direction::Press).unwrap();
        assert_eq!(rx.recv_timeout(wait), Ok((Button::Forward, true)));
        watcher.watch(Vec::new()).unwrap();
        assert_eq!(rx.recv_timeout(wait), Ok((Button::Forward, false)));
        enigo.button(Key::Forward, Direction::Release).unwrap();
        assert!(rx.recv_timeout(Duration::from_millis(300)).is_err());
    }
}
