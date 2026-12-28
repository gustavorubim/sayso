//! Writing down both sides of a call: the microphone is "you", what the computer plays is
//! "others". Each side has a recorder and a voice detector of its own.

use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Instant;

use sherpa_onnx::VoiceActivityDetector;

use super::transcribing::{Phrase, Scribe};
use super::*;
use crate::transcripts::{Line, Who};

const RATE: f64 = SAMPLE_RATE as f64;
const TICK: Duration = Duration::from_millis(50);
/// How soon to try again when a device has gone, for example because headphones were unplugged.
const TRY_AGAIN: Duration = Duration::from_secs(2);
/// A forgotten call must not go on for days. A little less than what a recorder allows.
const LONGEST_CALL: f64 = 4.0 * 3600.0 - 30.0;
/// Your words wait for the others to finish their sentence, but not longer than this.
const LONGEST_WAIT: f64 = 30.0;

/// Finds the speech in a stream of sound.
pub(super) trait Detector: Send {
    /// Takes the next `engine::VAD_WINDOW` samples.
    fn listen(&mut self, sound: &[f32]);
    fn is_speaking(&self) -> bool;
    /// The next finished phrase, and with which sample it began.
    fn phrase(&mut self) -> Option<(usize, Vec<f32>)>;
    /// Nothing more will come: what is being said is finished.
    fn end(&mut self);
}

impl Detector for VoiceActivityDetector {
    fn listen(&mut self, sound: &[f32]) {
        self.accept_waveform(sound);
    }
    fn is_speaking(&self) -> bool {
        self.detected()
    }
    fn phrase(&mut self) -> Option<(usize, Vec<f32>)> {
        let segment = self.front()?;
        let phrase = (segment.start().max(0) as usize, segment.samples().to_vec());
        self.pop();
        Some(phrase)
    }
    fn end(&mut self) {
        self.flush();
    }
}

/// A device that is being recorded. It stops when this is dropped, whatever happens.
pub(super) struct Source {
    pub recorder: Option<Recorder>,
    pub sound: Receiver<Vec<f32>>,
}

impl Drop for Source {
    fn drop(&mut self) {
        if let Some(recorder) = &self.recorder {
            recorder.stop();
        }
    }
}

struct Said {
    at: f64,
    until: f64,
    samples: Vec<f32>,
}

/// One side of the call.
struct Side {
    who: Who,
    detector: Box<dyn Detector>,
    source: Option<Source>,
    /// Sound that does not fill a window yet.
    pending: Vec<f32>,
    /// How many samples the detector has had.
    heard: usize,
    /// Samples that passed without this side being recorded.
    skipped: usize,
    /// When the sentence began that is being said now.
    speaking_since: Option<f64>,
    said: VecDeque<Said>,
    try_again: Instant,
}

impl Side {
    fn new(who: Who, detector: Box<dyn Detector>, source: Source, late: Duration) -> Self {
        Self {
            who,
            detector,
            source: Some(source),
            pending: Vec::new(),
            heard: 0,
            skipped: (late.as_secs_f64() * RATE) as usize,
            speaking_since: None,
            said: VecDeque::new(),
            try_again: Instant::now(),
        }
    }

    fn seconds(&self) -> f64 {
        (self.heard + self.skipped) as f64 / RATE
    }

    fn take(&mut self, sound: &[f32]) {
        self.pending.extend_from_slice(sound);
        let whole = self.pending.len() - self.pending.len() % engine::VAD_WINDOW;
        let windows: Vec<f32> = self.pending.drain(..whole).collect();
        for window in windows.chunks(engine::VAD_WINDOW) {
            self.detector.listen(window);
            self.heard += window.len();
            self.collect();
            self.speaking_since = match self.speaking_since {
                _ if !self.detector.is_speaking() => None,
                // It takes a moment to be sure that somebody speaks.
                None => Some(self.seconds() - 0.5),
                since => since,
            };
        }
    }

    fn collect(&mut self) {
        while let Some((start, samples)) = self.detector.phrase() {
            let at = (start + self.skipped) as f64 / RATE;
            self.said.push_back(Said {
                at,
                until: at + samples.len() as f64 / RATE,
                samples,
            });
        }
    }

    /// What was being said is all there is of it.
    fn end(&mut self) {
        let rest = self.pending.len().next_multiple_of(engine::VAD_WINDOW) - self.pending.len();
        self.take(&vec![0.0; rest]);
        self.detector.end();
        self.collect();
        self.speaking_since = None;
    }

    /// Takes all the sound there is by now. Answers with the reason if the device has gone.
    fn hear(&mut self) -> Option<String> {
        loop {
            match self.source.as_ref()?.sound.try_recv() {
                Ok(sound) => self.take(&sound),
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => {
                    let recorder = self.source.take().and_then(|mut s| s.recorder.take());
                    self.end();
                    self.try_again = Instant::now();
                    let ended = recorder.and_then(|r| match r.finish() {
                        Ok(recording) => recording.ended,
                        Err(e) => Some(e),
                    });
                    return Some(ended.unwrap_or_else(|| "A sound device stopped working.".into()));
                }
            }
        }
    }

    /// The call is over: takes the last sound and lets go of the device.
    fn close(&mut self) {
        let Some(source) = self.source.take() else { return };
        if let Some(recorder) = &source.recorder {
            recorder.stop();
        }
        // A device that hangs must not keep the transcript from being finished.
        let patience = Instant::now() + Duration::from_secs(2);
        let left = || patience.saturating_duration_since(Instant::now());
        while let Ok(sound) = source.sound.recv_timeout(left()) {
            self.take(&sound);
        }
        self.end();
    }

    /// Whether nothing that was said until `until` can still come from this side.
    fn is_past(&self, until: f64) -> bool {
        self.source.is_none()
            || self.seconds() > until + LONGEST_WAIT
            || (self.seconds() >= until && self.speaking_since.is_none_or(|since| since > until))
    }
}

/// The next phrase to write down. The others go first: only then can it be told whether the
/// microphone has heard you, or them through the speakers.
fn next_phrase(you: &mut Side, others: &mut Side) -> Option<(Who, Said)> {
    if let Some(said) = others.said.pop_front() {
        return Some((others.who, said));
    }
    let until = you.said.front()?.until;
    if others.is_past(until) {
        you.said.pop_front().map(|said| (you.who, said))
    } else {
        None
    }
}

fn words(text: &str) -> Vec<String> {
    text.split_whitespace()
        .map(|word| word.chars().filter(|c| c.is_alphanumeric()).collect::<String>())
        .map(|word| word.to_lowercase())
        .filter(|word| !word.is_empty())
        .collect()
}

/// Also "hasten" and "hastened": through the speakers, endings get lost.
fn is_same_word(a: &str, b: &str) -> bool {
    let (short, long) = if a.len() < b.len() { (a, b) } else { (b, a) };
    a == b || (short.chars().count() >= 4 && long.starts_with(short))
}

/// Whether the microphone only heard what came out of the speakers: at the same time, and
/// nearly the same words in the same order.
pub(super) fn is_echo(yours: &Line, lines: &[Line]) -> bool {
    let theirs: Vec<String> = lines
        .iter()
        .filter(|l| l.who == Some(Who::Others) && l.until > yours.at - 1.0 && l.at < yours.until + 1.0)
        .flat_map(|l| words(&l.text))
        .collect();
    let yours = words(&yours.text);
    if yours.is_empty() || theirs.is_empty() {
        return false;
    }
    // The longest common subsequence.
    let mut row = vec![0usize; theirs.len() + 1];
    for word in &yours {
        let mut diagonal = 0;
        for (i, other) in theirs.iter().enumerate() {
            let above = row[i + 1];
            row[i + 1] = if is_same_word(word, other) {
                diagonal + 1
            } else {
                above.max(row[i])
            };
            diagonal = above;
        }
    }
    // Of one or two words, all of them.
    let same = row[theirs.len()];
    same * 10 >= yours.len() * 7
}

/// Listens to both sides until `listening` is switched off, then writes down the rest.
pub(super) fn listen(
    scribe: &mut Scribe,
    [you, others]: [(Box<dyn Detector>, Source, Duration); 2],
    listening: &AtomicBool,
    mut open: impl FnMut(Who) -> Result<Source, String>,
) -> Option<String> {
    let mut you = Side::new(Who::You, you.0, you.1, you.2);
    let mut others = Side::new(Who::Others, others.0, others.1, others.2);
    let mut over = false;
    loop {
        if !over {
            if you.seconds().max(others.seconds()) > LONGEST_CALL {
                scribe.warn("Sayso stopped listening after 4 hours, the longest a call can be.".into());
                listening.store(false, Ordering::SeqCst);
            }
            if !listening.load(Ordering::SeqCst) {
                over = true;
                you.close();
                others.close();
                rpc::emit("transcripts-changed", ());
            }
        }
        for is_you in [true, false] {
            let (side, other) = if is_you {
                (&mut you, &others)
            } else {
                (&mut others, &you)
            };
            if let Some(reason) = side.hear() {
                eprintln!("{:?}: {reason}", side.who);
            }
            if over || side.source.is_some() || side.try_again > Instant::now() {
                continue;
            }
            match open(side.who) {
                Ok(source) => {
                    // Meanwhile, the other side has gone on.
                    let now = other.heard + other.skipped;
                    side.skipped = side.skipped.max(now.saturating_sub(side.heard));
                    side.source = Some(source);
                }
                Err(e) => {
                    side.try_again = Instant::now() + TRY_AGAIN;
                    scribe.warn(match side.who {
                        Who::You => format!("Your microphone could not be heard for a while. {e}"),
                        Who::Others => format!("The others could not be heard for a while. {e}"),
                    });
                }
            }
        }
        match next_phrase(&mut you, &mut others) {
            Some((who, said)) => {
                let phrase = Phrase {
                    at: said.at,
                    samples: &said.samples,
                    who: Some(who),
                };
                if !scribe.write(&phrase) {
                    return None;
                }
            }
            None if over => return None,
            None => std::thread::sleep(TICK),
        }
        if !scribe.heard(you.seconds().max(others.seconds())) {
            return None;
        }
    }
}

impl App {
    fn open_side(&self, who: Who) -> Result<Source, String> {
        let source = match who {
            Who::You => audio::Source::Microphone(self.settings.lock().unwrap().input_device.clone()),
            Who::Others => audio::Source::SystemAudio,
        };
        let (live, sound) = mpsc::channel();
        let listeners = Listeners {
            live: Some(live),
            in_background: true,
            ..Listeners::default()
        };
        Ok(Source {
            recorder: Some(audio::start(source, listeners, || {})?),
            sound,
        })
    }

    /// Starts to write down a call, and answers with the number of the transcript.
    pub fn start_call_transcript(self: &Arc<Self>) -> Result<u64, String> {
        self.can_transcribe()?;
        self.can_make_transcript()?;
        let detector = || self.phrase_detector().map(|d| Box::new(d) as Box<dyn Detector>);
        let (your_detector, their_detector) = (detector()?, detector()?);
        let mut you = self.open_side(Who::You)?;
        let opened = Instant::now();
        let others = self.open_side(Who::Others)?;
        let late = opened.elapsed();
        let missing = you.recorder.as_mut().and_then(|r| r.missing.take());
        let sides = [(your_detector, you, Duration::ZERO), (their_detector, others, late)];
        let app = self.clone();
        self.make_call_transcript(sides, missing, move |who| app.open_side(who))
    }

    pub(super) fn make_call_transcript(
        self: &Arc<Self>,
        sides: [(Box<dyn Detector>, Source, Duration); 2],
        missing: Option<String>,
        open: impl FnMut(Who) -> Result<Source, String> + Send + 'static,
    ) -> Result<u64, String> {
        let listening = Arc::new(AtomicBool::new(true));
        self.make_transcript("Call".into(), None, Some(listening.clone()), move |scribe| {
            if let Some(name) = missing {
                scribe.warn(format!("{name} is not connected, so the default microphone was used."));
            }
            listen(scribe, sides, &listening, open)
        })
    }

    /// A call whose sound comes from a test, through the real voice detector.
    #[cfg(test)]
    pub fn call_from_test(self: &Arc<Self>, you: Receiver<Vec<f32>>, others: Receiver<Vec<f32>>) -> u64 {
        let side = |sound| {
            let detector: Box<dyn Detector> = Box::new(self.phrase_detector().unwrap());
            let recorder = None;
            (detector, Source { recorder, sound }, Duration::ZERO)
        };
        self.make_call_transcript([side(you), side(others)], None, |_| Err("Nothing to open.".into()))
            .unwrap()
    }
}
