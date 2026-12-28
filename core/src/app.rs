//! Application state, and what happens to a dictation: recorded, transcribed, written.
//! `queue.rs` decides when.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use serde::Serialize;

use crate::audio::{self, Listeners, Recorder, Source, SAMPLE_RATE};
use crate::cloud::Usage;
use crate::engine::{self, Engine};
use crate::history::{self, HistoryItem};
use crate::hotkey::{self, HotkeyCmd};
use crate::paste::NotWritten;
use crate::rewrite::Shape;
use crate::settings::Settings;
use crate::spending::{self, Hour, Spending};
use crate::{cloud, models, paste, rewrite, rpc, textproc};

mod preview;
mod queue;

use queue::Flow;

#[derive(Serialize, Clone)]
pub struct Status {
    /// `idle`, `recording`, `transcribing`, `rewriting`, `done` or `error`.
    pub phase: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// How many dictations are finished but not written yet.
    #[serde(skip_serializing_if = "is_zero")]
    pub waiting: usize,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// What a recording is for, set by the shortcut that started it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// Write what was said.
    Dictate,
    /// Write what was said after a language model has tidied it.
    Rewrite,
    /// Write what the computer is playing (a call, a video), as it is heard.
    Capture,
}

impl Kind {
    fn from_slot(slot: usize) -> Kind {
        match slot {
            hotkey::PASTE_REWRITE | hotkey::TYPE_REWRITE => Kind::Rewrite,
            hotkey::CAPTURE => Kind::Capture,
            _ => Kind::Dictate,
        }
    }
}

/// Writes text to the program in front: the text, how (`Settings::output`), and whether to put
/// the clipboard back. It asks the last one before each step: that waits for a good moment, and
/// answers `false` when the person has changed their mind.
type Deliver = dyn Fn(&str, &str, bool, &dyn Fn() -> bool) -> Result<(), NotWritten> + Send + Sync;

/// How long the microphone test listens.
const MICROPHONE_TEST: Duration = Duration::from_secs(4);

#[derive(Serialize)]
pub struct MicrophoneTest {
    /// See `audio::judge`.
    heard: &'static str,
    /// The chosen microphone, if it was not there and the default one was tested instead.
    missing: Option<String>,
}

/// Said when words could not be written. See `Unwritten`.
const KEPT: &str = "Nothing is lost: open Sayso to get it back.";

/// The most audio to hold on to for another try: 15 minutes at 16 kHz.
const MAX_KEPT_SAMPLES: usize = 15 * 60 * SAMPLE_RATE as usize;

/// One recording, from shortcut press to delivered text.
struct Session {
    /// Tells this recording from later ones.
    id: u64,
    recorder: Recorder,
    /// Set when the person throws it away.
    cancelled: Arc<AtomicBool>,
    /// Whether keys such as Ctrl or Shift are held down for as long as it records.
    holds_modifiers: bool,
    kind: Kind,
    /// The shortcut slot that started it, `None` for the tray menu.
    slot: Option<usize>,
    /// In live mode, the thread that writes text at each pause.
    live: Option<JoinHandle<LiveOutcome>>,
}

struct LiveOutcome {
    text: String,
    samples: usize,
    error: Option<String>,
    /// The part of `text` that could not be written.
    undelivered: String,
    /// What could not be transcribed.
    failed_audio: Vec<f32>,
    /// What the cloud charged for it, in US dollars.
    cost: f64,
}

/// The text of a recording, and what came with it.
pub(crate) struct Transcript {
    pub text: String,
    /// Set when the cloud model failed and a model on this computer wrote the text instead.
    pub warning: Option<String>,
    /// What the cloud charged, in US dollars. Zero for a model on this computer.
    pub cost: f64,
}

/// What somebody said that did not reach the cursor. Held in memory only, until they take it,
/// throw it away, or quit.
#[derive(Default)]
struct Unwritten {
    /// Transcribed, but not written.
    text: String,
    /// Not transcribed yet.
    audio: Vec<f32>,
}

/// What the interface shows about it.
#[derive(Serialize, Debug, PartialEq)]
pub struct UnwrittenInfo {
    pub text: String,
    /// Seconds of audio that can be tried again.
    pub seconds: f64,
}

/// A dictation as it was, or should have been, written.
#[derive(Clone)]
struct Last {
    text: String,
    output: String,
}

/// Stands in for the speech models in tests.
#[cfg(test)]
pub type FakeSpeech = Box<dyn FnMut(&[f32]) -> Result<String, String> + Send>;

pub struct App {
    pub data_dir: PathBuf,
    pub settings: Mutex<Settings>,
    pub history: Mutex<Vec<HistoryItem>>,
    /// What is being recorded and written.
    flow: Mutex<Flow>,
    flow_changed: Condvar,
    /// Held while text is written, so that two pieces never mix.
    delivering: Mutex<()>,
    /// What was said last, to write it again. In memory only.
    last: Mutex<Option<Last>>,
    engine: Mutex<Option<Engine>>,
    /// One flag per shortcut slot.
    key_down: [AtomicBool; hotkey::SLOTS],
    /// OpenRouter key. Held in memory only; the shell stores it encrypted and passes it in.
    api_key: Mutex<Option<String>>,
    downloads: Mutex<HashMap<String, Arc<AtomicBool>>>,
    hotkey_tx: Mutex<Sender<HotkeyCmd>>,
    /// What the cloud has cost, per hour, and since Sayso started.
    spending: Mutex<(Vec<Hour>, Hour)>,
    /// Things the person should know about until they are solved, by what they are about.
    problems: Mutex<BTreeMap<String, String>>,
    unwritten: Mutex<Unwritten>,
    /// The chosen microphone, once the person was told that it is not there.
    missing_mic: Mutex<Option<String>>,
    next_session: AtomicU64,
    /// The model that was last too slow to show words early, and how many times in a row.
    slow_previews: Mutex<(Option<String>, u32)>,
    deliver: Box<Deliver>,
    #[cfg(test)]
    pub fake_speech: Mutex<Option<FakeSpeech>>,
}

fn emit_status(phase: &'static str, message: Option<String>) {
    let waiting = 0;
    rpc::emit(
        "status",
        Status {
            phase,
            message,
            waiting,
        },
    );
}

/// Too much is waiting to be written. Without a word, people would speak and nobody would hear.
fn still_writing() {
    emit_status(
        "transcribing",
        Some("Still writing what you said before. Wait a moment.".into()),
    );
}

/// Reads a WAV file. Anything that is not an ordinary file is refused first: on Windows a
/// name like `CON` opens the console, and reading from it would wait forever.
fn read_wave(path: &str) -> Result<sherpa_onnx::Wave, String> {
    if path.contains('\0') || !std::fs::metadata(path).map(|m| m.is_file()).unwrap_or(false) {
        return Err("That is not a file that can be read.".into());
    }
    sherpa_onnx::Wave::read(path).ok_or_else(|| "Could not read that file. Only WAV audio is supported.".to_string())
}

impl App {
    pub fn new(data_dir: PathBuf, hotkey_tx: Sender<HotkeyCmd>) -> Self {
        Self::with_delivery(data_dir, hotkey_tx, Box::new(paste::deliver))
    }

    pub fn with_delivery(data_dir: PathBuf, hotkey_tx: Sender<HotkeyCmd>, deliver: Box<Deliver>) -> Self {
        let (settings, problem) = Settings::load(&data_dir.join("settings.json"));
        let history = history::load(&data_dir.join("history.json"));
        let spent = spending::load(&data_dir.join("spending.json"));
        let app = Self {
            data_dir,
            settings: Mutex::new(settings),
            history: Mutex::new(history),
            flow: Mutex::default(),
            flow_changed: Condvar::new(),
            delivering: Mutex::default(),
            last: Mutex::default(),
            engine: Mutex::new(None),
            key_down: std::array::from_fn(|_| AtomicBool::new(false)),
            api_key: Mutex::new(None),
            downloads: Mutex::new(HashMap::new()),
            hotkey_tx: Mutex::new(hotkey_tx),
            spending: Mutex::new((spent, Hour::default())),
            problems: Mutex::default(),
            unwritten: Mutex::default(),
            missing_mic: Mutex::default(),
            next_session: AtomicU64::new(0),
            slow_previews: Mutex::default(),
            deliver,
            #[cfg(test)]
            fake_speech: Mutex::default(),
        };
        app.set_problem("settings", problem);
        app
    }

    // ---- problems -------------------------------------------------------

    /// Notes something the person should know about, or that it is solved. Unlike an event, it
    /// is still there when the window opens later.
    pub fn set_problem(&self, about: &str, problem: Option<String>) {
        let mut problems = self.problems.lock().unwrap();
        if problems.get(about) == problem.as_ref() {
            return;
        }
        match problem {
            Some(problem) => problems.insert(about.to_string(), problem),
            None => problems.remove(about),
        };
        rpc::emit("problems-changed", &*problems);
    }

    pub fn problems(&self) -> BTreeMap<String, String> {
        self.problems.lock().unwrap().clone()
    }

    // ---- what could not be written --------------------------------------

    /// Holds on to words that did not reach the cursor. Returns whether there were any.
    fn keep_unwritten(&self, text: &str, audio: &[f32]) -> bool {
        if text.trim().is_empty() && audio.is_empty() {
            return false;
        }
        {
            let mut kept = self.unwritten.lock().unwrap();
            if !kept.text.is_empty() && !kept.text.ends_with(char::is_whitespace) {
                kept.text.push(' ');
            }
            kept.text.push_str(text);
            if !kept.audio.is_empty() && !audio.is_empty() {
                // A pause, so two recordings do not run into each other.
                kept.audio.extend([0.0; SAMPLE_RATE as usize / 2]);
            }
            kept.audio.extend_from_slice(audio);
            let too_much = kept.audio.len().saturating_sub(MAX_KEPT_SAMPLES);
            kept.audio.drain(..too_much);
        }
        rpc::emit("unwritten-changed", ());
        true
    }

    pub fn unwritten(&self) -> Option<UnwrittenInfo> {
        let kept = self.unwritten.lock().unwrap();
        (!kept.text.is_empty() || !kept.audio.is_empty()).then(|| UnwrittenInfo {
            text: kept.text.trim_end().to_string(),
            seconds: kept.audio.len() as f64 / SAMPLE_RATE as f64,
        })
    }

    /// Transcribes the audio that failed before. The text is put with the rest for the person
    /// to copy: the cursor is in Sayso's own window now.
    pub fn retry_unwritten(&self) -> Result<(), String> {
        let audio = std::mem::take(&mut self.unwritten.lock().unwrap().audio);
        if audio.is_empty() {
            return Ok(());
        }
        let transcript = self.transcribe(&audio).inspect_err(|_| {
            self.keep_unwritten("", &audio);
        })?;
        let settings = self.settings.lock().unwrap().clone();
        let text = textproc::process(&transcript.text, &settings);
        let duration_ms = audio.len() as u64 * 1000 / SAMPLE_RATE as u64;
        self.remember(&text, duration_ms, false, transcript.cost);
        if !self.keep_unwritten(&text, &[]) {
            rpc::emit("unwritten-changed", ());
            return Err("There were no words in that recording.".into());
        }
        Ok(())
    }

    /// Listens to the chosen microphone for a few seconds and says how well it hears. Neither the
    /// sound nor any words leave this function: the interface may call it, and must not be able
    /// to listen in.
    pub fn test_microphone(&self) -> Result<MicrophoneTest, String> {
        if self.flow.lock().unwrap().recording.is_some() {
            return Err("Sayso is listening to you right now. Try again when you are done.".into());
        }
        let device = self.settings.lock().unwrap().input_device.clone();
        let mut recorder = audio::start(Source::Microphone(device), Listeners::default(), || {})?;
        let missing = recorder.missing.take();
        std::thread::sleep(MICROPHONE_TEST);
        let recording = recorder.finish()?;
        match recording.ended {
            Some(why) => Err(why),
            None => Ok(MicrophoneTest {
                heard: audio::judge(&recording.samples),
                missing,
            }),
        }
    }

    pub fn discard_unwritten(&self) {
        *self.unwritten.lock().unwrap() = Unwritten::default();
        rpc::emit("unwritten-changed", ());
    }

    pub fn models_dir(&self) -> PathBuf {
        self.data_dir.join("models")
    }

    pub fn status(&self) -> Status {
        self.flow.lock().unwrap().status()
    }

    fn set_hotkey(&self, slot: usize, shortcut: Option<String>) -> Result<(), String> {
        let (tx, rx) = mpsc::channel();
        self.hotkey_tx
            .lock()
            .unwrap()
            .send(HotkeyCmd::Set(slot, shortcut, tx))
            .map_err(|_| "The shortcut service is not running.".to_string())?;
        rx.recv_timeout(Duration::from_secs(3))
            .map_err(|_| "The shortcut service did not answer.".to_string())?
    }

    /// Lets go of every shortcut while the interface records a new one, or takes them back.
    /// Otherwise a key that is already a shortcut would start a dictation instead.
    pub fn pause_shortcuts(&self, paused: bool) -> Result<(), String> {
        let (tx, rx) = mpsc::channel();
        self.hotkey_tx
            .lock()
            .unwrap()
            .send(HotkeyCmd::Pause(paused, tx))
            .map_err(|_| "The shortcut service is not running.".to_string())?;
        rx.recv_timeout(Duration::from_secs(3))
            .map_err(|_| "The shortcut service did not answer.".to_string())
    }

    pub fn set_api_key(&self, key: Option<String>) {
        *self.api_key.lock().unwrap() = key;
    }

    pub fn has_api_key(&self) -> bool {
        self.api_key.lock().unwrap().is_some()
    }

    /// What the OpenRouter account behind the key has spent, across every app that uses it.
    pub fn account_usage(&self) -> Result<cloud::AccountUsage, String> {
        let key = self
            .api_key
            .lock()
            .unwrap()
            .clone()
            .ok_or("Add your OpenRouter API key first.")?;
        cloud::account_usage(&key)
    }

    // ---- spending -------------------------------------------------------

    /// Adds what a cloud request cost to the running totals.
    fn charge(&self, usage: Usage, rewrite: bool) {
        if usage.requests == 0 {
            return;
        }
        let mut spent = self.spending.lock().unwrap();
        let (hours, session) = &mut *spent;
        spending::add_to(session, usage, rewrite);
        spending::record(hours, spending::current_hour(), usage, rewrite);
        spending::save(&self.data_dir.join("spending.json"), hours);
        rpc::emit("spending-changed", ());
    }

    pub fn spending(&self) -> Spending {
        let spent = self.spending.lock().unwrap();
        Spending {
            session: spent.1,
            hours: spent.0.clone(),
        }
    }

    // ---- settings -------------------------------------------------------

    pub fn save_settings(self: &Arc<Self>, mut new: Settings) -> Result<(), String> {
        let old = self.settings.lock().unwrap().clone();
        for mode in [
            &mut new.mode,
            &mut new.typing_mode,
            &mut new.rewrite_mode,
            &mut new.typing_rewrite_mode,
        ] {
            if !matches!(mode.as_str(), "hold" | "toggle") {
                *mode = "hold".into();
            }
        }
        if !matches!(new.output.as_str(), "paste" | "type" | "copy") {
            new.output = "paste".into();
        }

        if !matches!(new.timing.as_str(), "after" | "live") {
            new.timing = "after".into();
        }
        if !rewrite::STYLES.contains(&new.rewrite_style.as_str()) {
            new.rewrite_style = "plain".into();
        }
        if new.rewrite_model.trim().is_empty() {
            new.rewrite_model = Settings::default().rewrite_model;
        }
        if new.rewrite_prompt.trim().is_empty() {
            new.rewrite_prompt = Settings::default().rewrite_prompt;
        }

        let (want, have) = (new.shortcuts(), old.shortcuts());
        let mut triggers = Vec::new();
        for shortcut in want.iter().flatten() {
            let trigger = hotkey::parse(shortcut)?;
            if triggers.contains(&trigger) {
                return Err("Another Sayso shortcut already uses that. Each one must be different.".into());
            }
            triggers.push(trigger);
        }
        if want != have {
            // Free the optional shortcuts that are changing first, so swapping two never collides.
            for slot in 1..hotkey::SLOTS {
                if want[slot] != have[slot] {
                    self.set_hotkey(slot, None)?;
                }
            }
            let applied = (0..hotkey::SLOTS)
                .filter(|&slot| want[slot] != have[slot])
                .try_for_each(|slot| self.set_hotkey(slot, want[slot].clone()));
            if let Err(e) = applied {
                // Put everything back the way it was.
                for slot in 1..hotkey::SLOTS {
                    let _ = self.set_hotkey(slot, None);
                }
                for (slot, shortcut) in have.iter().enumerate() {
                    let _ = self.set_hotkey(slot, shortcut.clone());
                }
                return Err(e);
            }
        }

        new.save(&self.data_dir.join("settings.json"))?;
        let engine_changed = new.model_id != old.model_id || new.language != old.language;
        *self.settings.lock().unwrap() = new;
        if engine_changed {
            self.warm_engine();
        }
        Ok(())
    }

    // ---- models ---------------------------------------------------------

    pub fn downloading(&self) -> HashSet<String> {
        self.downloads.lock().unwrap().keys().cloned().collect()
    }

    pub fn begin_download(&self, id: &str) -> Result<Arc<AtomicBool>, String> {
        let mut downloads = self.downloads.lock().unwrap();
        if downloads.contains_key(id) {
            return Err("This model is already downloading.".into());
        }
        let cancel = Arc::new(AtomicBool::new(false));
        downloads.insert(id.to_string(), cancel.clone());
        Ok(cancel)
    }

    pub fn end_download(&self, id: &str) {
        self.downloads.lock().unwrap().remove(id);
    }

    pub fn cancel_download(&self, id: &str) {
        if let Some(cancel) = self.downloads.lock().unwrap().get(id) {
            cancel.store(true, Ordering::SeqCst);
        }
    }

    /// A finished download becomes the active model when none is chosen yet.
    pub fn on_model_installed(self: &Arc<Self>, id: &str) {
        let mut settings = self.settings.lock().unwrap().clone();
        if settings.model_id.is_none() {
            settings.model_id = Some(id.to_string());
            if let Err(e) = self.save_settings(settings.clone()) {
                eprintln!("could not select the new model: {e}");
            }
            rpc::emit("settings-changed", settings);
        } else if settings.model_id.as_deref() == Some(id) {
            self.warm_engine();
        }
    }

    pub fn delete_model(&self, id: &str) -> Result<(), String> {
        let model = models::find(id).ok_or_else(|| format!("Unknown model: {id}"))?;
        if self.downloads.lock().unwrap().contains_key(id) {
            return Err("Cancel the download first.".into());
        }
        {
            // Release the files before deleting them (required on Windows).
            let mut engine = self.engine.lock().unwrap();
            if engine.as_ref().map(|e| e.model_id == id).unwrap_or(false) {
                *engine = None;
            }
        }
        let dir = model.dir(&self.models_dir());
        if dir.exists() {
            std::fs::remove_dir_all(&dir).map_err(|e| format!("Could not delete the model: {e}"))?;
        }
        let mut settings = self.settings.lock().unwrap();
        if settings.model_id.as_deref() == Some(id) {
            settings.model_id = None;
            let _ = settings.save(&self.data_dir.join("settings.json"));
            rpc::emit("settings-changed", settings.clone());
        }
        Ok(())
    }

    /// Loads the selected model in the background so the first dictation is fast.
    pub fn warm_engine(self: &Arc<Self>) {
        let app = self.clone();
        std::thread::spawn(move || {
            let mut engine = app.engine.lock().unwrap();
            if let Err(e) = app.ensure_engine(&mut engine) {
                eprintln!("model not ready: {e}");
            }
        });
    }

    fn ensure_engine(&self, slot: &mut Option<Engine>) -> Result<(), String> {
        let (model_id, language) = {
            let s = self.settings.lock().unwrap();
            (s.model_id.clone(), s.language.clone())
        };
        let model_id = model_id.ok_or("Choose a speech model first.")?;
        if cloud::find(&model_id).is_some() {
            // Nothing to load, and the memory a local model holds is better given back.
            *slot = None;
            return Ok(());
        }
        let model = models::find(&model_id).ok_or("The selected model no longer exists. Choose another one.")?;
        self.load_engine(slot, model, &language)
    }

    fn load_engine(&self, slot: &mut Option<Engine>, model: &models::ModelDef, language: &str) -> Result<(), String> {
        let language = model.resolve_language(language);
        if let Some(engine) = slot.as_ref() {
            if engine.model_id == model.id && engine.language == language {
                return Ok(());
            }
        }
        *slot = None; // free the old model before loading the new one
        rpc::emit("engine", "loading");
        let loaded = Engine::load(model, &self.models_dir(), &language);
        rpc::emit("engine", if loaded.is_ok() { "ready" } else { "failed" });
        *slot = Some(loaded?);
        Ok(())
    }

    /// Transcribes a WAV file with the selected model. Nothing is pasted or saved.
    pub fn transcribe_file(&self, path: &str) -> Result<String, String> {
        let wave = read_wave(path)?;
        let samples = audio::resample(wave.samples(), wave.sample_rate() as u32);
        let raw = self.transcribe_samples(&samples)?;
        let settings = self.settings.lock().unwrap().clone();
        Ok(textproc::process(&raw, &settings))
    }

    /// Runs a WAV file through the live-writing path as if it were being spoken, and returns
    /// the pieces in the order they would have been written. Nothing is pasted.
    pub fn transcribe_file_live(&self, path: &str) -> Result<Vec<String>, String> {
        let wave = read_wave(path)?;
        let samples = audio::resample(wave.samples(), wave.sample_rate() as u32);
        // 50 ms chunks, the same size the recorder sends.
        self.transcribe_live(&samples, SAMPLE_RATE as usize / 20)
    }

    /// Feeds 16 kHz audio through the live-writing path in chunks of `chunk` samples and
    /// returns the pieces of text in order.
    pub(crate) fn transcribe_live(&self, samples: &[f32], chunk: usize) -> Result<Vec<String>, String> {
        let (tx, rx) = mpsc::channel();
        for piece in samples.chunks(chunk.max(1)) {
            let _ = tx.send(piece.to_vec());
        }
        drop(tx);
        let mut pieces = Vec::new();
        let never = AtomicBool::new(false);
        let outcome = self.live_worker(rx, &never, &never, &mut |text| {
            pieces.push(text.to_string());
            Ok(())
        });
        match outcome.error {
            Some(e) => Err(e),
            None => Ok(pieces),
        }
    }

    /// Rewrites `text` with the configured model. Used by the "try it" box in the interface.
    pub fn rewrite_text(&self, text: &str) -> Result<String, String> {
        let key = self
            .api_key
            .lock()
            .unwrap()
            .clone()
            .ok_or("Add your OpenRouter API key first.")?;
        let s = self.settings.lock().unwrap().clone();
        // Shown in the window, where a line break is harmless.
        let shape = Shape::new(&s.rewrite_style, "copy");
        let (text, cost) = rewrite::rewrite(&key, &s.rewrite_model, &s.rewrite_prompt, shape, text)?;
        self.charge(
            Usage {
                cost,
                seconds: 0.0,
                requests: 1,
            },
            true,
        );
        Ok(text)
    }

    // ---- history --------------------------------------------------------

    fn save_history(&self, items: &[HistoryItem]) {
        history::save(&self.data_dir.join("history.json"), items);
        rpc::emit("history-changed", ());
    }

    pub fn delete_history_item(&self, id: u64) {
        let mut items = self.history.lock().unwrap();
        items.retain(|i| i.id != id);
        self.save_history(&items);
    }

    pub fn clear_history(&self) {
        let mut items = self.history.lock().unwrap();
        items.clear();
        self.save_history(&items);
        *self.last.lock().unwrap() = None;
        // "Delete all" also means what was set aside from a damaged file.
        let _ = std::fs::remove_file(crate::settings::damaged_path(&self.data_dir.join("history.json")));
    }

    // ---- dictation ------------------------------------------------------

    /// Called on the hotkey thread for every press and release.
    pub fn on_hotkey(self: &Arc<Self>, slot: usize, pressed: bool) {
        let kind = Kind::from_slot(slot);
        let hold = self.settings.lock().unwrap().holds(slot);
        if pressed {
            // Ignore keyboard auto-repeat.
            if self.key_down[slot].swap(true, Ordering::SeqCst) {
                return;
            }
            match slot {
                hotkey::CANCEL => return self.cancel(),
                hotkey::AGAIN => return self.again(),
                _ => {}
            }
            if hold {
                self.start_recording(kind, Some(slot));
            } else {
                self.toggle(kind, Some(slot));
            }
        } else {
            self.key_down[slot].store(false, Ordering::SeqCst);
            if hold {
                // Releasing one shortcut must not end a recording another one started.
                self.stop_recording(Some(slot));
            }
        }
    }

    pub fn toggle(self: &Arc<Self>, kind: Kind, slot: Option<usize>) {
        let recording = self.flow.lock().unwrap().recording.is_some();
        if recording {
            self.stop_recording(None);
        } else {
            self.start_recording(kind, slot);
        }
    }

    fn start_recording(self: &Arc<Self>, kind: Kind, slot: Option<usize>) {
        let mut flow = self.flow.lock().unwrap();
        if flow.recording.is_some() {
            return;
        }
        if flow.is_full() {
            return still_writing();
        }
        let (model_id, device, timing, holds_modifiers) = {
            let s = self.settings.lock().unwrap();
            let holds_modifiers = slot.is_some_and(|slot| s.holds_modifiers(slot));
            (
                s.model_id.clone(),
                s.input_device.clone(),
                s.timing.clone(),
                holds_modifiers,
            )
        };
        if let Some(model) = model_id.as_deref().and_then(cloud::find) {
            if !self.has_api_key() {
                emit_status(
                    "error",
                    Some(format!(
                        "Add your OpenRouter API key under Rewrite to use {}",
                        model.name
                    )),
                );
                return;
            }
        } else {
            let installed = model_id
                .as_deref()
                .and_then(models::find)
                .map(|m| m.is_installed(&self.models_dir()))
                .unwrap_or(false);
            if !installed {
                emit_status("error", Some("Download a speech model first".into()));
                return;
            }
        }
        if kind == Kind::Rewrite && self.api_key.lock().unwrap().is_none() {
            emit_status("error", Some("Add your OpenRouter API key under Rewrite first".into()));
            return;
        }

        // Writing while the sound is still coming in needs the voice-activity model to find
        // the pauses. Computer audio is always written that way.
        let has_vad = models::vad_path(&self.models_dir()).is_file();
        let live = match kind {
            Kind::Dictate => timing == "live" && has_vad,
            Kind::Rewrite => false,
            Kind::Capture => true,
        };
        if kind == Kind::Capture && !has_vad {
            emit_status(
                "error",
                Some("The voice-activity model is missing. Download any speech model again to fetch it.".into()),
            );
            return;
        }
        let (live_tx, live_rx) = if live {
            let (tx, rx) = mpsc::channel();
            (Some(tx), Some(rx))
        } else {
            (None, None)
        };
        let (preview_tx, preview_rx) = if self.wants_preview() {
            let (tx, rx) = mpsc::channel();
            (Some(tx), Some(rx))
        } else {
            (None, None)
        };
        let listeners = Listeners {
            live: live_tx,
            preview: preview_tx,
        };
        let source = match kind {
            Kind::Capture => Source::SystemAudio,
            _ => Source::Microphone(device),
        };

        let id = self.next_session.fetch_add(1, Ordering::SeqCst);
        let app = self.clone();
        let on_end = move || {
            // On a thread of its own, because the recording waits for this to return.
            std::thread::spawn(move || app.recording_ended(id));
        };
        match audio::start(source, listeners, on_end) {
            Ok(recorder) => {
                let ended = recorder.stopping();
                let cancelled = Arc::<AtomicBool>::default();
                let stop_writing = cancelled.clone();
                if let Some(rx) = preview_rx {
                    let (app, ended) = (self.clone(), ended.clone());
                    // Nobody waits for this one: it notices by itself that the recording ended.
                    std::thread::spawn(move || app.preview(rx, &ended, &mut |words| app.show_words(id, words)));
                }
                let worker = live_rx.map(|rx| {
                    let app = self.clone();
                    std::thread::spawn(move || {
                        let output = app.settings.lock().unwrap().output_for(slot).to_string();
                        app.live_worker(rx, &ended, &stop_writing, &mut |text| {
                            // What was said before this goes first.
                            app.wait_for_turn(id, &stop_writing);
                            app.write_out(text, &output, &stop_writing)
                        })
                    })
                });
                flow.recording = Some(Session {
                    id,
                    recorder,
                    cancelled,
                    holds_modifiers,
                    kind,
                    slot,
                    live: worker,
                });
                flow.announce();
            }
            Err(e) => emit_status("error", Some(e)),
        }
    }

    /// Pretends that a shortcut slot has started a recording, without opening a microphone.
    #[cfg(test)]
    pub fn fake_recording(&self, slot: usize) {
        self.fake_recorder(slot, Recorder::fake(Vec::new(), None));
    }

    #[cfg(test)]
    fn fake_recorder(&self, slot: usize, recorder: Recorder) {
        let holds_modifiers = self.settings.lock().unwrap().holds_modifiers(slot);
        self.flow.lock().unwrap().recording = Some(Session {
            id: self.next_session.fetch_add(1, Ordering::SeqCst),
            recorder,
            cancelled: Arc::default(),
            holds_modifiers,
            kind: Kind::from_slot(slot),
            slot: Some(slot),
            live: None,
        });
    }

    pub(crate) fn transcribe_samples(&self, samples: &[f32]) -> Result<String, String> {
        self.transcribe(samples).map(|t| t.text)
    }

    /// Transcribes 16 kHz audio with the chosen model, in the cloud or on this computer. When
    /// a cloud model fails, a model on this computer writes the text instead, if there is one,
    /// so nothing that was said is lost.
    pub(crate) fn transcribe(&self, samples: &[f32]) -> Result<Transcript, String> {
        #[cfg(test)]
        if let Some(speech) = self.fake_speech.lock().unwrap().as_mut() {
            return speech(samples).map(|text| Transcript {
                text,
                warning: None,
                cost: 0.0,
            });
        }
        let settings = self.settings.lock().unwrap().clone();
        let Some(model) = settings.model_id.as_deref().and_then(cloud::find) else {
            let mut engine = self.engine.lock().unwrap();
            self.ensure_engine(&mut engine)?;
            let text = engine.as_ref().expect("engine loaded").transcribe(samples);
            return Ok(Transcript {
                text,
                warning: None,
                cost: 0.0,
            });
        };
        let key = self.api_key.lock().unwrap().clone();
        let mut usage = Usage::default();
        let result = match key {
            Some(key) => cloud::transcribe(
                &key,
                model.id,
                samples,
                &settings.language,
                &cloud::keyterms(&settings.replacements),
                &mut usage,
            ),
            None => Err(format!(
                "Add your OpenRouter API key under Rewrite to use {}.",
                model.name
            )),
        };
        // Charged even when a later piece of a long recording failed.
        self.charge(usage, false);
        let error = match result {
            Ok(text) => {
                return Ok(Transcript {
                    text,
                    warning: None,
                    cost: usage.cost,
                })
            }
            Err(e) => e,
        };
        let Some(local) = models::first_installed(&self.models_dir()) else {
            return Err(error);
        };
        let mut engine = self.engine.lock().unwrap();
        self.load_engine(&mut engine, local, &settings.language)?;
        Ok(Transcript {
            text: engine.as_ref().expect("engine loaded").transcribe(samples),
            warning: Some(format!(
                "{error} Your words were transcribed on this computer with {} instead.",
                local.name
            )),
            cost: usage.cost,
        })
    }

    fn set_last(&self, text: &str, output: &str) {
        if !text.trim().is_empty() {
            *self.last.lock().unwrap() = Some(Last {
                text: text.to_string(),
                output: output.to_string(),
            });
        }
    }

    pub(crate) fn remember(&self, text: &str, duration_ms: u64, rewritten: bool, cost: f64) {
        let (save, model) = {
            let s = self.settings.lock().unwrap();
            (s.save_history, s.model_id.clone().unwrap_or_default())
        };
        if !save || text.trim().is_empty() {
            return;
        }
        let mut items = self.history.lock().unwrap();
        items.insert(
            0,
            HistoryItem {
                id: history::now_ms(),
                words: textproc::word_count(text),
                text: text.trim_end().to_string(),
                model,
                duration_ms,
                rewritten,
                cost: (cost > 0.0).then_some(cost),
            },
        );
        items.truncate(history::MAX_ITEMS);
        self.save_history(&items);
    }

    /// Returns `Ok(true)` if text was delivered, `Ok(false)` if there was nothing to say. An
    /// error is what the person should know, which can also be about words that were written.
    fn finish_session(&self, mut session: Session) -> Result<bool, String> {
        let mut notes = Vec::new();
        {
            // Say it once, not after every dictation.
            let mut told = self.missing_mic.lock().unwrap();
            let missing = session.recorder.missing.take();
            if let Some(name) = missing.as_ref().filter(|name| told.as_ref() != Some(name)) {
                notes.push(format!("{name} is not connected, so the default microphone was used."));
            }
            *told = missing;
        }
        let result = self.write_session(session, &mut notes);
        if notes.is_empty() {
            return result;
        }
        notes.extend(result.err());
        Err(notes.join(" "))
    }

    fn write_session(&self, session: Session, notes: &mut Vec<String>) -> Result<bool, String> {
        let Session {
            recorder,
            cancelled,
            kind,
            slot,
            live,
            ..
        } = session;

        if let Some(worker) = live {
            // Ending the recording closes the audio channel, which lets the worker finish.
            notes.extend(recorder.finish().ok().and_then(|r| r.ended));
            let outcome = worker
                .join()
                .map_err(|_| "Live writing stopped unexpectedly.".to_string())?;
            let duration_ms = outcome.samples as u64 * 1000 / SAMPLE_RATE as u64;
            self.remember(&outcome.text, duration_ms, false, outcome.cost);
            if cancelled.load(Ordering::SeqCst) {
                return Ok(false);
            }
            let output = self.settings.lock().unwrap().output_for(slot).to_string();
            self.set_last(&outcome.text, &output);
            let kept = self.keep_unwritten(&outcome.undelivered, &outcome.failed_audio);
            return match outcome.error {
                Some(e) if kept => Err(format!("{e} {KEPT}")),
                Some(e) => Err(e),
                None => Ok(!outcome.text.is_empty()),
            };
        }

        let recording = recorder.finish()?;
        notes.extend(recording.ended);
        let samples = recording.samples;
        let duration_ms = samples.len() as u64 * 1000 / SAMPLE_RATE as u64;
        if duration_ms < 300 {
            return Ok(false); // an accidental tap
        }
        if audio::peak(&samples) < 0.004 {
            return Err("Heard only silence. Check the microphone in Settings.".into());
        }

        let thrown_away = || cancelled.load(Ordering::SeqCst);
        if thrown_away() {
            return Ok(false);
        }
        let transcript = match self.transcribe(&samples) {
            _ if thrown_away() => return Ok(false),
            Ok(transcript) => transcript,
            Err(e) => {
                self.keep_unwritten("", &samples);
                return Err(format!("{e} {KEPT}"));
            }
        };
        // A cloud model that failed: the words are still written, so say why only afterwards.
        notes.extend(transcript.warning);
        let settings = self.settings.lock().unwrap().clone();
        let text = textproc::process(&transcript.text, &settings);
        if text.is_empty() {
            return Ok(false);
        }

        // Into the history first: if the text then cannot be written, it is not lost.
        let write = |text: &str, rewritten: bool, cost: f64| {
            self.remember(text, duration_ms, rewritten, cost);
            let output = settings.output_for(slot);
            self.set_last(text, output);
            match self.write_out(text, output, &cancelled) {
                Err(e) if !thrown_away() => {
                    self.keep_unwritten(&text[e.written..], &[]);
                    Err(format!("{} {KEPT}", e.why))
                }
                _ => Ok(()),
            }
        };
        if kind != Kind::Rewrite {
            write(&text, false, transcript.cost)?;
            return Ok(true);
        }

        self.set_rewriting(&cancelled);
        let key = self.api_key.lock().unwrap().clone();
        let rewritten = match key {
            Some(key) => rewrite::rewrite(
                &key,
                &settings.rewrite_model,
                &settings.rewrite_prompt,
                Shape::new(&settings.rewrite_style, settings.output_for(slot)),
                &text,
            ),
            None => Err("Add your OpenRouter API key under Rewrite first.".to_string()),
        };
        if let Ok((_, cost)) = &rewritten {
            self.charge(
                Usage {
                    cost: *cost,
                    seconds: 0.0,
                    requests: 1,
                },
                true,
            );
        }
        if thrown_away() {
            return Ok(false);
        }
        match rewritten {
            Ok((mut better, cost)) => {
                if settings.trailing_space && !better.ends_with('\n') {
                    better.push(' ');
                }
                write(&better, true, transcript.cost + cost)?;
                Ok(true)
            }
            Err(e) => {
                // Don't lose what was said: deliver the plain transcript and say why.
                write(&text, false, transcript.cost).map_err(|not_written| format!("{e} {not_written}"))?;
                Err(format!("{e} Your words were written without the rewrite."))
            }
        }
    }

    /// Live mode: receives 16 kHz audio while recording and writes each utterance as soon as
    /// the speaker pauses. `ended` is set once the recording is over.
    fn live_worker(
        &self,
        audio: Receiver<Vec<f32>>,
        ended: &AtomicBool,
        cancelled: &AtomicBool,
        deliver: &mut dyn FnMut(&str) -> Result<(), NotWritten>,
    ) -> LiveOutcome {
        let mut writer = LiveWriter::new(self, ended, cancelled, deliver);
        let mut samples = 0usize;
        let Some(vad) = engine::create_vad(&models::vad_path(&self.models_dir()), 0.45, 15.0) else {
            for chunk in audio {
                samples += chunk.len();
                writer.keep_audio(&chunk);
            }
            return LiveOutcome {
                error: Some("Live writing could not start: the voice-activity model did not load.".into()),
                ..writer.finish(samples)
            };
        };

        let mut pending: Vec<f32> = Vec::new();
        for chunk in audio {
            samples += chunk.len();
            pending.extend_from_slice(&chunk);
            let mut used = 0;
            while pending.len() - used >= engine::VAD_WINDOW {
                vad.accept_waveform(&pending[used..used + engine::VAD_WINDOW]);
                used += engine::VAD_WINDOW;
                engine::drain_vad(&vad, &mut |segment| writer.write(segment));
            }
            pending.drain(..used);
        }
        if !pending.is_empty() {
            pending.resize(engine::VAD_WINDOW, 0.0);
            vad.accept_waveform(&pending);
        }
        vad.flush();
        engine::drain_vad(&vad, &mut |segment| writer.write(segment));
        writer.finish(samples)
    }
}

/// Writes one utterance after another while somebody is still speaking. A failure never drops
/// what comes after it: text that could not be written goes out with the next piece, and audio
/// that could not be transcribed is kept.
struct LiveWriter<'a> {
    app: &'a App,
    ended: &'a AtomicBool,
    cancelled: &'a AtomicBool,
    deliver: &'a mut dyn FnMut(&str) -> Result<(), NotWritten>,
    settings: Settings,
    text: String,
    /// The end of `text`, which goes out with the next piece.
    undelivered: String,
    /// The rest of a piece that stopped because the person went to another window. It belongs
    /// in the first one, so it is not written into whatever comes next.
    left_behind: String,
    failed_audio: Vec<f32>,
    /// Whether the last utterance could not be transcribed.
    failing: bool,
    not_delivered: Option<String>,
    not_transcribed: Option<String>,
    warning: Option<String>,
    cost: f64,
}

impl<'a> LiveWriter<'a> {
    fn new(
        app: &'a App,
        ended: &'a AtomicBool,
        cancelled: &'a AtomicBool,
        deliver: &'a mut dyn FnMut(&str) -> Result<(), NotWritten>,
    ) -> Self {
        let mut settings = app.settings.lock().unwrap().clone();
        // Pieces are written one after another, so each needs a separator.
        settings.trailing_space = true;
        Self {
            app,
            ended,
            cancelled,
            deliver,
            settings,
            text: String::new(),
            undelivered: String::new(),
            left_behind: String::new(),
            failed_audio: Vec::new(),
            failing: false,
            not_delivered: None,
            not_transcribed: None,
            warning: None,
            cost: 0.0,
        }
    }

    fn keep_audio(&mut self, audio: &[f32]) {
        let room = MAX_KEPT_SAMPLES.saturating_sub(self.failed_audio.len());
        self.failed_audio.extend_from_slice(&audio[..audio.len().min(room)]);
    }

    fn write(&mut self, segment: &[f32]) {
        if self.cancelled.load(Ordering::SeqCst) {
            return;
        }
        // Once the person is waiting, don't let every remaining piece run into the same
        // timeout one after another.
        if self.failing && self.ended.load(Ordering::SeqCst) {
            return self.keep_audio(segment);
        }
        let transcript = match self.app.transcribe(segment) {
            Ok(transcript) => transcript,
            Err(e) => {
                self.failing = true;
                self.not_transcribed.get_or_insert(e);
                return self.keep_audio(segment);
            }
        };
        self.failing = false;
        self.cost += transcript.cost;
        if self.warning.is_none() {
            // Keep writing; say why once the recording ends.
            self.warning = transcript.warning;
        }
        let text = textproc::process(&transcript.text, &self.settings);
        if text.is_empty() {
            return;
        }
        self.text.push_str(&text);
        self.undelivered.push_str(&text);
        match (self.deliver)(&self.undelivered) {
            Ok(()) => {
                self.undelivered.clear();
                if self.left_behind.is_empty() {
                    self.not_delivered = None;
                }
            }
            Err(e) => {
                self.undelivered.drain(..e.written);
                if e.moved {
                    self.left_behind.push_str(&std::mem::take(&mut self.undelivered));
                }
                self.not_delivered = Some(e.why);
            }
        }
    }

    fn finish(mut self, samples: usize) -> LiveOutcome {
        if self.cancelled.load(Ordering::SeqCst) {
            // Only what did reach the cursor counts.
            self.text.truncate(self.text.len() - self.undelivered.len());
            self.undelivered.clear();
            self.failed_audio.clear();
        }
        self.left_behind.push_str(&self.undelivered);
        LiveOutcome {
            text: self.text,
            samples,
            error: self.not_delivered.or(self.not_transcribed).or(self.warning),
            undelivered: self.left_behind,
            failed_audio: self.failed_audio,
            cost: self.cost,
        }
    }
}

#[cfg(test)]
#[path = "app_tests.rs"]
mod tests;
