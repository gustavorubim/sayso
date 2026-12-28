//! Tests for the request protocol and the application state behind it. No audio, no models,
//! no network: these run everywhere.

// Tests change one setting at a time; spelling out a full struct each time would bury that.
#![allow(clippy::field_reassign_with_default)]

use serde_json::{json, Value};

use crate::history::{self, HistoryItem};
use crate::rpc::dispatch;
use crate::settings::{Replacement, Settings};
use crate::test_support::{app, app_with_hotkeys};

fn item(id: u64, text: &str) -> HistoryItem {
    HistoryItem {
        id,
        text: text.into(),
        model: "canary-180m-flash".into(),
        duration_ms: 1500,
        words: text.split_whitespace().count(),
        rewritten: false,
        cost: None,
    }
}

#[test]
fn cloud_models_are_listed_and_usable_once_there_is_a_key() {
    let (app, _dir) = app();
    let cloud = |app: &std::sync::Arc<crate::app::App>| -> Vec<Value> {
        dispatch(app, "list_models", Value::Null)
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .filter(|m| m["cloud"] == true)
            .cloned()
            .collect()
    };
    let before = cloud(&app);
    assert!(!before.is_empty());
    assert!(before
        .iter()
        .all(|m| m["installed"] == false && m["dollars_per_hour"].as_f64().unwrap() > 0.0));
    dispatch(&app, "set_api_key", json!({"key": "sk-test"})).unwrap();
    assert!(cloud(&app).iter().all(|m| m["installed"] == true));
}

#[test]
fn spending_starts_at_nothing() {
    let (app, _dir) = app();
    let spent = dispatch(&app, "get_spending", Value::Null).unwrap();
    assert_eq!(spent["hours"], json!([]));
    assert_eq!(spent["session"]["transcribe"], 0.0);
    assert_eq!(spent["session"]["requests"], 0);
}

#[test]
fn the_account_cannot_be_read_without_a_key() {
    let (app, _dir) = app();
    let error = dispatch(&app, "get_account_usage", Value::Null).unwrap_err();
    assert!(error.contains("API key"), "{error}");
}

#[test]
fn a_cloud_model_without_a_key_says_what_to_do_and_nothing_is_charged() {
    let (app, _dir) = app();
    let mut settings = app.settings.lock().unwrap().clone();
    settings.model_id = Some(crate::cloud::CATALOG[0].id.into());
    app.save_settings(settings).unwrap();
    // With no model on this computer to fall back on, the reason comes through.
    let error = app.transcribe_samples(&[0.1; 16_000]).unwrap_err();
    assert!(error.contains("OpenRouter API key"), "{error}");
    assert_eq!(app.spending().session.requests, 0);
}

#[test]
fn settings_round_trip_through_the_protocol() {
    let (app, dir) = app();
    let defaults: Settings = serde_json::from_value(dispatch(&app, "get_settings", Value::Null).unwrap()).unwrap();
    assert_eq!(defaults, Settings::default());

    let mut changed = defaults.clone();
    changed.mode = "toggle".into();
    changed.trailing_space = false;
    changed.replacements = vec![Replacement {
        from: "my email".into(),
        to: "me@example.com".into(),
    }];
    let saved = dispatch(&app, "save_settings", serde_json::to_value(&changed).unwrap()).unwrap();
    assert_eq!(serde_json::from_value::<Settings>(saved).unwrap(), changed);

    // It is on disk, and a fresh start reads it back.
    assert_eq!(Settings::load(&dir.join("settings.json")), (changed, None));
}

#[test]
fn unknown_values_are_replaced_with_safe_ones() {
    let (app, _) = app();
    let mut s = Settings::default();
    s.mode = "sideways".into();
    s.output = "telepathy".into();
    s.timing = "yesterday".into();
    s.rewrite_style = "sonnet".into();
    s.rewrite_model = "   ".into();
    s.rewrite_prompt = String::new();
    app.save_settings(s).unwrap();
    let saved = app.settings.lock().unwrap().clone();
    assert_eq!(saved.mode, "hold");
    assert_eq!(saved.output, "paste");
    assert_eq!(saved.timing, "after");
    assert_eq!(saved.rewrite_style, "plain");
    assert_eq!(saved.rewrite_model, Settings::default().rewrite_model);
    assert_eq!(saved.rewrite_prompt, Settings::default().rewrite_prompt);
}

#[test]
fn malformed_settings_are_rejected_and_nothing_changes() {
    let (app, _) = app();
    assert!(dispatch(&app, "save_settings", json!({"shortcut": 42})).is_err());
    assert!(dispatch(&app, "save_settings", json!("nonsense")).is_err());
    assert_eq!(*app.settings.lock().unwrap(), Settings::default());
}

#[test]
fn an_unusable_shortcut_is_rejected() {
    let (app, _) = app();
    let mut s = Settings::default();
    s.shortcut = "Ctrl+Shift".into(); // modifiers only
    assert!(app.save_settings(s).is_err());
    assert_eq!(app.settings.lock().unwrap().shortcut, Settings::default().shortcut);
}

#[test]
fn shortcuts_must_differ_from_each_other() {
    let (app, _) = app();
    let mut s = Settings::default();
    s.rewrite_enabled = true;
    s.rewrite_shortcut = s.shortcut.clone();
    let err = app.save_settings(s.clone()).unwrap_err();
    assert!(err.contains("different"), "{err}");

    // The same keys written in another order are still the same shortcut.
    s.rewrite_shortcut = "Shift+Ctrl+Space".into();
    s.shortcut = "Ctrl+Shift+Space".into();
    assert!(app.save_settings(s.clone()).is_err());

    // A switched-off shortcut does not count.
    s.rewrite_enabled = false;
    assert!(app.save_settings(s).is_ok());
}

#[test]
fn a_shortcut_the_system_refuses_leaves_settings_untouched() {
    let (app, _) = app_with_hotkeys(|slot, shortcut| match (slot, shortcut) {
        (2, Some(_)) => Err("Another app is using it.".into()),
        _ => Ok(()),
    });
    let mut s = Settings::default();
    s.capture_enabled = true;
    let err = app.save_settings(s).unwrap_err();
    assert!(err.contains("Another app"), "{err}");
    assert!(!app.settings.lock().unwrap().capture_enabled);
}

#[test]
fn only_changed_shortcuts_are_registered_again() {
    use std::sync::{Arc, Mutex};
    type Calls = Arc<Mutex<Vec<(usize, Option<String>)>>>;
    let calls: Calls = Arc::default();
    let seen = calls.clone();
    let (app, _) = app_with_hotkeys(move |slot, shortcut| {
        seen.lock().unwrap().push((slot, shortcut.map(str::to_string)));
        Ok(())
    });

    let mut s = Settings::default();
    s.remove_fillers = true; // nothing to do with shortcuts
    app.save_settings(s.clone()).unwrap();
    assert!(calls.lock().unwrap().is_empty());

    s.rewrite_enabled = true;
    app.save_settings(s.clone()).unwrap();
    let registered = calls.lock().unwrap().clone();
    assert!(registered.iter().all(|(slot, _)| *slot == 1), "{registered:?}");
    assert_eq!(
        registered.last().unwrap().1.as_deref(),
        Some(s.rewrite_shortcut.as_str())
    );
}

#[test]
fn status_starts_idle() {
    let (app, _) = app();
    assert_eq!(
        dispatch(&app, "get_status", Value::Null).unwrap(),
        json!({"phase": "idle"})
    );
}

#[test]
fn the_model_list_matches_the_catalog_and_nothing_is_installed() {
    let (app, _) = app();
    let all = dispatch(&app, "list_models", Value::Null).unwrap();
    let (cloud, list): (Vec<&Value>, Vec<&Value>) = all.as_array().unwrap().iter().partition(|m| m["cloud"] == true);
    assert_eq!(list.len(), crate::models::CATALOG.len());
    assert_eq!(cloud.len(), crate::cloud::CATALOG.len());
    assert_eq!(cloud.iter().filter(|m| m["recommended"] == json!(true)).count(), 1);
    assert!(list
        .iter()
        .all(|m| m["installed"] == json!(false) && m["downloading"] == json!(false)));
    assert_eq!(list.iter().filter(|m| m["recommended"] == json!(true)).count(), 1);
    for m in list {
        assert!(m["size_bytes"].as_u64().unwrap() > 100_000_000, "{}", m["id"]);
    }
}

#[test]
fn model_requests_validate_the_id() {
    let (app, _) = app();
    for method in ["download_model", "delete_model"] {
        assert!(dispatch(&app, method, json!({"id": "no-such-model"}))
            .unwrap_err()
            .contains("Unknown model"));
        assert!(dispatch(&app, method, json!({}))
            .unwrap_err()
            .contains("missing parameter"));
        // An id is looked up in the catalog; it is never used as a path.
        assert!(dispatch(&app, method, json!({"id": "../../outside"})).is_err());
    }
    // Deleting a model that is not downloaded is fine, and cancelling nothing is harmless.
    assert!(dispatch(&app, "delete_model", json!({"id": "whisper-small"})).is_ok());
    assert!(dispatch(&app, "cancel_download", json!({"id": "whisper-small"})).is_ok());
}

#[test]
fn deleting_the_model_in_use_clears_the_selection() {
    let (app, dir) = app();
    let folder = dir.join("models").join("whisper-small");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("leftover.bin"), b"x").unwrap();
    app.settings.lock().unwrap().model_id = Some("whisper-small".into());

    app.delete_model("whisper-small").unwrap();
    assert!(!folder.exists());
    assert_eq!(app.settings.lock().unwrap().model_id, None);
}

#[test]
fn only_one_download_per_model_at_a_time() {
    let (app, _) = app();
    let cancel = app.begin_download("whisper-small").unwrap();
    assert!(app.begin_download("whisper-small").is_err());
    assert!(app.downloading().contains("whisper-small"));
    assert!(app
        .delete_model("whisper-small")
        .unwrap_err()
        .contains("Cancel the download"));

    app.cancel_download("whisper-small");
    assert!(cancel.load(std::sync::atomic::Ordering::SeqCst));
    app.end_download("whisper-small");
    assert!(app.begin_download("whisper-small").is_ok());
}

#[test]
fn the_first_downloaded_model_becomes_the_one_in_use() {
    let (app, _) = app();
    app.on_model_installed("canary-180m-flash");
    assert_eq!(
        app.settings.lock().unwrap().model_id.as_deref(),
        Some("canary-180m-flash")
    );
    // A later download does not take over.
    app.on_model_installed("whisper-small");
    assert_eq!(
        app.settings.lock().unwrap().model_id.as_deref(),
        Some("canary-180m-flash")
    );
}

#[test]
fn history_can_be_read_trimmed_and_cleared() {
    let (app, dir) = app();
    *app.history.lock().unwrap() = vec![item(3, "three"), item(2, "two"), item(1, "one")];

    let listed = dispatch(&app, "get_history", Value::Null).unwrap();
    assert_eq!(listed.as_array().unwrap().len(), 3);

    dispatch(&app, "delete_history_item", json!({"id": 2})).unwrap();
    let ids: Vec<u64> = app.history.lock().unwrap().iter().map(|i| i.id).collect();
    assert_eq!(ids, [3, 1]);
    assert_eq!(history::load(&dir.join("history.json")).len(), 2);

    assert!(dispatch(&app, "delete_history_item", json!({})).is_err());

    dispatch(&app, "clear_history", Value::Null).unwrap();
    assert!(app.history.lock().unwrap().is_empty());
    assert!(history::load(&dir.join("history.json")).is_empty());
}

#[test]
fn file_transcription_rejects_bad_paths_without_crashing() {
    let (app, _) = app();
    assert!(dispatch(&app, "transcribe_file", json!({"path": "bad\u{0}path.wav"})).is_err());
    assert!(dispatch(
        &app,
        "transcribe_file",
        json!({"path": "bad\u{0}path.wav", "live": true})
    )
    .is_err());
    assert!(dispatch(&app, "transcribe_file", json!({"path": "C:/does/not/exist.wav"})).is_err());
    assert!(dispatch(&app, "transcribe_file", json!({})).is_err());
}

#[test]
fn rewriting_needs_a_key_and_the_key_is_not_readable() {
    let (app, _) = app();
    assert!(dispatch(&app, "rewrite_text", json!({"text": "hello"}))
        .unwrap_err()
        .contains("API key"));

    dispatch(&app, "set_api_key", json!({"key": "  sk-test  "})).unwrap();
    // No request returns the key: not the settings, not the status.
    for method in ["get_settings", "get_default_settings", "get_status", "list_models"] {
        let reply = dispatch(&app, method, Value::Null).unwrap().to_string();
        assert!(!reply.contains("sk-test"), "{method} leaked the key");
    }

    // An empty or missing key removes it.
    dispatch(&app, "set_api_key", json!({"key": "   "})).unwrap();
    assert!(dispatch(&app, "rewrite_text", json!({"text": "hello"}))
        .unwrap_err()
        .contains("API key"));
    dispatch(&app, "set_api_key", json!({"key": null})).unwrap();
}

#[test]
fn unknown_requests_are_errors() {
    let (app, _) = app();
    assert!(dispatch(&app, "launch_missiles", Value::Null)
        .unwrap_err()
        .contains("unknown method"));
    assert!(dispatch(&app, "", Value::Null).is_err());
}

#[test]
fn the_microphone_is_not_tested_while_somebody_dictates() {
    let (app, _) = app();
    app.fake_recording(crate::hotkey::PASTE);
    let refused = dispatch(&app, "test_microphone", Value::Null).unwrap_err();
    assert!(refused.contains("listening to you"), "{refused}");
    assert_eq!(app.status().phase, "recording", "and the dictation goes on");
}

#[test]
fn recording_does_not_start_without_a_model() {
    let (app, _) = app();
    // No model is selected, so both shortcuts and the tray entry must do nothing but report it.
    dispatch(&app, "toggle_recording", Value::Null).unwrap();
    dispatch(&app, "toggle_capture", Value::Null).unwrap();
    app.on_hotkey(0, true);
    app.on_hotkey(0, false);
    assert_eq!(
        dispatch(&app, "get_status", Value::Null).unwrap(),
        json!({"phase": "idle"})
    );
}

#[test]
fn each_shortcut_has_its_own_mode() {
    use crate::hotkey::{CAPTURE, PASTE, PASTE_REWRITE, TYPE, TYPE_REWRITE};

    let stops = |slot: usize, change: &dyn Fn(&mut Settings)| {
        let (app, _) = app();
        change(&mut app.settings.lock().unwrap());
        app.fake_recording(slot);
        app.on_hotkey(slot, false);
        dispatch(&app, "get_status", Value::Null).unwrap()["phase"] != "recording"
    };
    for slot in [PASTE, PASTE_REWRITE, TYPE, TYPE_REWRITE] {
        let set = |s: &mut Settings, mine: &str, others: &str| {
            for (i, mode) in [
                (PASTE, &mut s.mode),
                (PASTE_REWRITE, &mut s.rewrite_mode),
                (TYPE, &mut s.typing_mode),
                (TYPE_REWRITE, &mut s.typing_rewrite_mode),
            ] {
                *mode = if i == slot { mine } else { others }.into();
            }
        };
        assert!(stops(slot, &|s| set(s, "hold", "toggle")), "slot {slot} held");
        assert!(!stops(slot, &|s| set(s, "toggle", "hold")), "slot {slot} pressed");
    }
    assert!(!stops(CAPTURE, &|_| {}), "computer audio runs until the next press");

    // Writing as you speak rules out holding keys, but not holding a mouse button. A rewrite
    // is written at the end either way.
    let live = |shortcut: &'static str| {
        move |s: &mut Settings| {
            s.timing = "live".into();
            s.shortcut = shortcut.into();
            s.typing_shortcut = shortcut.into();
        }
    };
    for slot in [PASTE, TYPE] {
        assert!(!stops(slot, &live("Ctrl+Space")), "slot {slot}");
        assert!(stops(slot, &live("MouseBack")), "slot {slot}");
    }
    assert!(stops(PASTE_REWRITE, &live("Ctrl+Space")));
    assert!(stops(TYPE_REWRITE, &live("Ctrl+Space")));
}

#[test]
fn keys_and_mouse_buttons_share_the_same_shortcuts() {
    let (app, _) = app();
    let mut s = Settings::default();
    s.rewrite_enabled = true;
    s.shortcut = "F13".into();
    s.rewrite_shortcut = "F14".into();
    s.typing_shortcut = "MouseBack".into();
    s.typing_rewrite_shortcut = "F15".into();
    app.save_settings(s.clone()).unwrap();

    s.typing_rewrite_shortcut = "MouseBack".into();
    let err = app.save_settings(s.clone()).unwrap_err();
    assert!(err.contains("different"), "{err}");

    // All but the first can be cleared.
    s.typing_shortcut.clear();
    s.typing_rewrite_shortcut.clear();
    s.rewrite_shortcut.clear();
    app.save_settings(s.clone()).unwrap();
    s.shortcut.clear();
    assert!(app.save_settings(s).is_err());
}

#[test]
fn shortcuts_can_be_paused_while_a_new_one_is_recorded() {
    let (app, _) = app();
    for paused in [true, false] {
        dispatch(&app, "pause_shortcuts", json!({ "paused": paused })).unwrap();
    }
}

#[test]
fn letting_go_of_one_shortcut_does_not_end_what_another_started() {
    let (app, _) = app();
    app.fake_recording(crate::hotkey::TYPE);
    app.on_hotkey(0, true);
    app.on_hotkey(0, false);
    assert_eq!(
        dispatch(&app, "get_status", Value::Null).unwrap(),
        json!({"phase": "recording"})
    );
}
