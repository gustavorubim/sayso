use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::settings::{read_json, set_aside, Saved};

pub const MAX_ITEMS: usize = 300;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HistoryItem {
    /// Milliseconds since the Unix epoch; doubles as the timestamp.
    pub id: u64,
    pub text: String,
    pub model: String,
    pub duration_ms: u64,
    pub words: usize,
    /// Whether the text was rewritten by a language model after transcription.
    #[serde(default)]
    pub rewritten: bool,
    /// What the cloud charged for it, in US dollars. Absent when it was transcribed and
    /// rewritten on this computer only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost: Option<f64>,
}

/// Reads the history. Entries that cannot be read are skipped, and a file that cannot be read
/// at all is set aside rather than overwritten by the next dictation.
pub fn load(path: &Path) -> Vec<HistoryItem> {
    match read_json(path) {
        Saved::Missing => Vec::new(),
        Saved::Value(Value::Array(entries)) => entries
            .into_iter()
            .filter_map(|entry| serde_json::from_value(entry).ok())
            .collect(),
        _ => {
            set_aside(path);
            Vec::new()
        }
    }
}

pub fn save(path: &Path, items: &[HistoryItem]) {
    if let Ok(json) = serde_json::to_string(items) {
        if let Err(e) = crate::settings::write_atomically(path, json.as_bytes()) {
            eprintln!("could not save history: {e}");
        }
    }
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: u64) -> HistoryItem {
        HistoryItem {
            id,
            text: format!("dictation {id}"),
            model: "whisper-small".into(),
            duration_ms: 2000,
            words: 2,
            rewritten: id.is_multiple_of(2),
            cost: (id == 3).then_some(0.0012),
        }
    }

    #[test]
    fn save_then_load() {
        let dir = crate::test_support::temp_dir("history");
        let path = dir.join("history.json");
        let items: Vec<HistoryItem> = (1..=5).map(item).collect();
        save(&path, &items);
        let loaded = load(&path);
        assert_eq!(loaded.len(), 5);
        assert_eq!(loaded[4].text, "dictation 5");
        assert!(loaded[1].rewritten && !loaded[0].rewritten);
        assert_eq!(loaded[2].cost, Some(0.0012));
        assert_eq!(loaded[0].cost, None);
    }

    #[test]
    fn a_missing_or_corrupt_file_is_an_empty_history() {
        let dir = crate::test_support::temp_dir("history");
        assert!(load(&dir.join("absent.json")).is_empty());
        std::fs::write(dir.join("broken.json"), "[{").unwrap();
        assert!(load(&dir.join("broken.json")).is_empty());
        assert!(
            dir.join("broken.damaged.json").is_file(),
            "it can still be rescued by hand"
        );
    }

    #[test]
    fn one_bad_entry_does_not_cost_the_others() {
        let dir = crate::test_support::temp_dir("history");
        let path = dir.join("history.json");
        std::fs::write(
            &path,
            r#"[{"id":1,"text":"hello","model":"m","duration_ms":900,"words":1},{"id":"two"},7]"#,
        )
        .unwrap();
        let loaded = load(&path);
        assert_eq!((loaded.len(), loaded[0].text.as_str()), (1, "hello"));
    }

    #[test]
    fn entries_written_before_rewriting_existed_still_load() {
        let old = r#"[{"id":1,"text":"hello","model":"whisper-small","duration_ms":900,"words":1}]"#;
        let items: Vec<HistoryItem> = serde_json::from_str(old).unwrap();
        assert!(!items[0].rewritten);
    }

    #[test]
    fn timestamps_are_recent_milliseconds() {
        let now = now_ms();
        assert!(now > 1_700_000_000_000, "expected milliseconds since 1970, got {now}");
    }
}
