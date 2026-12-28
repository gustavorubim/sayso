//! What the cloud has cost: cloud speech models and Rewrite, both billed to OpenRouter.
//!
//! Totals are kept per hour, so the interface can add them up by the user's own days, weeks
//! and months. This is separate from the history, which can be turned off or cleared.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::cloud::Usage;
use crate::settings::{read_json, set_aside, Saved};

/// How long hourly totals are kept.
const KEEP_DAYS: u64 = 400;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Hour {
    /// Hours since the Unix epoch (UTC).
    pub hour: u64,
    /// US dollars for cloud transcription.
    pub transcribe: f64,
    /// US dollars for rewriting.
    pub rewrite: f64,
    /// Seconds of audio sent to the cloud.
    pub seconds: f64,
    pub requests: u32,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Spending {
    /// Since Sayso started.
    pub session: Hour,
    /// Oldest first.
    pub hours: Vec<Hour>,
}

pub fn load(path: &Path) -> Vec<Hour> {
    match read_json(path) {
        Saved::Missing => Vec::new(),
        Saved::Value(serde_json::Value::Array(hours)) => hours
            .into_iter()
            .filter_map(|hour| serde_json::from_value(hour).ok())
            .collect(),
        _ => {
            set_aside(path);
            Vec::new()
        }
    }
}

pub fn save(path: &Path, hours: &[Hour]) {
    if let Ok(json) = serde_json::to_string(hours) {
        if let Err(e) = crate::settings::write_atomically(path, json.as_bytes()) {
            eprintln!("could not save spending: {e}");
        }
    }
}

pub fn current_hour() -> u64 {
    crate::history::now_ms() / 3_600_000
}

/// Adds a cost to `total`. `rewrite` says which column it belongs in.
pub fn add_to(total: &mut Hour, usage: Usage, rewrite: bool) {
    if rewrite {
        total.rewrite += usage.cost;
    } else {
        total.transcribe += usage.cost;
        total.seconds += usage.seconds;
    }
    total.requests += usage.requests;
}

/// Adds a cost to the hour it happened in, and forgets hours older than a year or so.
pub fn record(hours: &mut Vec<Hour>, hour: u64, usage: Usage, rewrite: bool) {
    match hours.last_mut() {
        Some(last) if last.hour == hour => add_to(last, usage, rewrite),
        _ => {
            let mut new = Hour {
                hour,
                ..Hour::default()
            };
            add_to(&mut new, usage, rewrite);
            hours.push(new);
        }
    }
    let oldest = hour.saturating_sub(KEEP_DAYS * 24);
    hours.retain(|h| h.hour >= oldest);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usage(cost: f64, seconds: f64) -> Usage {
        Usage {
            cost,
            seconds,
            requests: 1,
        }
    }

    #[test]
    fn one_unreadable_hour_does_not_cost_the_others() {
        let path = crate::test_support::temp_dir("spending").join("spending.json");
        let good = r#"{"hour":1,"transcribe":0.5,"rewrite":0.0,"seconds":9.0,"requests":1}"#;
        std::fs::write(&path, format!(r#"[{good},{{"hour":"two"}},{good}]"#)).unwrap();
        assert_eq!(load(&path).len(), 2);
        // Something that is no list at all is kept under another name, not overwritten.
        std::fs::write(&path, "{}").unwrap();
        assert!(load(&path).is_empty());
        assert!(crate::settings::damaged_path(&path).is_file());
    }

    #[test]
    fn costs_in_the_same_hour_are_added_up() {
        let mut hours = Vec::new();
        record(&mut hours, 100, usage(0.01, 30.0), false);
        record(&mut hours, 100, usage(0.002, 0.0), true);
        record(&mut hours, 101, usage(0.03, 60.0), false);
        assert_eq!(hours.len(), 2);
        assert_eq!(hours[0].hour, 100);
        assert!((hours[0].transcribe - 0.01).abs() < 1e-12 && (hours[0].rewrite - 0.002).abs() < 1e-12);
        assert_eq!((hours[0].seconds, hours[0].requests), (30.0, 2));
        assert_eq!(hours[1].seconds, 60.0);
    }

    #[test]
    fn old_hours_are_forgotten() {
        let mut hours = Vec::new();
        record(&mut hours, 10, usage(1.0, 1.0), false);
        record(&mut hours, 10 + KEEP_DAYS * 24 + 1, usage(1.0, 1.0), false);
        assert_eq!(hours.len(), 1);
    }

    #[test]
    fn saved_totals_load_again_and_a_bad_file_starts_empty() {
        let dir = crate::test_support::temp_dir("spending");
        let path = dir.join("spending.json");
        let mut hours = Vec::new();
        record(&mut hours, 5, usage(0.5, 12.0), false);
        save(&path, &hours);
        assert_eq!(load(&path), hours);
        std::fs::write(&path, "{").unwrap();
        assert!(load(&path).is_empty());
    }

    #[test]
    fn the_current_hour_is_plausible() {
        // 2023-11-14 or later.
        assert!(current_hour() > 471_000);
    }
}
