use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::hotkey;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Replacement {
    pub from: String,
    pub to: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// Dictates and writes the text as `output` says. An accelerator such as `Ctrl+Shift+Space`
    /// (the key part is a KeyboardEvent.code name) or a mouse button: `MouseMiddle`, `MouseBack`
    /// or `MouseForward`.
    pub shortcut: String,
    /// `hold` (push to talk) or `toggle` (press to start, press to stop).
    pub mode: String,
    /// Dictates and types the text key by key. Empty when not set, like the shortcuts below.
    pub typing_shortcut: String,
    pub typing_mode: String,
    pub model_id: Option<String>,
    /// `auto` or a language code such as `en`.
    pub language: String,
    /// Input device name; `None` uses the system default.
    pub input_device: Option<String>,
    /// `paste` (clipboard + paste keystroke), `type` (simulated typing), or `copy` (clipboard only).
    pub output: String,
    pub restore_clipboard: bool,
    pub show_overlay: bool,
    /// Show words in the indicator while they are spoken.
    pub show_words: bool,
    pub launch_at_login: bool,
    pub remove_fillers: bool,
    pub voice_commands: bool,
    pub trailing_space: bool,
    pub save_history: bool,
    pub replacements: Vec<Replacement>,
    /// `after` (write once the recording stops) or `live` (write at each pause while speaking).
    pub timing: String,
    /// Whether the two shortcuts that rewrite the transcript through OpenRouter are active.
    pub rewrite_enabled: bool,
    /// Like `shortcut`, with the text rewritten.
    pub rewrite_shortcut: String,
    pub rewrite_mode: String,
    /// Like `typing_shortcut`, with the text rewritten.
    pub typing_rewrite_shortcut: String,
    pub typing_rewrite_mode: String,
    /// OpenRouter model id, such as `anthropic/claude-haiku-5.5`.
    pub rewrite_model: String,
    /// How the model should rewrite the dictation.
    pub rewrite_prompt: String,
    /// What the result should look like, one of `rewrite::STYLES`.
    pub rewrite_style: String,
    /// Whether the third shortcut, which transcribes the computer's own sound, is active.
    pub capture_enabled: bool,
    pub capture_shortcut: String,
    /// Throws away the dictation that is being recorded or written. Empty when not set.
    pub cancel_shortcut: String,
    /// Writes the last dictation once more. Empty when not set.
    pub again_shortcut: String,
}

pub const DEFAULT_REWRITE_PROMPT: &str = "Fix typos, grammar and punctuation. Rephrase where it makes the text \
clearer and more natural to read, and remove false starts and repeated words. Keep the meaning, the language it was \
spoken in, and the speaker's tone. Do not add information that was not said.";

impl Default for Settings {
    fn default() -> Self {
        Self {
            shortcut: if cfg!(target_os = "macos") {
                "Alt+Space".into()
            } else {
                "Ctrl+Shift+Space".into()
            },
            mode: "hold".into(),
            typing_shortcut: String::new(),
            typing_mode: "hold".into(),
            model_id: None,
            language: "auto".into(),
            input_device: None,
            output: "paste".into(),
            restore_clipboard: true,
            show_overlay: true,
            show_words: false,
            launch_at_login: false,
            remove_fillers: false,
            voice_commands: true,
            trailing_space: true,
            save_history: true,
            replacements: Vec::new(),
            timing: "after".into(),
            rewrite_enabled: false,
            // The dictation shortcut plus one more modifier.
            rewrite_shortcut: if cfg!(target_os = "macos") {
                "Alt+Shift+Space".into()
            } else {
                "Ctrl+Shift+Alt+Space".into()
            },
            rewrite_mode: "hold".into(),
            typing_rewrite_shortcut: String::new(),
            typing_rewrite_mode: "hold".into(),
            rewrite_model: "anthropic/claude-haiku-5.5".into(),
            rewrite_prompt: DEFAULT_REWRITE_PROMPT.into(),
            rewrite_style: "plain".into(),
            capture_enabled: false,
            capture_shortcut: if cfg!(target_os = "macos") {
                "Ctrl+Alt+KeyH".into()
            } else {
                "Ctrl+Shift+Alt+KeyH".into()
            },
            cancel_shortcut: String::new(),
            again_shortcut: String::new(),
        }
    }
}

impl Settings {
    /// The shortcut for each hotkey slot, `None` where it is not set or its feature is off.
    pub fn shortcuts(&self) -> [Option<String>; hotkey::SLOTS] {
        let set = |on: bool, shortcut: &String| (on && !shortcut.is_empty()).then(|| shortcut.clone());
        let mut slots = [const { None }; hotkey::SLOTS];
        slots[hotkey::PASTE] = Some(self.shortcut.clone());
        slots[hotkey::PASTE_REWRITE] = set(self.rewrite_enabled, &self.rewrite_shortcut);
        slots[hotkey::CAPTURE] = set(self.capture_enabled, &self.capture_shortcut);
        slots[hotkey::TYPE] = set(true, &self.typing_shortcut);
        slots[hotkey::TYPE_REWRITE] = set(self.rewrite_enabled, &self.typing_rewrite_shortcut);
        slots[hotkey::CANCEL] = set(true, &self.cancel_shortcut);
        slots[hotkey::AGAIN] = set(true, &self.again_shortcut);
        slots
    }

    /// Whether a shortcut slot records while it is held, rather than from one press to the next.
    pub fn holds(&self, slot: usize) -> bool {
        // Writing while still listening: held keys would turn the text into other shortcuts. A
        // mouse button does not get in the way.
        let free = |shortcut: &str| self.timing != "live" || crate::mouse::parse(shortcut).is_some();
        match slot {
            hotkey::PASTE => self.mode == "hold" && free(&self.shortcut),
            hotkey::TYPE => self.typing_mode == "hold" && free(&self.typing_shortcut),
            // A rewrite is always written at the end.
            hotkey::PASTE_REWRITE => self.rewrite_mode == "hold",
            hotkey::TYPE_REWRITE => self.typing_rewrite_mode == "hold",
            _ => false,
        }
    }

    /// Whether Ctrl, Shift, Alt or Win is held down for as long as a shortcut slot records.
    pub fn holds_modifiers(&self, slot: usize) -> bool {
        self.holds(slot)
            && self.shortcuts()[slot]
                .as_ref()
                .is_some_and(|shortcut| shortcut.contains('+'))
    }

    /// How to write text from a recording that the given shortcut slot started.
    pub fn output_for(&self, slot: Option<usize>) -> &str {
        match slot {
            Some(hotkey::TYPE | hotkey::TYPE_REWRITE) => "keys",
            _ => &self.output,
        }
    }

    /// Reads the settings, and says what went wrong if not all of them could be used. A file
    /// that is damaged is replaced by the copy kept of the last good one.
    pub fn load(path: &Path) -> (Self, Option<String>) {
        let (settings, problem) = Self::read(path);
        if problem.is_some() {
            // Otherwise the next start would find the same damage, or no file at all.
            if let Err(e) = settings.save(path) {
                eprintln!("{e}");
            }
        }
        (settings, problem)
    }

    fn read(path: &Path) -> (Self, Option<String>) {
        let backup = backup_path(path);
        match read_json(path) {
            Saved::Missing => (Self::default(), None),
            Saved::Value(saved) => {
                let (settings, refused) = Self::from_saved(saved);
                if refused.is_empty() {
                    // Versions before 0.7.2 kept no copy.
                    if !backup.is_file() {
                        let _ = std::fs::copy(path, &backup);
                    }
                    return (settings, None);
                }
                let _ = std::fs::copy(path, damaged_path(path));
                let problem = format!(
                    "Some settings could not be read and went back to normal: {}.",
                    refused.join(", ").replace('_', " ")
                );
                (settings, Some(problem))
            }
            Saved::Damaged => {
                set_aside(path);
                match read_json(&backup) {
                    Saved::Value(saved) => (
                        Self::from_saved(saved).0,
                        Some("The settings file was damaged, so Sayso went back to the last good copy.".into()),
                    ),
                    _ => (
                        Self::default(),
                        Some("The settings file was damaged, so Sayso started with new settings.".into()),
                    ),
                }
            }
        }
    }

    /// Takes every value that can be used and leaves the rest at its default, so one bad value
    /// does not cost somebody their dictionary. Also returns the names of what was refused.
    fn from_saved(mut saved: serde_json::Value) -> (Self, Vec<String>) {
        upgrade(&mut saved);
        if let Ok(settings) = serde_json::from_value(saved.clone()) {
            return (settings, Vec::new());
        }
        let mut good = serde_json::Map::new();
        let mut refused = Vec::new();
        for (name, value) in saved.as_object().cloned().unwrap_or_default() {
            let fits = |value: &serde_json::Value| {
                serde_json::from_value::<Self>(serde_json::json!({ name.as_str(): value })).is_ok()
            };
            if fits(&value) {
                good.insert(name, value);
                continue;
            }
            // Of a list, keep the entries that can be used.
            if let Some(list) = value.as_array() {
                let list = list.iter().filter(|entry| fits(&serde_json::json!([entry]))).cloned();
                good.insert(name.clone(), list.collect());
            }
            refused.push(name);
        }
        (serde_json::from_value(good.into()).unwrap_or_default(), refused)
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        write_atomically(path, json.as_bytes()).map_err(|e| format!("Could not save settings: {e}"))?;
        if let Err(e) = write_atomically(&backup_path(path), json.as_bytes()) {
            eprintln!("could not keep a copy of the settings: {e}");
        }
        Ok(())
    }
}

/// What a JSON file holds.
pub enum Saved {
    Missing,
    /// It is there, but cannot be read as JSON.
    Damaged,
    Value(serde_json::Value),
}

pub fn read_json(path: &Path) -> Saved {
    let mut contents = std::fs::read(path);
    // Another program (a virus scanner, a backup) can have it locked for a moment.
    for _ in 0..20 {
        if !matches!(&contents, Err(e) if e.kind() != std::io::ErrorKind::NotFound) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
        contents = std::fs::read(path);
    }
    match contents {
        // Some editors put an invisible mark in front, which is not valid JSON.
        Ok(bytes) => match serde_json::from_slice(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes)) {
            Ok(value) => Saved::Value(value),
            Err(_) => Saved::Damaged,
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Saved::Missing,
        Err(_) => Saved::Damaged,
    }
}

/// `settings.json` → `settings.backup.json`
fn backup_path(path: &Path) -> PathBuf {
    path.with_extension("backup.json")
}

/// `history.json` → `history.damaged.json`
pub fn damaged_path(path: &Path) -> PathBuf {
    path.with_extension("damaged.json")
}

/// Moves a damaged file out of the way, so that it is not overwritten and can still be looked at.
pub fn set_aside(path: &Path) {
    eprintln!("{} is damaged; it is kept under another name", path.display());
    if let Err(e) = std::fs::rename(path, damaged_path(path)) {
        eprintln!("could not set it aside: {e}");
    }
}

/// Carries over settings saved by version 0.6 or older, where the typing shortcut could only be a
/// mouse button and both keyboard shortcuts shared one mode.
fn upgrade(saved: &mut serde_json::Value) {
    let Some(saved) = saved.as_object_mut() else { return };
    let button = match saved.get("mouse_button").and_then(|v| v.as_str()) {
        Some("middle") => "MouseMiddle",
        Some("back") => "MouseBack",
        Some("forward") => "MouseForward",
        _ => "",
    };
    let moved = [
        ("typing_shortcut", Some(button.into())),
        ("typing_mode", saved.get("mouse_mode").cloned()),
        ("rewrite_mode", saved.get("mode").cloned()),
    ];
    for (name, value) in moved {
        if let (false, Some(value)) = (saved.contains_key(name), value) {
            saved.insert(name.into(), value);
        }
    }
}

/// Replaces `path` with `contents` in one step: the new contents are written to a temporary
/// file beside it, which is then renamed over the original. A reader, or a crash, sees
/// either the old file or the new one, never half of each.
pub fn write_atomically(path: &Path, contents: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let unique = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tmp = path.with_file_name(format!("{name}.{}.{unique}.tmp", std::process::id()));
    let result = (|| {
        let mut file = std::fs::File::create(&tmp)?;
        file.write_all(contents)?;
        file.sync_all()?;
        drop(file);
        // On Windows a rename can fail for a moment while another program (a virus scanner,
        // a reader in our own tests) has the destination open.
        let mut attempt = 0;
        loop {
            match std::fs::rename(&tmp, path) {
                Ok(()) => return Ok(()),
                Err(e) if attempt < 20 && e.kind() == std::io::ErrorKind::PermissionDenied => {
                    attempt += 1;
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                Err(e) => return Err(e),
            }
        }
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_fields_fall_back_to_defaults() {
        let s: Settings = serde_json::from_str(r#"{"mode":"toggle"}"#).unwrap();
        assert_eq!(s.mode, "toggle");
        assert_eq!(s.output, "paste");
        assert!(s.restore_clipboard);
    }

    #[test]
    fn unknown_fields_from_a_newer_version_are_ignored() {
        let s: Settings = serde_json::from_str(r#"{"mode":"toggle","a_setting_from_the_future":true}"#).unwrap();
        assert_eq!(s.mode, "toggle");
    }

    #[test]
    fn a_missing_file_gives_defaults_and_a_corrupt_one_is_kept_aside() {
        let dir = crate::test_support::temp_dir("settings");
        assert_eq!(Settings::load(&dir.join("absent.json")), (Settings::default(), None));
        std::fs::write(dir.join("broken.json"), "{ not json").unwrap();
        let (settings, problem) = Settings::load(&dir.join("broken.json"));
        assert_eq!(settings, Settings::default());
        assert!(problem.unwrap().contains("damaged"));
        let kept = std::fs::read_to_string(dir.join("broken.damaged.json")).unwrap();
        assert_eq!(kept, "{ not json");
    }

    fn with_dictionary() -> Settings {
        Settings {
            model_id: Some("whisper-small".into()),
            replacements: vec![Replacement {
                from: "acme".into(),
                to: "ACME Corp".into(),
            }],
            ..Settings::default()
        }
    }

    #[test]
    fn a_damaged_file_is_replaced_by_the_last_good_copy() {
        let path = crate::test_support::temp_dir("settings").join("settings.json");
        with_dictionary().save(&path).unwrap();
        let good = std::fs::read(&path).unwrap();
        // Cut off, and filled with zeros as after a power cut.
        for damaged in [good[..good.len() / 2].to_vec(), vec![0; good.len()], Vec::new()] {
            std::fs::write(&path, damaged).unwrap();
            let (settings, problem) = Settings::load(&path);
            assert_eq!(settings, with_dictionary());
            assert!(problem.unwrap().contains("last good copy"));
            // And it is in place again for the next start.
            assert_eq!(Settings::load(&path), (with_dictionary(), None));
        }
    }

    #[test]
    fn one_bad_value_costs_only_that_setting() {
        let path = crate::test_support::temp_dir("settings").join("settings.json");
        let mut saved = serde_json::to_value(with_dictionary()).unwrap();
        saved["mode"] = serde_json::json!(5);
        saved["replacements"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!("not a pair"));
        std::fs::write(&path, saved.to_string()).unwrap();
        let (settings, problem) = Settings::load(&path);
        assert_eq!(settings, with_dictionary());
        let problem = problem.unwrap();
        assert!(
            problem.contains("mode") && problem.contains("replacements"),
            "{problem}"
        );
    }

    #[test]
    fn a_file_saved_by_a_text_editor_still_loads() {
        let path = crate::test_support::temp_dir("settings").join("settings.json");
        std::fs::write(&path, "\u{feff}{\"mode\":\"toggle\"}").unwrap();
        let (settings, problem) = Settings::load(&path);
        assert_eq!((settings.mode.as_str(), problem), ("toggle", None));
    }

    #[test]
    fn save_then_load_keeps_everything() {
        let dir = crate::test_support::temp_dir("settings");
        let s = Settings {
            shortcut: "Ctrl+Alt+KeyD".into(),
            model_id: Some("whisper-small".into()),
            language: "pt".into(),
            input_device: Some("Microphone (USB)".into()),
            replacements: vec![Replacement {
                from: "línea".into(),
                to: "line \"one\"\n".into(),
            }],
            rewrite_prompt: "Keep it short.".into(),
            capture_enabled: true,
            ..Settings::default()
        };
        s.save(&dir.join("settings.json")).unwrap();
        assert_eq!(Settings::load(&dir.join("settings.json")), (s, None));
    }

    #[test]
    fn only_the_typing_shortcuts_type_key_by_key() {
        let s = Settings::default();
        assert_eq!(s.output_for(Some(hotkey::TYPE)), "keys");
        assert_eq!(s.output_for(Some(hotkey::TYPE_REWRITE)), "keys");
        assert_eq!(s.output_for(Some(hotkey::PASTE)), "paste");
        assert_eq!(s.output_for(Some(hotkey::PASTE_REWRITE)), "paste");
        assert_eq!(s.output_for(None), "paste");
    }

    #[test]
    fn shortcut_slots_follow_the_feature_switches() {
        let mut s = Settings::default();
        assert_eq!(
            s.shortcuts(),
            [Some(s.shortcut.clone()), None, None, None, None, None, None]
        );
        s.typing_rewrite_shortcut = "F14".into();
        assert_eq!(s.shortcuts()[hotkey::TYPE_REWRITE], None, "rewriting is off");
        s.rewrite_enabled = true;
        s.capture_enabled = true;
        s.typing_shortcut = "MouseBack".into();
        s.cancel_shortcut = "F16".into();
        s.again_shortcut = "F17".into();
        assert_eq!(
            s.shortcuts(),
            [
                Some(s.shortcut.clone()),
                Some(s.rewrite_shortcut.clone()),
                Some(s.capture_shortcut.clone()),
                Some("MouseBack".into()),
                Some("F14".into()),
                Some("F16".into()),
                Some("F17".into()),
            ]
        );
        s.rewrite_shortcut.clear();
        assert_eq!(s.shortcuts()[hotkey::PASTE_REWRITE], None, "not set");
    }

    #[test]
    fn default_shortcuts_are_usable_and_distinct() {
        let s = Settings::default();
        let keys: Vec<hotkey::Trigger> = [&s.shortcut, &s.rewrite_shortcut, &s.capture_shortcut]
            .iter()
            .map(|k| hotkey::parse(k).unwrap_or_else(|e| panic!("{e}")))
            .collect();
        assert!(keys[0] != keys[1] && keys[1] != keys[2] && keys[0] != keys[2]);
    }

    #[test]
    fn shortcuts_from_version_0_6_are_carried_over() {
        let dir = crate::test_support::temp_dir("settings");
        let path = dir.join("settings.json");
        std::fs::write(
            &path,
            r#"{"shortcut":"Ctrl+Space","mode":"toggle","mouse_button":"middle","mouse_mode":"hold",
                "rewrite_enabled":true,"rewrite_shortcut":"Ctrl+Shift+Space"}"#,
        )
        .unwrap();
        let mut s = Settings::load(&path).0;
        assert_eq!((s.shortcut.as_str(), s.mode.as_str()), ("Ctrl+Space", "toggle"));
        assert_eq!(
            (s.typing_shortcut.as_str(), s.typing_mode.as_str()),
            ("MouseMiddle", "hold")
        );
        assert_eq!(
            (s.rewrite_shortcut.as_str(), s.rewrite_mode.as_str()),
            ("Ctrl+Shift+Space", "toggle")
        );
        assert_eq!(s.typing_rewrite_shortcut, "");

        // Once saved in the new form, changes stick.
        s.typing_shortcut.clear();
        s.rewrite_mode = "hold".into();
        s.save(&path).unwrap();
        assert_eq!(Settings::load(&path), (s, None));

        std::fs::write(&path, r#"{"mouse_button":"none"}"#).unwrap();
        assert_eq!(Settings::load(&path), (Settings::default(), None));
    }

    #[test]
    fn optional_features_are_off_until_asked_for() {
        let s = Settings::default();
        assert!(!s.rewrite_enabled, "nothing is sent to a network service by default");
        assert!(!s.capture_enabled);
        assert!(!s.launch_at_login);
        assert_eq!(s.model_id, None);
    }

    /// The interface has its own copy of this list (src/shared/types.ts). Both are checked
    /// against the same file, so adding a setting on one side only fails a test.
    #[test]
    fn settings_fields_match_the_shared_contract() {
        let contract = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/contract/settings-keys.json");
        let expected: Vec<String> =
            serde_json::from_str(&std::fs::read_to_string(&contract).expect("tests/contract/settings-keys.json"))
                .unwrap();
        let value = serde_json::to_value(Settings::default()).unwrap();
        let mut actual: Vec<String> = value.as_object().unwrap().keys().cloned().collect();
        actual.sort();
        assert_eq!(
            actual, expected,
            "update tests/contract/settings-keys.json and src/shared/types.ts together"
        );
    }
}
