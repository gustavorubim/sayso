//! The typing shortcut: a mouse button as a second way to dictate.
//!
//! Windows only: the button is watched with a low-level mouse hook. The system calls the hook
//! for every mouse movement and waits for the answer, so it lives on its own thread that does
//! nothing else, and exists only while a button is chosen.

use std::sync::mpsc::Sender;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Middle,
    Back,
    Forward,
}

/// Reads the `mouse_button` setting. Anything unknown means no button.
pub fn parse(name: &str) -> Option<Button> {
    match name {
        "middle" => Some(Button::Middle),
        "back" => Some(Button::Back),
        "forward" => Some(Button::Forward),
        _ => None,
    }
}

/// Keeps the watched button in step with the setting.
pub struct Watcher {
    events: Sender<bool>,
    button: Option<Button>,
    hook: Option<platform::Hook>,
}

impl Watcher {
    /// `events` gets `true` for each press of the chosen button and `false` for each release.
    pub fn new(events: Sender<bool>) -> Self {
        Self {
            events,
            button: None,
            hook: None,
        }
    }

    /// Cheap when nothing changed, so it can be called on every turn of the event loop.
    pub fn watch(&mut self, button: Option<Button>) -> Result<(), String> {
        if button == self.button {
            return Ok(());
        }
        self.button = button;
        self.hook = None; // stops the old one first
        if let Some(button) = button {
            self.hook = Some(platform::Hook::start(button, self.events.clone())?);
        }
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
        button: Button,
        events: Sender<bool>,
        held: bool,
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
        pub fn start(button: Button, events: Sender<bool>) -> Result<Self, String> {
            let (ready_tx, ready_rx) = mpsc::channel();
            let thread = std::thread::Builder::new()
                .name("mouse".into())
                .spawn(move || run(button, events, ready_tx))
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

    fn run(button: Button, events: Sender<bool>, ready: Sender<Result<u32, String>>) {
        unsafe {
            // Recognition keeps every core busy; without this the pointer would stutter.
            SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
            // Creates the message queue, so a WM_QUIT sent right away is not lost.
            let mut msg: MSG = std::mem::zeroed();
            PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_NOREMOVE);

            WATCHED.set(Some(Watched {
                button,
                events,
                held: false,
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
            if watched.held {
                let _ = watched.events.send(false);
            }
        }
    }

    unsafe extern "system" fn on_mouse(code: i32, message: WPARAM, data: LPARAM) -> LRESULT {
        if code == HC_ACTION as i32 {
            let info = &*(data as *const MSLLHOOKSTRUCT);
            if let Some((button, pressed)) = decode(message as u32, info.mouseData) {
                let ours = WATCHED.with_borrow_mut(|watched| match watched {
                    Some(w) if w.button == button => {
                        // A release whose press came before the hook belongs to another app.
                        let ours = pressed || w.held;
                        w.held = pressed;
                        if ours {
                            let _ = w.events.send(pressed);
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
        pub fn start(_: Button, _: Sender<bool>) -> Result<Self, String> {
            Err("Dictating with a mouse button is only available on Windows.".into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_setting() {
        assert_eq!(parse("middle"), Some(Button::Middle));
        assert_eq!(parse("back"), Some(Button::Back));
        assert_eq!(parse("forward"), Some(Button::Forward));
        assert_eq!(parse("none"), None);
        assert_eq!(parse("left"), None, "the left button must never be taken over");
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
    /// `cargo test real_button -- --ignored`
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn a_real_button_press_arrives() {
        use enigo::{Button as Key, Direction, Enigo, Mouse, Settings};
        use std::time::Duration;

        let (tx, rx) = std::sync::mpsc::channel();
        let mut watcher = Watcher::new(tx);
        let mut enigo = Enigo::new(&Settings::default()).unwrap();
        let wait = Duration::from_secs(2);

        watcher.watch(Some(Button::Forward)).unwrap();
        enigo.button(Key::Forward, Direction::Press).unwrap();
        assert_eq!(rx.recv_timeout(wait), Ok(true));
        enigo.button(Key::Forward, Direction::Release).unwrap();
        assert_eq!(rx.recv_timeout(wait), Ok(false));

        // Turning it off while the button is down must not leave a recording running.
        enigo.button(Key::Forward, Direction::Press).unwrap();
        assert_eq!(rx.recv_timeout(wait), Ok(true));
        watcher.watch(None).unwrap();
        assert_eq!(rx.recv_timeout(wait), Ok(false));
        enigo.button(Key::Forward, Direction::Release).unwrap();
        assert!(rx.recv_timeout(Duration::from_millis(300)).is_err());
    }
}
