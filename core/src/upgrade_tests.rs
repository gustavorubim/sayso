//! Updating Sayso must not cost anybody their settings, dictionary or history.
//! `tests/fixtures/data-folder` holds the files an older version leaves behind, one folder per
//! version whose files looked different, with every setting changed from its default.
//!
//! When a setting is added, add it to the newest folder, or start a new one if that version has
//! been released. Never change the folder of a released version.

use std::path::PathBuf;

use serde_json::Value;

use crate::app::App;
use crate::settings::Settings;
use crate::test_support::{hotkeys, temp_dir};

/// Settings that now have another name, and what became of the value in the test files.
const RENAMED: &[(&str, &str, &str)] = &[
    ("mouse_button", "typing_shortcut", "MouseBack"),
    ("mouse_mode", "typing_mode", "toggle"),
];

fn versions() -> Vec<(String, PathBuf)> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures/data-folder");
    let mut found: Vec<_> = std::fs::read_dir(root)
        .unwrap()
        .map(|entry| entry.unwrap())
        .map(|entry| (entry.file_name().to_string_lossy().into_owned(), entry.path()))
        .collect();
    found.sort_by_key(|(version, _)| {
        version
            .split('.')
            .map(|n| n.parse::<u32>().unwrap())
            .collect::<Vec<_>>()
    });
    assert!(found.len() >= 4);
    found
}

fn json(path: PathBuf) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// Starts with a copy of what a version left behind.
fn updated_from(folder: &std::path::Path) -> (App, PathBuf) {
    let dir = temp_dir("upgrade");
    for file in std::fs::read_dir(folder).unwrap() {
        let file = file.unwrap();
        std::fs::copy(file.path(), dir.join(file.file_name())).unwrap();
    }
    (App::new(dir.clone(), hotkeys(|_, _| Ok(()))), dir)
}

#[test]
fn every_setting_survives_an_update() {
    for (version, folder) in versions() {
        let (app, dir) = updated_from(&folder);
        assert!(app.problems().is_empty(), "{version}: {:?}", app.problems());
        let now = serde_json::to_value(&*app.settings.lock().unwrap()).unwrap();
        for (name, before) in json(folder.join("settings.json")).as_object().unwrap() {
            if let Some((_, new_name, value)) = RENAMED.iter().find(|(old, ..)| old == name) {
                assert_eq!(now[new_name], *value, "{version}: {name} became {new_name}");
            } else {
                assert_eq!(&now[name], before, "{version}: {name}");
            }
        }
        // And again after it was saved in the new form.
        let settings = app.settings.lock().unwrap().clone();
        settings.save(&dir.join("settings.json")).unwrap();
        assert_eq!(
            Settings::load(&dir.join("settings.json")),
            (settings, None),
            "{version}"
        );
    }
}

#[test]
fn the_test_files_really_change_every_setting() {
    let defaults = serde_json::to_value(Settings::default()).unwrap();
    let (version, folder) = versions().pop().unwrap();
    let newest = json(folder.join("settings.json"));
    for (name, default) in defaults.as_object().unwrap() {
        let value = newest
            .get(name)
            .unwrap_or_else(|| panic!("add {name} to the newest folder in tests/fixtures/data-folder ({version})"));
        assert_ne!(
            value, default,
            "{version}: {name} has its default value, which proves nothing"
        );
    }
}

#[test]
fn the_chosen_model_is_still_there() {
    for (version, folder) in versions() {
        let id = json(folder.join("settings.json"))["model_id"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(crate::models::find(&id).is_some(), "{version}: {id}");
    }
}

#[test]
fn history_and_spending_survive_an_update() {
    for (version, folder) in versions() {
        let (app, _) = updated_from(&folder);
        let history = serde_json::to_value(&*app.history.lock().unwrap()).unwrap();
        let before = json(folder.join("history.json"));
        assert_eq!(
            history.as_array().unwrap().len(),
            before.as_array().unwrap().len(),
            "{version}"
        );
        for (now, before) in history.as_array().unwrap().iter().zip(before.as_array().unwrap()) {
            for (name, value) in before.as_object().unwrap() {
                assert_eq!(&now[name], value, "{version}: {name}");
            }
        }
        if folder.join("spending.json").is_file() {
            let hours = crate::spending::load(&folder.join("spending.json"));
            assert_eq!(
                serde_json::to_value(hours).unwrap(),
                json(folder.join("spending.json")),
                "{version}"
            );
        }
    }
}
