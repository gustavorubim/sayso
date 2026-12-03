//! Application state and the dictation state machine:
//! idle → recording → transcribing → idle.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use serde::Serialize;

use crate::audio::{self, Recorder, Source, SAMPLE_RATE};
use crate::engine::{self, Engine};
use crate::history::{self, HistoryItem};
use crate::hotkey::{self, HotkeyCmd};
use crate::settings::Settings;
use crate::{models, paste, rewrite, rpc, textproc};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Phase {
    Idle,
    Recording,
    Transcribing,
}

#[derive(Serialize, Clone)]
pub struct Status {
    /// `idle`, `recording`, `transcribing`, `rewriting`, `done` or `error`.
    pub phase: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// One recording, from shortcut press to delivered text.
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
            1 => Kind::Rewrite,
            2 => Kind::Capture,
            _ => Kind::Dictate,
        }
    }
}

struct Session {
    recorder: Recorder,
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
}

pub struct App {
    pub data_dir: PathBuf,
    pub settings: Mutex<Settings>,
    pub history: Mutex<Vec<HistoryItem>>,
    phase: Mutex<Phase>,
    session: Mutex<Option<Session>>,
    engine: Mutex<Option<Engine>>,
    /// One flag per shortcut slot, and one for the mouse button.
    key_down: [AtomicBool; hotkey::SLOTS + 1],
    /// OpenRouter key. Held in memory only; the shell stores it encrypted and passes it in.
    api_key: Mutex<Option<String>>,
    downloads: Mutex<HashMap<String, Arc<AtomicBool>>>,
    hotkey_tx: Mutex<Sender<HotkeyCmd>>,
}

fn emit_status(phase: &'static str, message: Option<String>) {
    rpc::emit("status", Status { phase, message });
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
        let settings = Settings::load(&data_dir.join("settings.json"));
        let history = history::load(&data_dir.join("history.json"));
        Self {
            data_dir,
            settings: Mutex::new(settings),
            history: Mutex::new(history),
            phase: Mutex::new(Phase::Idle),
            session: Mutex::new(None),
            engine: Mutex::new(None),
            key_down: std::array::from_fn(|_| AtomicBool::new(false)),
            api_key: Mutex::new(None),
            downloads: Mutex::new(HashMap::new()),
            hotkey_tx: Mutex::new(hotkey_tx),
        }
    }

    pub fn models_dir(&self) -> PathBuf {
        self.data_dir.join("models")
    }

    pub fn status(&self) -> Status {
        let phase = match *self.phase.lock().unwrap() {
            Phase::Idle => "idle",
            Phase::Recording => "recording",
            Phase::Transcribing => "transcribing",
        };
        Status { phase, message: None }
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

    pub fn set_api_key(&self, key: Option<String>) {
        *self.api_key.lock().unwrap() = key;
    }

    // ---- settings -------------------------------------------------------

    pub fn save_settings(self: &Arc<Self>, mut new: Settings) -> Result<(), String> {
        let old = self.settings.lock().unwrap().clone();
        if !matches!(new.mode.as_str(), "hold" | "toggle") {
            new.mode = "hold".into();
        }
        if !matches!(new.mouse_mode.as_str(), "hold" | "toggle") {
            new.mouse_mode = "hold".into();
        }
        if crate::mouse::parse(&new.mouse_button).is_none() {
            new.mouse_button = "none".into();
        }
        if !matches!(new.output.as_str(), "paste" | "type" | "copy") {
            new.output = "paste".into();
        }

        if !matches!(new.timing.as_str(), "after" | "live") {
            new.timing = "after".into();
        }
        if new.rewrite_model.trim().is_empty() {
            new.rewrite_model = Settings::default().rewrite_model;
        }
        if new.rewrite_prompt.trim().is_empty() {
            new.rewrite_prompt = Settings::default().rewrite_prompt;
        }

        let (want, have) = (new.shortcuts(), old.shortcuts());
        let mut ids = Vec::new();
        for shortcut in want.iter().flatten() {
            let id = hotkey::parse(shortcut)?.id();
            if ids.contains(&id) {
                return Err("Each shortcut must be different from the others.".into());
            }
            ids.push(id);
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
        let model = models::find(&model_id).ok_or("The selected model no longer exists. Choose another one.")?;
        let language = model.resolve_language(&language);
        if let Some(engine) = slot.as_ref() {
            if engine.model_id == model_id && engine.language == language {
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
        let raw = {
            let mut engine = self.engine.lock().unwrap();
            self.ensure_engine(&mut engine)?;
            engine.as_ref().expect("engine loaded").transcribe(&samples)
        };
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
        let outcome = self.live_worker(rx, &mut |text| {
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
        let (model, prompt) = {
            let s = self.settings.lock().unwrap();
            (s.rewrite_model.clone(), s.rewrite_prompt.clone())
        };
        rewrite::rewrite(&key, &model, &prompt, text)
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
    }

    // ---- dictation ------------------------------------------------------

    /// Called on the hotkey thread for every press and release.
    pub fn on_hotkey(self: &Arc<Self>, slot: usize, pressed: bool) {
        let kind = Kind::from_slot(slot);
        let hold = {
            let s = self.settings.lock().unwrap();
            // Anything that writes while sound is still coming in is press-to-toggle: held
            // modifier keys would turn the paste into a different shortcut.
            match kind {
                // A mouse button is not a modifier key, so it can be held either way.
                _ if slot == hotkey::MOUSE => s.mouse_mode == "hold",
                Kind::Dictate => s.mode == "hold" && s.timing != "live",
                Kind::Rewrite => s.mode == "hold",
                Kind::Capture => false,
            }
        };
        if pressed {
            // Ignore keyboard auto-repeat.
            if self.key_down[slot].swap(true, Ordering::SeqCst) {
                return;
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
        let phase = *self.phase.lock().unwrap();
        match phase {
            Phase::Idle => self.start_recording(kind, slot),
            Phase::Recording => self.stop_recording(None),
            Phase::Transcribing => {}
        }
    }

    fn start_recording(self: &Arc<Self>, kind: Kind, slot: Option<usize>) {
        let mut phase = self.phase.lock().unwrap();
        if *phase != Phase::Idle {
            return;
        }
        let (model_id, device, timing) = {
            let s = self.settings.lock().unwrap();
            (s.model_id.clone(), s.input_device.clone(), s.timing.clone())
        };
        let installed = model_id
            .as_deref()
            .and_then(models::find)
            .map(|m| m.is_installed(&self.models_dir()))
            .unwrap_or(false);
        if !installed {
            emit_status("error", Some("Download a speech model first".into()));
            return;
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
        let source = match kind {
            Kind::Capture => Source::SystemAudio,
            _ => Source::Microphone(device),
        };

        match audio::start(source, live_tx) {
            Ok(recorder) => {
                let worker = live_rx.map(|rx| {
                    let app = self.clone();
                    std::thread::spawn(move || {
                        let (output, restore) = {
                            let s = app.settings.lock().unwrap();
                            (s.output_for(slot).to_string(), s.restore_clipboard)
                        };
                        app.live_worker(rx, &mut |text| paste::deliver(text, &output, restore))
                    })
                });
                *self.session.lock().unwrap() = Some(Session {
                    recorder,
                    kind,
                    slot,
                    live: worker,
                });
                *phase = Phase::Recording;
                emit_status(
                    "recording",
                    (kind == Kind::Capture).then(|| "computer audio".to_string()),
                );
            }
            Err(e) => emit_status("error", Some(e)),
        }
    }

    /// Pretends that a shortcut slot has started a recording, without opening a microphone.
    #[cfg(test)]
    pub fn fake_recording(&self, slot: usize) {
        *self.session.lock().unwrap() = Some(Session {
            recorder: Recorder::silent(),
            kind: Kind::from_slot(slot),
            slot: Some(slot),
            live: None,
        });
        *self.phase.lock().unwrap() = Phase::Recording;
    }

    /// Stops the recording. With `only`, does nothing unless that shortcut slot started it.
    fn stop_recording(self: &Arc<Self>, only: Option<usize>) {
        let session = {
            let mut phase = self.phase.lock().unwrap();
            if *phase != Phase::Recording {
                return;
            }
            let mut session = self.session.lock().unwrap();
            if let (Some(_), Some(current)) = (only, session.as_ref()) {
                if current.slot != only {
                    return;
                }
            }
            *phase = Phase::Transcribing;
            session.take()
        };
        emit_status("transcribing", None);

        let app = self.clone();
        std::thread::spawn(move || {
            let outcome = match session {
                Some(s) => app.finish_session(s),
                None => Ok(false),
            };
            *app.phase.lock().unwrap() = Phase::Idle;
            match outcome {
                Ok(true) => emit_status("done", None),
                Ok(false) => emit_status("idle", None),
                Err(e) => emit_status("error", Some(e)),
            }
        });
    }

    pub(crate) fn transcribe_samples(&self, samples: &[f32]) -> Result<String, String> {
        let mut engine = self.engine.lock().unwrap();
        self.ensure_engine(&mut engine)?;
        Ok(engine.as_ref().expect("engine loaded").transcribe(samples))
    }

    pub(crate) fn remember(&self, text: &str, duration_ms: u64, rewritten: bool) {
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
            },
        );
        items.truncate(history::MAX_ITEMS);
        self.save_history(&items);
    }

    /// Returns `Ok(true)` if text was delivered, `Ok(false)` if there was nothing to say.
    fn finish_session(&self, session: Session) -> Result<bool, String> {
        let Session {
            recorder,
            kind,
            slot,
            live,
        } = session;

        if let Some(worker) = live {
            // Ending the recording closes the audio channel, which lets the worker finish.
            let _ = recorder.finish();
            let outcome = worker
                .join()
                .map_err(|_| "Live writing stopped unexpectedly.".to_string())?;
            let duration_ms = outcome.samples as u64 * 1000 / SAMPLE_RATE as u64;
            self.remember(&outcome.text, duration_ms, false);
            return match outcome.error {
                Some(e) => Err(e),
                None => Ok(!outcome.text.is_empty()),
            };
        }

        let samples = recorder.finish()?;
        let duration_ms = samples.len() as u64 * 1000 / SAMPLE_RATE as u64;
        if duration_ms < 300 {
            return Ok(false); // an accidental tap
        }
        if audio::peak(&samples) < 0.004 {
            return Err("Heard only silence. Check the microphone in Settings.".into());
        }

        let raw = self.transcribe_samples(&samples)?;
        let settings = self.settings.lock().unwrap().clone();
        let text = textproc::process(&raw, &settings);
        if text.is_empty() {
            return Ok(false);
        }

        if kind != Kind::Rewrite {
            paste::deliver(&text, settings.output_for(slot), settings.restore_clipboard)?;
            self.remember(&text, duration_ms, false);
            return Ok(true);
        }

        emit_status("rewriting", None);
        let key = self.api_key.lock().unwrap().clone();
        let rewritten = match key {
            Some(key) => rewrite::rewrite(&key, &settings.rewrite_model, &settings.rewrite_prompt, &text),
            None => Err("Add your OpenRouter API key under Rewrite first.".to_string()),
        };
        match rewritten {
            Ok(mut better) => {
                if settings.trailing_space && !better.ends_with('\n') {
                    better.push(' ');
                }
                paste::deliver(&better, &settings.output, settings.restore_clipboard)?;
                self.remember(&better, duration_ms, true);
                Ok(true)
            }
            Err(e) => {
                // Don't lose what was said: deliver the plain transcript and say why.
                paste::deliver(&text, &settings.output, settings.restore_clipboard)?;
                self.remember(&text, duration_ms, false);
                Err(format!("{e} Your words were written without the rewrite."))
            }
        }
    }

    /// Live mode: receives 16 kHz audio while recording and writes each utterance as soon as
    /// the speaker pauses.
    fn live_worker(
        &self,
        audio: Receiver<Vec<f32>>,
        deliver: &mut dyn FnMut(&str) -> Result<(), String>,
    ) -> LiveOutcome {
        let mut settings = self.settings.lock().unwrap().clone();
        // Pieces are written one after another, so each needs a separator.
        settings.trailing_space = true;

        let Some(vad) = engine::create_vad(&models::vad_path(&self.models_dir()), 0.45, 15.0) else {
            let samples = audio.iter().map(|chunk| chunk.len()).sum();
            return LiveOutcome {
                text: String::new(),
                samples,
                error: Some("Live writing could not start: the voice-activity model did not load.".into()),
            };
        };

        let mut written = String::new();
        let mut error: Option<String> = None;
        let mut write = |segment: &[f32]| {
            if error.is_some() {
                return;
            }
            let result = self.transcribe_samples(segment).and_then(|raw| {
                let text = textproc::process(&raw, &settings);
                if text.is_empty() {
                    return Ok(());
                }
                deliver(&text)?;
                written.push_str(&text);
                Ok(())
            });
            if let Err(e) = result {
                error = Some(e);
            }
        };

        let mut samples = 0usize;
        let mut pending: Vec<f32> = Vec::new();
        for chunk in audio {
            samples += chunk.len();
            pending.extend_from_slice(&chunk);
            let mut used = 0;
            while pending.len() - used >= engine::VAD_WINDOW {
                vad.accept_waveform(&pending[used..used + engine::VAD_WINDOW]);
                used += engine::VAD_WINDOW;
                engine::drain_vad(&vad, &mut write);
            }
            pending.drain(..used);
        }
        if !pending.is_empty() {
            pending.resize(engine::VAD_WINDOW, 0.0);
            vad.accept_waveform(&pending);
        }
        vad.flush();
        engine::drain_vad(&vad, &mut write);

        LiveOutcome {
            text: written,
            samples,
            error,
        }
    }
}
