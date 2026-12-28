//! Turning an audio file into a transcript, in the background, while dictation goes on.

use std::time::Instant;

use sherpa_onnx::VoiceActivityDetector;

use super::*;
use crate::decode::{self, Piece};
use crate::transcripts::{Line, Summary, Transcript, Who};

/// How often what there is so far is saved, in case the computer is switched off.
const SAVE_EVERY: Duration = Duration::from_secs(10);
const TELL_EVERY: Duration = Duration::from_millis(500);
/// Time for a dictation to get hold of the speech model between two phrases. Without it the
/// next phrase would always be first.
const LET_OTHERS_IN: Duration = Duration::from_millis(20);
/// The longest phrase that is heard in one go.
const LONGEST_PHRASE: f32 = 15.0;

const ONE_AT_A_TIME: &str = "Another transcript is still being made. Wait for it, or stop it first.";

/// The transcript that is being made.
pub(super) struct Making {
    transcript: Transcript,
    cancelled: Arc<AtomicBool>,
    /// For a call: true until it is over.
    listening: Option<Arc<AtomicBool>>,
}

impl Making {
    fn is_listening(&self) -> bool {
        self.listening.as_ref().is_some_and(|l| l.load(Ordering::SeqCst))
    }

    fn summary(&self) -> Summary {
        Summary {
            listening: self.is_listening(),
            ..self.transcript.summary(true)
        }
    }
}

/// Something that was said, and where in the recording.
pub(super) struct Phrase<'a> {
    pub at: f64,
    pub samples: &'a [f32],
    pub who: Option<Who>,
}

#[derive(Serialize, Clone)]
struct Progress<'a> {
    id: u64,
    seconds: f64,
    total: Option<f64>,
    /// A new line, and which one it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    line: Option<&'a Line>,
    #[serde(skip_serializing_if = "Option::is_none")]
    index: Option<usize>,
}

/// Writes down one phrase after another.
pub(super) struct Scribe<'a> {
    app: &'a App,
    id: u64,
    total: Option<f64>,
    settings: Settings,
    cancelled: Arc<AtomicBool>,
    saved: Instant,
    told: Instant,
    error: Option<String>,
    warning: Option<String>,
}

impl Scribe<'_> {
    /// Changes the transcript, if it is still the one being made.
    fn change(&self, change: impl FnOnce(&mut Transcript)) {
        let mut making = self.app.making.lock().unwrap();
        if let Some(making) = making.as_mut().filter(|m| m.transcript.id == self.id) {
            change(&mut making.transcript);
        }
    }

    /// Something worth knowing that does not end the transcript. The first one counts.
    pub fn warn(&mut self, warning: String) {
        self.warning.get_or_insert(warning);
    }

    pub fn save(&mut self) {
        self.saved = Instant::now();
        let transcript = self.app.making.lock().unwrap().as_ref().map(|m| m.transcript.clone());
        if let Some(Err(e)) = transcript.map(|t| self.app.transcripts.save(&t)) {
            eprintln!("{e}");
        }
    }

    /// Notes how far it is. False if nobody wants the rest.
    pub fn heard(&mut self, seconds: f64) -> bool {
        self.change(|t| t.seconds = seconds);
        if self.told.elapsed() >= TELL_EVERY {
            self.told = Instant::now();
            rpc::emit(
                "transcript-progress",
                Progress {
                    id: self.id,
                    seconds,
                    total: self.total,
                    line: None,
                    index: None,
                },
            );
        }
        if self.saved.elapsed() >= SAVE_EVERY {
            self.save();
        }
        !self.cancelled.load(Ordering::SeqCst) && self.error.is_none()
    }

    /// Writes down a phrase. False if there is no point in going on.
    pub fn write(&mut self, phrase: &Phrase) -> bool {
        // Somebody is waiting for a dictation; nobody is waiting for this.
        while self.app.flow.lock().unwrap().is_writing() && !self.cancelled.load(Ordering::SeqCst) {
            std::thread::sleep(LET_OTHERS_IN);
        }
        if self.cancelled.load(Ordering::SeqCst) || self.error.is_some() {
            return false;
        }
        let transcript = match self.app.transcribe(phrase.samples) {
            Ok(transcript) => transcript,
            Err(e) => {
                self.error = Some(e);
                return false;
            }
        };
        if let Some(warning) = transcript.warning {
            self.warn(warning);
        }
        let cost = transcript.cost;
        let text = textproc::process(&transcript.text, &self.settings).trim().to_string();
        let line = Line {
            at: phrase.at,
            until: phrase.at + phrase.samples.len() as f64 / SAMPLE_RATE as f64,
            text,
            who: phrase.who,
        };
        let mut index = None;
        self.change(|t| {
            t.cost += cost;
            let is_echo = line.who == Some(Who::You) && calls::is_echo(&line, &t.lines);
            if !line.text.is_empty() && !is_echo {
                // In a call, the two sides are not always written down in turn.
                let place = t.lines.partition_point(|l| l.at <= line.at);
                index = Some(place);
                t.lines.insert(place, line.clone());
            }
        });
        if index.is_some() {
            rpc::emit(
                "transcript-progress",
                Progress {
                    id: self.id,
                    seconds: line.until,
                    total: self.total,
                    line: Some(&line),
                    index,
                },
            );
        }
        std::thread::sleep(LET_OTHERS_IN);
        true
    }

    fn finish(self, problem: Option<String>) {
        let cancelled = self.cancelled.load(Ordering::SeqCst);
        let Some(mut transcript) = self.app.making.lock().unwrap().as_ref().map(|m| m.transcript.clone()) else {
            return;
        };
        transcript.complete = !cancelled && self.error.is_none() && problem.is_none();
        let nothing = (transcript.complete && transcript.lines.is_empty())
            .then(|| "Nobody seems to speak in this recording.".to_string());
        let stopped = cancelled.then(|| "You stopped this before the end.".to_string());
        transcript.note = stopped.or(self.error).or(problem).or(self.warning).or(nothing);
        if let Err(e) = self.app.transcripts.save(&transcript) {
            emit_status("error", Some(e));
        }
        // Only now, so that at no moment it is neither here nor in its file.
        *self.app.making.lock().unwrap() = None;
        rpc::emit("transcripts-changed", ());
    }
}

impl App {
    /// Starts to write down what is said in an audio or video file, and answers with the number
    /// of the transcript.
    pub fn start_file_transcript(self: &Arc<Self>, path: &str) -> Result<u64, String> {
        self.can_transcribe()?;
        let vad = self.phrase_detector()?;
        let opened = decode::open(path)?;
        let title = std::path::Path::new(path)
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let (total, sound) = (opened.seconds, opened.sound);
        self.make_transcript(title, total, None, move |scribe| {
            let mut pending: Vec<f32> = Vec::new();
            let mut heard = 0usize;
            let mut going = true;
            let mut write = |scribe: &mut Scribe| {
                while let Some(segment) = vad.front() {
                    vad.pop();
                    let at = segment.start() as f64 / SAMPLE_RATE as f64;
                    going = going
                        && scribe.write(&Phrase {
                            at,
                            samples: segment.samples(),
                            who: None,
                        });
                }
                going
            };
            loop {
                match decode::next(&sound) {
                    Piece::Sound(piece) => pending.extend(piece),
                    Piece::End(problem) => {
                        pending.resize(pending.len().next_multiple_of(engine::VAD_WINDOW), 0.0);
                        for window in pending.chunks(engine::VAD_WINDOW) {
                            vad.accept_waveform(window);
                        }
                        vad.flush();
                        write(scribe);
                        scribe.heard((heard + pending.len()) as f64 / SAMPLE_RATE as f64);
                        return problem;
                    }
                }
                let whole = pending.len() - pending.len() % engine::VAD_WINDOW;
                for window in pending[..whole].chunks(engine::VAD_WINDOW) {
                    vad.accept_waveform(window);
                    if !write(scribe) {
                        return None;
                    }
                }
                pending.drain(..whole);
                heard += whole;
                if !scribe.heard(heard as f64 / SAMPLE_RATE as f64) {
                    return None;
                }
            }
        })
    }

    /// Makes a transcript of whatever `listen` hears, on a thread of its own. `listen` answers
    /// with what was wrong with the recording, if anything.
    pub(super) fn make_transcript(
        self: &Arc<Self>,
        title: String,
        total: Option<f64>,
        listening: Option<Arc<AtomicBool>>,
        listen: impl FnOnce(&mut Scribe) -> Option<String> + Send + 'static,
    ) -> Result<u64, String> {
        let mut settings = self.settings.lock().unwrap().clone();
        // "New line" is a command only when somebody dictates.
        settings.voice_commands = false;
        settings.trailing_space = false;
        let cancelled = Arc::<AtomicBool>::default();
        let transcript = Transcript {
            id: self.transcripts.new_id(),
            title,
            model: settings.model_id.clone().unwrap_or_default(),
            ..Transcript::default()
        };
        let id = transcript.id;
        {
            let mut making = self.making.lock().unwrap();
            if making.is_some() {
                return Err(ONE_AT_A_TIME.into());
            }
            self.transcripts.save(&transcript)?;
            *making = Some(Making {
                transcript,
                cancelled: cancelled.clone(),
                listening,
            });
        }
        rpc::emit("transcripts-changed", ());
        let app = self.clone();
        std::thread::spawn(move || {
            let mut scribe = Scribe {
                app: &app,
                id,
                total,
                settings,
                cancelled,
                saved: Instant::now(),
                told: Instant::now(),
                error: None,
                warning: None,
            };
            let problem = listen(&mut scribe);
            scribe.finish(problem);
        });
        Ok(id)
    }

    pub(super) fn can_make_transcript(&self) -> Result<(), String> {
        match *self.making.lock().unwrap() {
            Some(_) => Err(ONE_AT_A_TIME.into()),
            None => Ok(()),
        }
    }

    pub(super) fn phrase_detector(&self) -> Result<VoiceActivityDetector, String> {
        engine::create_vad(&models::vad_path(&self.models_dir()), 0.45, LONGEST_PHRASE)
            .ok_or_else(|| "The voice-activity model is missing. Download any speech model again to fetch it.".into())
    }

    /// Whether the chosen speech model can be used, and if not, what to do about it.
    pub(super) fn can_transcribe(&self) -> Result<(), String> {
        let model_id = self.settings.lock().unwrap().model_id.clone();
        if let Some(model) = model_id.as_deref().and_then(cloud::find) {
            if !self.has_api_key() {
                return Err(format!(
                    "Add your OpenRouter API key under Rewrite to use {}",
                    model.name
                ));
            }
            return Ok(());
        }
        let model = model_id.as_deref().and_then(models::find);
        if !model.is_some_and(|m| m.is_installed(&self.models_dir())) {
            return Err("Download a speech model first".into());
        }
        Ok(())
    }

    /// Stops the transcript that is being made. What there is of it stays. A call is over then,
    /// and what was said until now is still written down, unless this is called once more.
    pub fn stop_transcript(&self) {
        if let Some(making) = self.making.lock().unwrap().as_ref() {
            match &making.listening {
                Some(listening) if listening.swap(false, Ordering::SeqCst) => {}
                _ => making.cancelled.store(true, Ordering::SeqCst),
            }
        }
    }

    pub fn list_transcripts(&self) -> Vec<Summary> {
        let current = self.making.lock().unwrap().as_ref().map(Making::summary);
        let id = current.as_ref().map(|c| c.id);
        let saved = self.transcripts.all();
        let saved = saved.iter().filter(|t| Some(t.id) != id).map(|t| t.summary(false));
        current.into_iter().chain(saved).collect()
    }

    pub fn transcript(&self, id: u64) -> Result<Transcript, String> {
        let making = self.making.lock().unwrap();
        if let Some(making) = making.as_ref().filter(|m| m.transcript.id == id) {
            return Ok(making.transcript.clone());
        }
        drop(making);
        self.transcripts
            .load(id)
            .ok_or_else(|| "That transcript cannot be read.".into())
    }

    pub fn delete_transcript(&self, id: u64) -> Result<(), String> {
        if self
            .making
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|m| m.transcript.id == id)
        {
            return Err("Stop it first.".into());
        }
        self.transcripts.delete(id)?;
        rpc::emit("transcripts-changed", ());
        Ok(())
    }
}
