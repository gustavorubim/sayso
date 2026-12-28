//! Types text the way a keyboard does: one key press after another, by key position.
//!
//! The simpler way to type (`paste.rs`) hands whole characters to the system, and programs
//! that read the keyboard directly do not see those. Here every character becomes the keys
//! that produce it on the current keyboard layout.
//!
//! Long text takes a while this way, so it stops when the person goes to another window: the
//! rest would land there, and a line break could send a message.

use crate::paste::NotWritten;

/// Types `text` character by character with `send`, as long as `go_on` agrees and the same
/// window stays in front. `front` says which one is, or `None` between two windows.
#[cfg(any(windows, test))]
fn one_by_one(
    text: &str,
    front: &dyn Fn() -> Option<isize>,
    go_on: &dyn Fn() -> bool,
    send: &mut dyn FnMut(char) -> Result<(), String>,
) -> Result<(), NotWritten> {
    // For a moment during a switch, no window is in front.
    let settled = || {
        for _ in 0..50 {
            if let Some(window) = front() {
                return Some(window);
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        None
    };
    let target = settled();
    for (written, c) in text.char_indices() {
        let stopped = |why: String, moved| NotWritten { why, written, moved };
        if !go_on() {
            return Err(stopped(String::new(), false));
        }
        // Without any window at the start there is nothing to compare with.
        if target.is_some() && front() != target && settled() != target {
            let why = "You went to another window, so Sayso stopped typing.";
            return Err(stopped(why.into(), true));
        }
        send(c).map_err(|why| stopped(why, false))?;
    }
    Ok(())
}

/// The closest thing a plain keyboard can type, for characters most layouts have no key for.
#[cfg(windows)]
fn plain(c: char) -> Option<&'static str> {
    Some(match c {
        '\u{2018}' | '\u{2019}' => "'",
        '\u{201C}' | '\u{201D}' => "\"",
        '\u{2013}' | '\u{2014}' => "-",
        '\u{2026}' => "...",
        '\u{00A0}' | '\u{202F}' => " ",
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => "a",
        'À' | 'Á' | 'Â' | 'Ã' | 'Ä' | 'Å' => "A",
        'è' | 'é' | 'ê' | 'ë' => "e",
        'È' | 'É' | 'Ê' | 'Ë' => "E",
        'ì' | 'í' | 'î' | 'ï' => "i",
        'Ì' | 'Í' | 'Î' | 'Ï' => "I",
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' => "o",
        'Ò' | 'Ó' | 'Ô' | 'Õ' | 'Ö' => "O",
        'ù' | 'ú' | 'û' | 'ü' => "u",
        'Ù' | 'Ú' | 'Û' | 'Ü' => "U",
        'ç' => "c",
        'Ç' => "C",
        'ñ' => "n",
        'Ñ' => "N",
        _ => return None,
    })
}

#[cfg(windows)]
pub use windows_keys::type_text;

#[cfg(not(windows))]
pub fn type_text(text: &str, go_on: &dyn Fn() -> bool) -> Result<(), NotWritten> {
    crate::paste::deliver(text, "type", false, go_on)
}

#[cfg(windows)]
mod windows_keys {
    use std::thread::sleep;
    use std::time::Duration;

    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetKeyState, GetKeyboardLayout, MapVirtualKeyExW, SendInput, ToUnicodeEx, VkKeyScanExW, HKL, INPUT, INPUT_0,
        INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, KEYEVENTF_UNICODE,
        MAPVK_VK_TO_VSC, VK_CAPITAL, VK_CONTROL, VK_MENU, VK_SHIFT,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetAncestor, GetForegroundWindow, GetWindowThreadProcessId, GA_ROOTOWNER,
    };

    use crate::paste::{wait_for_modifiers, NotWritten, PATIENCE};

    /// Time between key events. Programs that pass keys on to another computer lose or
    /// reorder them when they come faster than a person could type.
    const GAP: Duration = Duration::from_millis(4);

    const SCAN_SHIFT: u16 = 0x2A;
    const SCAN_CTRL: u16 = 0x1D;
    const SCAN_ALT: u16 = 0x38;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Stroke {
        Key {
            vk: u16,
            scan: u16,
            shift: bool,
            altgr: bool,
        },
        /// No key produces it: hand the character over and hope the program takes it.
        Character(u16),
    }

    /// The keys that type `text` on `layout`.
    pub fn plan(text: &str, layout: HKL) -> Vec<Stroke> {
        let mut strokes = Vec::new();
        for c in text.chars().filter(|&c| c != '\r') {
            let c = if c == '\n' { '\r' } else { c }; // the Enter key
            if push_key(&mut strokes, c, layout) {
                continue;
            }
            match super::plain(c) {
                Some(s) if s.chars().all(|c| push_key(&mut strokes, c, layout)) => {}
                _ => strokes.extend(c.encode_utf16(&mut [0; 2]).iter().map(|&u| Stroke::Character(u))),
            }
        }
        strokes
    }

    fn push_key(strokes: &mut Vec<Stroke>, c: char, layout: HKL) -> bool {
        let Ok(unit) = u16::try_from(c as u32) else {
            return false;
        };
        let found = unsafe { VkKeyScanExW(unit, layout) };
        let (vk, modifiers) = ((found & 0xFF) as u16, (found >> 8) & 0xFF);
        // Bits: 1 Shift, 2 Ctrl, 4 Alt. Ctrl and Alt together are AltGr; alone they are commands.
        if found == -1 || !matches!(modifiers, 0 | 1 | 6 | 7) {
            return false;
        }
        let scan = unsafe { MapVirtualKeyExW(vk as u32, MAPVK_VK_TO_VSC, layout) } as u16;
        if scan == 0 {
            return false;
        }
        let key = Stroke::Key {
            vk,
            scan,
            shift: modifiers & 1 != 0,
            altgr: modifiers & 6 == 6,
        };
        strokes.push(key);
        // An accent key waits for the next letter; a space makes it stand on its own.
        if produces(key, layout).is_none() {
            push_key(strokes, ' ', layout);
        }
        true
    }

    /// What a key types on `layout`, or `None` if it is an accent waiting for a letter.
    pub fn produces(stroke: Stroke, layout: HKL) -> Option<String> {
        let (vk, scan, shift, altgr) = match stroke {
            Stroke::Key { vk, scan, shift, altgr } => (vk, scan, shift, altgr),
            Stroke::Character(unit) => return Some(String::from_utf16_lossy(&[unit])),
        };
        let mut state = [0u8; 256];
        if shift {
            state[VK_SHIFT as usize] = 0x80;
        }
        if altgr {
            state[VK_CONTROL as usize] = 0x80;
            state[VK_MENU as usize] = 0x80;
        }
        let mut out = [0u16; 8];
        // Flag 4: look only, without changing the keyboard's own state.
        let n = unsafe {
            ToUnicodeEx(
                vk as u32,
                scan as u32,
                state.as_ptr(),
                out.as_mut_ptr(),
                out.len() as i32,
                4,
                layout,
            )
        };
        (n >= 0).then(|| String::from_utf16_lossy(&out[..n as usize]))
    }

    /// The keyboard layout of the window being typed into.
    pub fn current_layout() -> HKL {
        unsafe { GetKeyboardLayout(GetWindowThreadProcessId(GetForegroundWindow(), std::ptr::null_mut())) }
    }

    /// The window in front. A menu or dialog counts as the window it belongs to.
    pub fn front() -> Option<isize> {
        let window = unsafe { GetAncestor(GetForegroundWindow(), GA_ROOTOWNER) } as isize;
        (window != 0).then_some(window)
    }

    pub fn type_text(text: &str, go_on: &dyn Fn() -> bool) -> Result<(), NotWritten> {
        let layout = current_layout();
        let caps = unsafe { GetKeyState(VK_CAPITAL as i32) } & 1 != 0;
        let mut patience = PATIENCE;
        super::one_by_one(text, &front, go_on, &mut |c| {
            // The person may have pressed Ctrl or Shift in the meantime.
            wait_for_modifiers(&mut patience);
            type_strokes(plan(c.encode_utf8(&mut [0; 4]), layout), caps)
        })
    }

    fn type_strokes(strokes: Vec<Stroke>, caps: bool) -> Result<(), String> {
        for stroke in strokes {
            match stroke {
                Stroke::Key { vk, scan, shift, altgr } => {
                    // Caps Lock turns Shift around, for letters only.
                    let letter = (b'A' as u16..=b'Z' as u16).contains(&vk);
                    let shift = shift != (caps && letter && !altgr);
                    let mut held = Vec::new();
                    if shift {
                        held.push((SCAN_SHIFT, 0));
                    }
                    if altgr {
                        held.push((SCAN_CTRL, 0));
                        held.push((SCAN_ALT, KEYEVENTF_EXTENDEDKEY));
                    }
                    held.push((scan, 0));
                    let mut result = Ok(());
                    for &(scan, flags) in &held {
                        result = result.and(send(scan, KEYEVENTF_SCANCODE | flags));
                    }
                    // Always let go again, or a stuck Shift would outlive the dictation.
                    for &(scan, flags) in held.iter().rev() {
                        result = result.and(send(scan, KEYEVENTF_SCANCODE | KEYEVENTF_KEYUP | flags));
                    }
                    result?;
                }
                Stroke::Character(unit) => {
                    send(unit, KEYEVENTF_UNICODE)?;
                    send(unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP)?;
                }
            }
        }
        Ok(())
    }

    fn send(scan: u16, flags: u32) -> Result<(), String> {
        let input = INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: 0,
                    wScan: scan,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        let sent = unsafe { SendInput(1, &input, std::mem::size_of::<INPUT>() as i32) };
        let error = std::io::Error::last_os_error();
        sleep(GAP);
        if sent == 1 {
            Ok(())
        } else {
            Err(format!("Could not type the text: {error}"))
        }
    }
}

#[cfg(test)]
mod stopping_tests {
    use std::cell::{Cell, RefCell};

    use super::*;

    /// Types "one two" and calls `after` with each number of characters typed so far.
    fn type_with(
        front: &dyn Fn(usize) -> Option<isize>,
        go_on: &dyn Fn(usize) -> bool,
    ) -> (String, Result<(), NotWritten>) {
        let typed = RefCell::new(String::new());
        let so_far = || typed.borrow().chars().count();
        let result = one_by_one("één twee", &|| front(so_far()), &|| go_on(so_far()), &mut |c| {
            typed.borrow_mut().push(c);
            Ok(())
        });
        (typed.into_inner(), result)
    }

    #[test]
    fn everything_is_typed_while_the_window_stays() {
        assert_eq!(type_with(&|_| Some(1), &|_| true), ("één twee".into(), Ok(())));
        // Nothing to compare with, such as on a system that does not say.
        assert_eq!(type_with(&|_| None, &|_| true).0, "één twee");
    }

    #[test]
    fn typing_stops_when_another_window_comes_to_the_front() {
        let (typed, result) = type_with(&|n| Some(if n < 4 { 1 } else { 2 }), &|_| true);
        let stopped = result.unwrap_err();
        assert_eq!(typed, "één ");
        assert!(stopped.moved);
        assert_eq!(
            &"één twee"[stopped.written..],
            "twee",
            "counted in bytes, not characters"
        );
    }

    #[test]
    fn a_moment_without_any_window_is_not_a_switch() {
        let looks = Cell::new(0);
        let front = |n: usize| {
            looks.set(looks.get() + usize::from(n == 4));
            (n != 4 || looks.get() > 3).then_some(1)
        };
        assert_eq!(type_with(&front, &|_| true), ("één twee".into(), Ok(())));
    }

    #[test]
    fn typing_stops_at_once_when_cancelled() {
        let (typed, result) = type_with(&|_| Some(1), &|n| n < 2);
        assert_eq!(typed, "éé");
        assert!(!result.unwrap_err().moved);
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::windows_keys::*;

    fn typed(text: &str) -> String {
        let layout = current_layout();
        plan(text, layout)
            .into_iter()
            .filter_map(|s| produces(s, layout))
            .collect()
    }

    #[test]
    fn every_ordinary_character_has_a_key() {
        let all: String = (' '..='~').collect();
        assert_eq!(typed(&all), all);
        assert!(plan(&all, current_layout())
            .iter()
            .all(|s| matches!(s, Stroke::Key { .. })));
    }

    #[test]
    fn line_breaks_are_the_enter_key() {
        assert_eq!(typed("one\r\ntwo\n"), "one\rtwo\r");
    }

    #[test]
    fn typographic_characters_become_plain_ones() {
        assert_eq!(
            typed("\u{201C}it\u{2019}s\u{201D} \u{2014} well\u{2026}"),
            "\"it's\" - well..."
        );
    }

    #[test]
    fn other_characters_are_not_lost() {
        assert_eq!(plan("日", current_layout()), [Stroke::Character('日' as u16)]);
    }

    /// Opens real windows, so it needs a desktop session and takes the focus. CI runs it on
    /// Windows: `cargo test on_a_desktop -- --ignored --test-threads=1`
    #[test]
    #[ignore]
    fn typing_notices_a_real_window_on_a_desktop() {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{keybd_event, KEYEVENTF_KEYUP, VK_F24};
        use windows_sys::Win32::UI::WindowsAndMessaging::*;

        let open = |owner: HWND| unsafe {
            let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
            let window = CreateWindowExW(
                0,
                class.as_ptr(),
                class.as_ptr(),
                WS_POPUP | WS_VISIBLE,
                0,
                0,
                50,
                50,
                owner,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            assert!(!window.is_null());
            for _ in 0..40 {
                // Windows lets a program come to the front only after some input.
                keybd_event(VK_F24 as u8, 0, 0, 0);
                keybd_event(VK_F24 as u8, 0, KEYEVENTF_KEYUP, 0);
                SetForegroundWindow(window);
                if GetForegroundWindow() == window {
                    return window;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            panic!("the test window did not come to the front");
        };
        let none = std::ptr::null_mut();
        let first = open(none);
        assert_eq!(front(), Some(first as isize));
        let mut typed = String::new();
        let mut opened = Vec::new();
        let stopped = super::one_by_one("one two three", &front, &|| true, &mut |c| {
            typed.push(c);
            match typed.as_str() {
                "one" => opened.push(open(first)), // a dialog of the same program
                "one two" => opened.push(open(none)),
                _ => {}
            }
            Ok(())
        })
        .unwrap_err();
        assert_eq!(typed, "one two");
        assert!(stopped.moved);
        for window in opened.into_iter().chain([first]) {
            unsafe { DestroyWindow(window) };
        }
    }

    /// Sends real key events and catches them before any window sees them, so it needs a
    /// desktop session: `cargo test real_keys -- --ignored`
    #[test]
    #[ignore]
    fn real_keys_spell_the_text() {
        use std::cell::RefCell;
        use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
        use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows_sys::Win32::UI::WindowsAndMessaging::*;

        thread_local!(static SEEN: RefCell<Vec<(u16, u16, bool)>> = const { RefCell::new(Vec::new()) });

        unsafe extern "system" fn catch(code: i32, message: WPARAM, data: LPARAM) -> LRESULT {
            let key = &*(data as *const KBDLLHOOKSTRUCT);
            if code == HC_ACTION as i32 && key.flags & LLKHF_INJECTED != 0 {
                let down = matches!(message as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
                SEEN.with_borrow_mut(|s| s.push((key.vkCode as u16, key.scanCode as u16, down)));
                return 1;
            }
            CallNextHookEx(std::ptr::null_mut(), code, message, data)
        }

        let text = "Hello, World! It's 50% @ home.\n";
        unsafe {
            let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(catch), GetModuleHandleW(std::ptr::null()), 0);
            assert!(!hook.is_null());
            let typing = std::thread::spawn(move || type_text(text, &|| true));
            let mut msg: MSG = std::mem::zeroed();
            while !typing.is_finished() {
                PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE);
                std::thread::yield_now();
            }
            UnhookWindowsHookEx(hook);
            typing.join().unwrap().unwrap();
        }

        let (mut shift, mut spelled) = (false, String::new());
        for (vk, scan, down) in SEEN.take() {
            if matches!(vk, 0x10 | 0xA0 | 0xA1) {
                shift = down;
            } else if down {
                let altgr = false;
                spelled += &produces(Stroke::Key { vk, scan, shift, altgr }, current_layout()).unwrap();
            }
        }
        assert_eq!(spelled, text.replace('\n', "\r"));
        assert!(!shift, "Shift was left held down");
    }
}
