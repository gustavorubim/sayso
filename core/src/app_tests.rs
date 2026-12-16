//! What happens to somebody's words after they stop speaking: above all, that none get lost
//! when writing or transcribing fails. The microphone, the speech models and the program being
//! written into are stand-ins, so these run everywhere.

use std::collections::VecDeque;

use super::*;
use crate::test_support::{hotkeys, temp_dir};

/// What the program in front received, and what writing to it answers (`Ok` once empty).
#[derive(Default)]
struct Target {
    received: Vec<String>,
    answers: VecDeque<Result<(), String>>,
}

type Shared = Arc<Mutex<Target>>;

fn app_writing_to(answers: &[Result<(), &str>]) -> (Arc<App>, Shared) {
    let target: Shared = Arc::default();
    target.lock().unwrap().answers = answers.iter().map(|a| a.map_err(str::to_string)).collect();
    let deliver = {
        let target = target.clone();
        move |text: &str, _: &str, _: bool| {
            let mut target = target.lock().unwrap();
            let answer = target.answers.pop_front().unwrap_or(Ok(()));
            if answer.is_ok() {
                target.received.push(text.to_string());
            }
            answer
        }
    };
    let app = App::with_delivery(temp_dir("app"), hotkeys(|_, _| Ok(())), Box::new(deliver));
    (Arc::new(app), target)
}

/// Makes the speech model answer these, one for each piece of audio.
fn hears(app: &App, answers: &[Result<&str, &str>]) {
    let mut answers: VecDeque<Result<String, String>> = answers
        .iter()
        .map(|a| a.map(str::to_string).map_err(str::to_string))
        .collect();
    *app.fake_speech.lock().unwrap() = Some(Box::new(move |_| {
        answers.pop_front().expect("more audio than the test expected")
    }));
}

fn second_of_sound() -> Vec<f32> {
    vec![0.1; SAMPLE_RATE as usize]
}

/// A dictation from press to release, and how it ended.
fn dictate(app: &Arc<App>, recorder: Recorder) -> Result<bool, String> {
    app.fake_recorder(hotkey::PASTE, recorder);
    let session = app.session.lock().unwrap().take().unwrap();
    *app.phase.lock().unwrap() = Phase::Idle;
    app.finish_session(session)
}

fn speak(app: &Arc<App>) -> Result<bool, String> {
    dictate(app, Recorder::fake(second_of_sound(), None))
}

fn history(app: &App) -> Vec<String> {
    app.history.lock().unwrap().iter().map(|h| h.text.clone()).collect()
}

#[test]
fn an_ordinary_dictation_leaves_nothing_behind() {
    let (app, target) = app_writing_to(&[]);
    hears(&app, &[Ok("Hello.")]);
    assert_eq!(speak(&app), Ok(true));
    assert_eq!(target.lock().unwrap().received, ["Hello. "]);
    assert_eq!(history(&app), ["Hello."]);
    assert_eq!(app.unwritten(), None);
}

#[test]
fn words_that_cannot_be_written_are_kept() {
    let (app, target) = app_writing_to(&[Err("Could not paste.")]);
    hears(&app, &[Ok("Do not lose me.")]);
    let error = speak(&app).unwrap_err();
    assert!(error.contains("Could not paste.") && error.contains(KEPT), "{error}");
    assert!(target.lock().unwrap().received.is_empty());
    assert_eq!(history(&app), ["Do not lose me."]);
    let kept = app.unwritten().unwrap();
    assert_eq!((kept.text.as_str(), kept.seconds), ("Do not lose me.", 0.0));
    app.discard_unwritten();
    assert_eq!(app.unwritten(), None);
}

#[test]
fn words_are_kept_in_memory_when_the_history_is_off() {
    let (app, _) = app_writing_to(&[Err("Could not paste.")]);
    app.settings.lock().unwrap().save_history = false;
    hears(&app, &[Ok("Do not lose me.")]);
    speak(&app).unwrap_err();
    assert!(history(&app).is_empty());
    assert_eq!(app.unwritten().unwrap().text, "Do not lose me.");
}

#[test]
fn a_recording_that_cannot_be_transcribed_can_be_tried_again() {
    let (app, _) = app_writing_to(&[]);
    hears(&app, &[Err("No connection."), Err("Still none."), Ok("Here I am.")]);
    let error = speak(&app).unwrap_err();
    assert!(error.contains("No connection.") && error.contains(KEPT), "{error}");
    assert_eq!(app.unwritten().unwrap().seconds, 1.0);

    assert_eq!(app.retry_unwritten(), Err("Still none.".into()));
    assert_eq!(app.unwritten().unwrap().seconds, 1.0, "a failed retry keeps the audio");

    app.retry_unwritten().unwrap();
    let kept = app.unwritten().unwrap();
    assert_eq!((kept.text.as_str(), kept.seconds), ("Here I am.", 0.0));
    assert_eq!(history(&app), ["Here I am."]);
    app.retry_unwritten().unwrap(); // nothing left to try: the stand-in would panic
}

#[test]
fn several_failures_in_a_row_are_all_kept_within_a_limit() {
    let (app, _) = app_writing_to(&[]);
    hears(&app, &[Err("No connection."), Err("No connection.")]);
    speak(&app).unwrap_err();
    speak(&app).unwrap_err();
    assert_eq!(app.unwritten().unwrap().seconds, 2.5, "both, with a pause between them");
    app.keep_unwritten("", &vec![0.1; MAX_KEPT_SAMPLES]);
    assert_eq!(app.unwritten().unwrap().seconds, 900.0);
}

#[test]
fn writing_as_you_speak_goes_on_after_a_failure() {
    let (app, target) = app_writing_to(&[]);
    hears(&app, &[Ok("One."), Ok("Two."), Err("No connection."), Ok("Four.")]);
    let mut answers = VecDeque::from([Ok(()), Err("Clipboard busy.".to_string())]);
    let mut deliver = |text: &str| {
        answers.pop_front().unwrap_or(Ok(()))?;
        (app.deliver)(text, "paste", true)
    };
    let ended = AtomicBool::new(false);
    let mut writer = LiveWriter::new(&app, &ended, &mut deliver);
    for _ in 0..4 {
        writer.write(&second_of_sound());
    }
    let outcome = writer.finish(0);
    // "Two." could not be written at first and went out together with the next piece.
    assert_eq!(target.lock().unwrap().received, ["One. ", "Two. Four. "]);
    assert_eq!(outcome.text, "One. Two. Four. ");
    assert_eq!(outcome.undelivered, "");
    assert_eq!(outcome.failed_audio.len(), SAMPLE_RATE as usize);
    assert_eq!(outcome.error.as_deref(), Some("No connection."));
}

#[test]
fn once_speaking_is_over_one_failure_is_enough() {
    let (app, _) = app_writing_to(&[]);
    hears(&app, &[Err("No connection.")]); // a second attempt would panic
    let ended = AtomicBool::new(true);
    let mut deliver = |_: &str| Ok(());
    let mut writer = LiveWriter::new(&app, &ended, &mut deliver);
    for _ in 0..3 {
        writer.write(&second_of_sound());
    }
    assert_eq!(writer.finish(0).failed_audio.len(), 3 * SAMPLE_RATE as usize);
}

#[test]
fn without_the_voice_activity_model_the_audio_is_kept() {
    let (app, _) = app_writing_to(&[]);
    let (tx, rx) = mpsc::channel();
    tx.send(second_of_sound()).unwrap();
    drop(tx);
    let outcome = app.live_worker(rx, &AtomicBool::new(true), &mut |_| Ok(()));
    assert!(outcome.error.unwrap().contains("voice-activity"));
    assert_eq!(outcome.failed_audio.len(), SAMPLE_RATE as usize);
}

#[test]
fn a_recording_that_ended_by_itself_is_written_and_says_why() {
    let (app, target) = app_writing_to(&[]);
    hears(&app, &[Ok("Until here.")]);
    let why = "The microphone was disconnected, so the recording stopped.";
    let result = dictate(&app, Recorder::fake(second_of_sound(), Some(why.into())));
    assert_eq!(result, Err(why.into()));
    assert_eq!(target.lock().unwrap().received, ["Until here. "]);
    assert_eq!(app.unwritten(), None);
}

#[test]
fn only_the_recording_that_ended_is_stopped() {
    let (app, _) = app_writing_to(&[]);
    app.fake_recording(hotkey::PASTE);
    let id = app.session.lock().unwrap().as_ref().unwrap().id;
    app.recording_ended(id + 1);
    assert_eq!(app.status().phase, "recording", "another recording goes on");
    app.recording_ended(id);
    assert_ne!(app.status().phase, "recording");
}

#[test]
fn a_missing_microphone_is_mentioned_once() {
    let (app, _) = app_writing_to(&[]);
    hears(&app, &[Ok("One."), Ok("Two."), Ok("Three."), Ok("Four.")]);
    let without = |name: Option<&str>| {
        let mut recorder = Recorder::fake(second_of_sound(), None);
        recorder.missing = name.map(str::to_string);
        recorder
    };
    let told = dictate(&app, without(Some("USB Microphone"))).unwrap_err();
    assert!(told.contains("USB Microphone is not connected"), "{told}");
    assert_eq!(dictate(&app, without(Some("USB Microphone"))), Ok(true));
    // Back, and gone again.
    assert_eq!(dictate(&app, without(None)), Ok(true));
    assert!(dictate(&app, without(Some("USB Microphone"))).is_err());
}

#[test]
fn problems_stay_until_they_are_solved() {
    let dir = temp_dir("app");
    std::fs::write(dir.join("settings.json"), "not json").unwrap();
    let app = App::new(dir, hotkeys(|_, _| Ok(())));
    assert!(app.problems()["settings"].contains("damaged"));
    app.set_problem("shortcut-0", Some("Another app may be using it.".into()));
    assert_eq!(app.problems().len(), 2);
    app.set_problem("shortcut-0", None);
    assert_eq!(app.problems().len(), 1);
}
