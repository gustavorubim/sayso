//! Transcripts: who said what and when, in a file. Each is a file of its own in the
//! `transcripts` folder, because they can be hours long.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::settings::{read_json, write_atomically, Saved};

/// Who said something, as far as that can be known: in a call, you are at the microphone.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Who {
    You,
    Others,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Line {
    /// When it was said, in seconds from the start.
    pub at: f64,
    pub until: f64,
    pub text: String,
    /// Not known for a file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub who: Option<Who>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Transcript {
    /// Milliseconds since the Unix epoch; doubles as the date.
    pub id: u64,
    pub title: String,
    pub model: String,
    /// How much has been listened to.
    #[serde(default)]
    pub seconds: f64,
    #[serde(default)]
    pub lines: Vec<Line>,
    /// Whether it was heard to the end.
    #[serde(default)]
    pub complete: bool,
    /// What went wrong, or anything else worth knowing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// What the cloud charged for it, in US dollars.
    #[serde(default)]
    pub cost: f64,
}

/// What a list needs to know about a transcript.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Summary {
    pub id: u64,
    pub title: String,
    pub model: String,
    pub seconds: f64,
    pub words: usize,
    pub complete: bool,
    pub running: bool,
    /// A call that is being listened to right now.
    pub listening: bool,
    pub note: Option<String>,
    pub cost: f64,
}

impl Transcript {
    pub fn summary(&self, running: bool) -> Summary {
        Summary {
            id: self.id,
            title: self.title.clone(),
            model: self.model.clone(),
            seconds: self.seconds,
            words: self.lines.iter().map(|l| l.text.split_whitespace().count()).sum(),
            complete: self.complete,
            running,
            listening: false,
            note: self.note.clone(),
            cost: self.cost,
        }
    }
}

pub struct Store {
    dir: PathBuf,
}

impl Store {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            dir: data_dir.join("transcripts"),
        }
    }

    fn path(&self, id: u64) -> PathBuf {
        self.dir.join(format!("{id}.json"))
    }

    /// A number that no transcript has yet.
    pub fn new_id(&self) -> u64 {
        let mut id = crate::history::now_ms();
        while self.path(id).exists() {
            id += 1;
        }
        id
    }

    pub fn save(&self, transcript: &Transcript) -> Result<(), String> {
        let json = serde_json::to_vec(transcript).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(&self.dir)
            .and_then(|()| write_atomically(&self.path(transcript.id), &json))
            .map_err(|e| format!("Could not save the transcript: {e}"))
    }

    pub fn load(&self, id: u64) -> Option<Transcript> {
        match read_json(&self.path(id)) {
            // The name of the file counts, or a copied file could not be deleted.
            Saved::Value(value) => serde_json::from_value(value)
                .ok()
                .map(|transcript| Transcript { id, ..transcript }),
            _ => None,
        }
    }

    /// Everything that can be read, the newest first.
    pub fn all(&self) -> Vec<Transcript> {
        let mut ids: Vec<u64> = std::fs::read_dir(&self.dir)
            .into_iter()
            .flatten()
            .filter_map(|entry| entry.ok()?.file_name().to_str()?.strip_suffix(".json")?.parse().ok())
            .collect();
        ids.sort_unstable_by(|a, b| b.cmp(a));
        ids.into_iter().filter_map(|id| self.load(id)).collect()
    }

    pub fn delete(&self, id: u64) -> Result<(), String> {
        match std::fs::remove_file(self.path(id)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("Could not delete the transcript: {e}")),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::temp_dir;

    fn transcript(id: u64) -> Transcript {
        Transcript {
            id,
            title: "Interview.mp3".into(),
            model: "whisper-small".into(),
            seconds: 12.5,
            lines: vec![
                Line {
                    at: 0.5,
                    until: 2.0,
                    text: "Olá, how are you?".into(),
                    who: None,
                },
                Line {
                    at: 3.0,
                    until: 4.0,
                    text: "Fine.".into(),
                    who: None,
                },
            ],
            complete: true,
            note: None,
            cost: 0.0,
        }
    }

    #[test]
    fn transcripts_are_kept_until_they_are_deleted() {
        let dir = temp_dir("transcripts");
        let store = Store::new(&dir);
        assert!(store.all().is_empty());
        for id in [5, 30, 7] {
            store.save(&transcript(id)).unwrap();
        }
        let ids = |store: &Store| store.all().iter().map(|t| t.id).collect::<Vec<_>>();
        assert_eq!(ids(&store), [30, 7, 5], "the newest first, by number and not by letter");
        assert_eq!(store.load(7), Some(transcript(7)));
        store.delete(7).unwrap();
        store.delete(7).unwrap(); // twice does no harm
        assert_eq!(ids(&Store::new(&dir)), [30, 5]);
        assert_eq!(store.load(7), None);
        assert_eq!(transcript(1).summary(true).words, 5);
        let id = store.new_id();
        store.save(&transcript(id)).unwrap();
        assert!(store.new_id() > id);
    }

    #[test]
    fn a_file_that_cannot_be_read_does_not_hide_the_others() {
        let dir = temp_dir("transcripts");
        let store = Store::new(&dir);
        store.save(&transcript(1)).unwrap();
        for (name, contents) in [
            ("2.json", "not json"),
            ("3.json", "{}"),
            ("notes.txt", "hello"),
            ("x.json", "{}"),
        ] {
            std::fs::write(dir.join("transcripts").join(name), contents).unwrap();
        }
        assert_eq!(store.all(), [transcript(1)]);
        assert!(
            dir.join("transcripts/2.json").exists(),
            "it may still be of use to somebody"
        );
    }

    #[test]
    fn a_transcript_from_an_older_version_can_be_read() {
        let old = r#"{"id": 1, "title": "a.mp3", "model": "m", "something": "new"}"#;
        let read: Transcript = serde_json::from_str(old).unwrap();
        assert_eq!((read.lines.len(), read.complete), (0, false));
    }
}
