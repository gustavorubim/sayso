//! Showing words in the indicator while somebody is still speaking.
//!
//! The chosen model reads the unfinished phrase again every so often. What ends up written does
//! not come from here: that is still the whole phrase, read once, at the end.
//!
//! A model made for this (NVIDIA's Nemotron 3.5 Streaming, 0.56 s) was measured instead, on 220
//! recordings in three languages: it made twice as many mistakes in English as Parakeet Ultra
//! (6.7% against 3.4%), left out full stops, and needs another 680 MB. Parakeet reads an
//! unfinished phrase in 0.1 to 0.6 seconds, so it can do this itself.

use std::time::Instant;

use super::*;

/// Sound before speech is noticed, which holds the beginning of the first word.
const LEAD: usize = SAMPLE_RATE as usize / 2;
/// Fewer samples than this are not worth reading.
const SHORTEST: usize = SAMPLE_RATE as usize * 6 / 10;
/// A phrase is read again once there is this much more of it.
const FRESH: usize = SAMPLE_RATE as usize * 4 / 10;
/// Somebody who never pauses: only the end of what they say is read.
const LONGEST: usize = SAMPLE_RATE as usize * 15;
/// Finished phrases that wait to be read. A model that is further behind skips the oldest.
const BEHIND: usize = 2;
/// How many characters are shown: about two lines.
const SHOWN: usize = 160;
/// A model that needs longer than this, twice in a row, cannot keep up. It would also hold up
/// the text itself, which has to wait for a reading to end.
const TOO_SLOW: Duration = Duration::from_millis(1500);
const TOO_SLOW_MESSAGE: &str = "This speech model is too slow to show words early. They are written at the end.";

/// What has been heard of a recording, and what has been read of that.
#[derive(Default)]
struct Words {
    /// The end of everything in the phrases that are finished.
    said: String,
    finished: VecDeque<Vec<f32>>,
    /// Sound since the last finished phrase.
    phrase: Vec<f32>,
    speaking: bool,
    /// How much of `phrase` is new since it was last read.
    fresh: usize,
}

impl Words {
    fn hear(&mut self, sound: &[f32], speaking: bool) {
        self.phrase.extend_from_slice(sound);
        self.fresh += sound.len();
        self.speaking = speaking;
        let most = if speaking { LONGEST } else { LEAD };
        self.phrase.drain(..self.phrase.len().saturating_sub(most));
    }

    fn phrase_ended(&mut self, phrase: &[f32]) {
        self.phrase.clear();
        self.fresh = 0;
        self.speaking = false;
        self.finished.push_back(phrase.to_vec());
        if self.finished.len() > BEHIND {
            self.finished.pop_front();
        }
    }

    /// What to read next, if anything: finished phrases first.
    fn to_read(&self) -> Option<&[f32]> {
        if let Some(phrase) = self.finished.front() {
            return Some(phrase);
        }
        let worth_it = self.speaking && self.phrase.len() >= SHORTEST && self.fresh >= FRESH;
        worth_it.then_some(self.phrase.as_slice())
    }

    /// Takes in what `to_read` turned out to say, and answers with what to show.
    fn read(&mut self, text: &str) -> String {
        let shown = [self.said.as_str(), text]
            .iter()
            .flat_map(|part| part.split_whitespace())
            .collect::<Vec<_>>()
            .join(" ");
        let shown = ending(&shown).to_string();
        if self.finished.pop_front().is_some() {
            self.said.clone_from(&shown);
        } else {
            self.fresh = 0;
        }
        shown
    }
}

/// The last words of a text, as many as are shown.
fn ending(text: &str) -> &str {
    let Some((start, _)) = text.char_indices().rev().nth(SHOWN) else {
        return text;
    };
    // Not in the middle of a word, unless there are no spaces, as in Chinese.
    let end = &text[start..];
    end.split_once(' ').map_or(end, |(_, rest)| rest)
}

pub(super) enum Reading {
    Text(String),
    /// The model is needed for something more important.
    Busy,
    /// There will be no words this time.
    GiveUp,
}

impl App {
    /// Whether to show words during the next recording. Never with a model in the cloud: that
    /// would send everything many times over, and cost as much.
    pub(super) fn wants_preview(&self) -> bool {
        let s = self.settings.lock().unwrap();
        let local = s.model_id.as_deref().is_some_and(|id| models::find(id).is_some());
        let slow = self.slow_previews.lock().unwrap();
        let keeps_up = s.model_id != slow.0 || slow.1 < 2;
        s.show_words && s.show_overlay && local && keeps_up && models::vad_path(&self.models_dir()).is_file()
    }

    /// Notes how long a reading took. False once the model is too slow, which is remembered: every
    /// further attempt would only hold up the text.
    fn keeps_up(&self, model: &Option<String>, took: Duration) -> bool {
        let mut slow = self.slow_previews.lock().unwrap();
        let before = if slow.0 == *model { slow.1 } else { 0 };
        *slow = (model.clone(), if took > TOO_SLOW { before + 1 } else { 0 });
        slow.1 < 2
    }

    /// Shows words in the indicator, as long as this recording is the one going on.
    pub(super) fn show_words(&self, id: u64, words: &str) -> bool {
        let flow = self.flow.lock().unwrap();
        let current = flow.recording.as_ref().is_some_and(|session| session.id == id);
        if current {
            rpc::emit("words", words);
        }
        current
    }

    /// Reads sound that is still coming in, unless the model has text to write.
    pub(super) fn read_early(&self, samples: &[f32], settings: &Settings) -> Reading {
        if self.flow.lock().unwrap().is_writing() {
            return Reading::Busy;
        }
        let Ok(mut engine) = self.engine.try_lock() else {
            return Reading::Busy;
        };
        #[cfg(test)]
        if let Some(speech) = self.fake_speech.lock().unwrap().as_mut() {
            return speech(samples).map_or(Reading::GiveUp, Reading::Text);
        }
        match self.ensure_engine(&mut engine) {
            Ok(()) => {}
            Err(_) => return Reading::GiveUp, // the dictation itself will say why
        }
        // None: a model in the cloud was chosen in the meantime.
        let Some(engine) = engine.as_ref() else {
            return Reading::GiveUp;
        };
        Reading::Text(textproc::process(&engine.transcribe(samples), settings))
    }

    /// Listens along with a recording until it ends, and passes on the words so far.
    pub(crate) fn preview(&self, sound: Receiver<Vec<f32>>, ended: &AtomicBool, show: &mut dyn FnMut(&str) -> bool) {
        let Some(vad) = engine::create_vad(&models::vad_path(&self.models_dir()), 0.45, 15.0) else {
            return;
        };
        let settings = self.settings.lock().unwrap().clone();
        let mut words = Words::default();
        let mut pending: Vec<f32> = Vec::new();
        let mut rest_until = Instant::now();
        while let Ok(chunk) = sound.recv() {
            pending.extend_from_slice(&chunk);
            // Everything that came in during the last reading.
            pending.extend(sound.try_iter().flatten());
            let whole = pending.len() - pending.len() % engine::VAD_WINDOW;
            for window in pending[..whole].chunks(engine::VAD_WINDOW) {
                vad.accept_waveform(window);
                words.hear(window, vad.detected());
                engine::drain_vad(&vad, &mut |phrase| words.phrase_ended(phrase));
            }
            pending.drain(..whole);

            if ended.load(Ordering::SeqCst) {
                return;
            }
            if Instant::now() < rest_until {
                continue;
            }
            let Some(samples) = words.to_read() else { continue };
            let start = Instant::now();
            let text = match self.read_early(samples, &settings) {
                Reading::Text(text) => text,
                Reading::Busy => continue,
                Reading::GiveUp => return,
            };
            let took = start.elapsed();
            if !show(&words.read(&text)) {
                return;
            }
            if !self.keeps_up(&settings.model_id, took) {
                show(TOO_SLOW_MESSAGE); // words that stopped following would look like a fault
                return;
            }
            // Rest as long as it worked, to leave half of the processor's time to others.
            rest_until = Instant::now() + took;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sound(seconds: f32) -> Vec<f32> {
        vec![0.1; (seconds * SAMPLE_RATE as f32) as usize]
    }

    #[test]
    fn nothing_is_read_until_somebody_speaks() {
        let mut words = Words::default();
        for _ in 0..100 {
            words.hear(&sound(0.1), false);
            assert!(words.to_read().is_none());
            assert!(words.phrase.len() <= LEAD, "silence must not pile up");
        }
        words.hear(&sound(0.1), true);
        assert_eq!(
            words.to_read().unwrap().len(),
            LEAD + 1600,
            "with the start of the word"
        );
    }

    #[test]
    fn a_phrase_is_read_again_only_when_there_is_more_of_it() {
        let mut words = Words::default();
        words.hear(&sound(1.0), true);
        assert!(words.to_read().is_some());
        assert_eq!(words.read("One"), "One");
        words.hear(&sound(0.2), true);
        assert!(words.to_read().is_none());
        words.hear(&sound(0.3), true);
        assert_eq!(words.to_read().unwrap().len(), sound(1.5).len());
        assert_eq!(
            words.read("One two"),
            "One two",
            "a phrase replaces what it said before"
        );
    }

    #[test]
    fn finished_phrases_stay_and_the_next_one_follows() {
        let mut words = Words::default();
        words.hear(&sound(1.0), true);
        words.read("One too");
        words.phrase_ended(&sound(1.2));
        assert_eq!(words.to_read().unwrap().len(), sound(1.2).len());
        assert_eq!(words.read(" One, two. "), "One, two.");
        assert!(words.to_read().is_none());
        words.hear(&sound(1.0), true);
        assert_eq!(words.read("Three\nfour"), "One, two. Three four");
        assert_eq!(words.read("Three, five"), "One, two. Three, five");
    }

    #[test]
    fn a_model_that_is_behind_catches_up() {
        let mut words = Words::default();
        for seconds in [1.0, 2.0, 3.0, 4.0] {
            words.phrase_ended(&sound(seconds));
        }
        assert_eq!(words.finished.len(), BEHIND);
        assert_eq!(words.to_read().unwrap().len(), sound(3.0).len());
    }

    #[test]
    fn hours_of_speech_take_no_more_memory_than_a_phrase() {
        let mut words = Words::default();
        for _ in 0..300 {
            words.hear(&sound(1.0), true);
            words.read("and so on and so on");
        }
        assert_eq!(words.phrase.len(), LONGEST);
        for _ in 0..300 {
            words.phrase_ended(&sound(0.1));
            words.read("and so on and so on");
        }
        assert!(words.said.chars().count() <= SHOWN);
    }

    #[test]
    fn a_model_that_is_too_slow_is_remembered_until_another_is_chosen() {
        let (tx, _rx) = mpsc::channel();
        let app = App::new(crate::test_support::temp_dir("preview"), tx);
        let vad = models::vad_path(&app.models_dir());
        std::fs::create_dir_all(vad.parent().unwrap()).unwrap();
        std::fs::write(&vad, "").unwrap();
        let [one, two] = [0, 1].map(|i| Some(models::CATALOG[i].id.to_string()));
        {
            let mut settings = app.settings.lock().unwrap();
            settings.show_words = true;
            settings.model_id.clone_from(&one);
        }
        let (quick, slow) = (TOO_SLOW / 2, TOO_SLOW * 2);
        assert!(app.keeps_up(&one, slow), "once can happen to anybody");
        assert!(app.keeps_up(&one, quick) && app.keeps_up(&one, slow));
        assert!(app.keeps_up(&two, slow), "counted for each model");
        assert!(app.keeps_up(&one, slow) && app.wants_preview());
        assert!(!app.keeps_up(&one, slow) && !app.wants_preview());
        app.settings.lock().unwrap().model_id = two;
        assert!(app.wants_preview());
    }

    #[test]
    fn only_the_last_words_are_shown_and_none_is_cut() {
        assert_eq!(ending("short"), "short");
        assert_eq!(ending(""), "");
        let long = "ação número é ".repeat(40);
        let end = ending(long.trim());
        assert!(
            end.chars().count() <= SHOWN && end.chars().count() > SHOWN - 10,
            "{end}"
        );
        assert!(long.contains(&format!(" {end}")), "{end}");
        let chinese = "你".repeat(500);
        assert_eq!(ending(&chinese).chars().count(), SHOWN + 1);
    }
}
