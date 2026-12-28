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
    /// How each of them was to be written.
    outputs: Vec<String>,
    answers: VecDeque<Result<(), NotWritten>>,
}

type Shared = Arc<Mutex<Target>>;

static NEVER: AtomicBool = AtomicBool::new(false);

fn app_writing_to(answers: &[Result<(), &str>]) -> (Arc<App>, Shared) {
    let target: Shared = Arc::default();
    target.lock().unwrap().answers = answers
        .iter()
        .map(|a| a.map_err(|why| why.to_string().into()))
        .collect();
    let deliver = {
        let target = target.clone();
        move |text: &str, output: &str, _: bool, go_on: &dyn Fn() -> bool| {
            if !go_on() {
                return Err(NotWritten::default());
            }
            let mut target = target.lock().unwrap();
            let answer = target.answers.pop_front().unwrap_or(Ok(()));
            if answer.is_ok() {
                target.received.push(text.to_string());
                target.outputs.push(output.to_string());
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
    let session = app.flow.lock().unwrap().recording.take().unwrap();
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
    let mut answers = VecDeque::from([Ok(()), Err(NotWritten::from("Clipboard busy.".to_string()))]);
    let mut deliver = |text: &str| {
        answers.pop_front().unwrap_or(Ok(()))?;
        (app.deliver)(text, "paste", true, &|| true)
    };
    let ended = AtomicBool::new(false);
    let mut writer = LiveWriter::new(&app, &ended, &NEVER, &mut deliver);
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
    let mut writer = LiveWriter::new(&app, &ended, &NEVER, &mut deliver);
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
    let outcome = app.live_worker(rx, &AtomicBool::new(true), &NEVER, &mut |_| Ok(()));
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
    let id = app.flow.lock().unwrap().recording.as_ref().unwrap().id;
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

// ---- several dictations at once -------------------------------------------------------------

/// Makes the speech model wait for a word on this channel before each answer, and answer with it.
fn hears_when_told(app: &App) -> mpsc::Sender<&'static str> {
    let (tx, rx) = mpsc::channel();
    *app.fake_speech.lock().unwrap() = Some(Box::new(move |_| {
        rx.recv().map(str::to_string).map_err(|e| e.to_string())
    }));
    tx
}

/// Waits for what another thread is about to do.
#[track_caller]
fn eventually(what: &str, happened: impl Fn() -> bool) {
    for _ in 0..1000 {
        if happened() {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("did not happen: {what}");
}

/// Waits until the speech model has begun to think.
#[track_caller]
fn model_is_busy(app: &App) {
    eventually("the model is asked", || app.fake_speech.try_lock().is_err());
}

/// Gives something that should not happen the time to happen.
fn a_moment() {
    std::thread::sleep(Duration::from_millis(60));
}

fn record(app: &App) {
    app.fake_recorder(hotkey::PASTE, Recorder::fake(second_of_sound(), None));
}

fn say(app: &Arc<App>) {
    record(app);
    app.stop_recording(None);
}

fn stands(app: &App) -> (&'static str, usize) {
    let status = app.status();
    (status.phase, status.waiting)
}

/// An app whose dictation shortcut needs no Ctrl or Shift, so text can go out while it is held.
fn app_with_a_plain_key() -> (Arc<App>, Shared) {
    let (app, target) = app_writing_to(&[]);
    app.settings.lock().unwrap().shortcut = "F13".into();
    (app, target)
}

#[test]
fn you_can_speak_again_while_the_last_one_is_written() {
    let (app, target) = app_with_a_plain_key();
    let speech = hears_when_told(&app);
    say(&app);
    assert_eq!(stands(&app), ("transcribing", 1));
    record(&app);
    assert_eq!(stands(&app), ("recording", 1));
    app.stop_recording(None);
    say(&app);
    assert_eq!(stands(&app), ("transcribing", 3));
    for word in ["One.", "Two.", "Three."] {
        speech.send(word).unwrap();
    }
    eventually("all are written", || stands(&app) == ("idle", 0));
    assert_eq!(target.lock().unwrap().received, ["One. ", "Two. ", "Three. "]);
    assert_eq!(history(&app), ["Three.", "Two.", "One."]);
}

#[test]
fn text_goes_out_while_you_speak_but_not_while_ctrl_is_held() {
    // Held keys would turn the text into other shortcuts.
    for (shortcut, mode, at_once) in [
        ("F13", "hold", true),
        ("Ctrl+Shift+Space", "toggle", true),
        ("Ctrl+Shift+Space", "hold", false),
    ] {
        let (app, target) = app_writing_to(&[]);
        {
            let mut settings = app.settings.lock().unwrap();
            settings.shortcut = shortcut.into();
            settings.mode = mode.into();
        }
        let speech = hears_when_told(&app);
        say(&app);
        record(&app);
        speech.send("One.").unwrap();
        let written = || target.lock().unwrap().received == ["One. "];
        if at_once {
            eventually("written while speaking", written);
        } else {
            a_moment();
            assert!(!written(), "{shortcut} is still held");
        }
        assert_eq!(app.status().phase, "recording");
        app.cancel();
        eventually("written in the end", written);
    }
}

#[test]
fn how_it_went_is_told_once_nobody_speaks() {
    let (app, _) = app_with_a_plain_key();
    let mut flow = Flow::default();
    assert_eq!(flow.news().phase, "idle");
    flow.wrote = true;
    record(&app);
    flow.recording = app.flow.lock().unwrap().recording.take();
    assert_eq!(flow.news().phase, "recording");
    flow.recording = None;
    assert_eq!(flow.news().phase, "done");
    assert_eq!(flow.news().phase, "idle", "only once");
    flow.wrote = true;
    flow.notes = vec!["Could not paste.".into()];
    let news = flow.news();
    assert_eq!(
        (news.phase, news.message.as_deref()),
        ("error", Some("Could not paste."))
    );
    assert_eq!(flow.news().phase, "idle", "only once");
}

#[test]
fn a_failure_does_not_stop_the_ones_behind_it() {
    let (app, target) = app_with_a_plain_key();
    hears(&app, &[Err("No connection."), Ok("Two.")]);
    say(&app);
    say(&app);
    eventually("both are done", || stands(&app) == ("idle", 0));
    assert_eq!(target.lock().unwrap().received, ["Two. "]);
    assert_eq!(app.unwritten().unwrap().seconds, 1.0);
}

#[test]
fn only_so_many_can_wait() {
    let (app, target) = app_with_a_plain_key();
    let speech = hears_when_told(&app);
    while !app.flow.lock().unwrap().is_full() {
        say(&app);
    }
    let waiting = app.status().waiting;
    assert!((2..20).contains(&waiting));
    app.again();
    app.toggle(Kind::Dictate, None);
    assert_eq!(stands(&app), ("transcribing", waiting), "neither got in");
    for _ in 0..waiting {
        speech.send("Word.").unwrap();
    }
    eventually("all are written", || stands(&app) == ("idle", 0));
    assert_eq!(target.lock().unwrap().received.len(), waiting);
}

#[test]
fn writing_as_you_speak_waits_for_what_was_said_before() {
    let (app, _) = app_with_a_plain_key();
    let speech = hears_when_told(&app);
    say(&app);
    record(&app);
    let id = app.flow.lock().unwrap().recording.as_ref().unwrap().id;
    let turn = {
        let app = app.clone();
        std::thread::spawn(move || app.wait_for_turn(id, &NEVER))
    };
    a_moment();
    assert!(!turn.is_finished(), "the first one is not written yet");
    speech.send("One.").unwrap();
    assert!(turn.join().unwrap());
    // Its own turn has also come once it is finished and next in line.
    app.stop_recording(None);
    assert!(app.wait_for_turn(id, &NEVER));
    assert!(!app.wait_for_turn(id, &AtomicBool::new(true)), "cancelled");
    speech.send("Two.").unwrap();
    eventually("done", || stands(&app) == ("idle", 0));
}

// ---- cancelling -----------------------------------------------------------------------------

#[test]
fn cancelling_drops_what_is_being_recorded_and_nothing_else() {
    let (app, target) = app_with_a_plain_key();
    let speech = hears_when_told(&app);
    say(&app);
    record(&app);
    app.on_hotkey(hotkey::CANCEL, true);
    app.on_hotkey(hotkey::CANCEL, false);
    assert_eq!(stands(&app), ("transcribing", 1), "the first one goes on");
    speech.send("One.").unwrap();
    eventually("the first is written", || stands(&app) == ("idle", 0));
    assert_eq!(target.lock().unwrap().received, ["One. "]);
    assert_eq!(history(&app), ["One."]);
}

#[test]
fn cancelling_does_not_wait_for_a_slow_answer() {
    let (app, target) = app_with_a_plain_key();
    let speech = hears_when_told(&app);
    say(&app);
    say(&app);
    model_is_busy(&app);
    app.cancel();
    assert_eq!(stands(&app), ("idle", 0));
    say(&app);
    // The answer to the first question arrives after all, and must not end up at the cursor.
    speech.send("Too late.").unwrap();
    speech.send("Hello.").unwrap();
    eventually("the new one is written", || stands(&app) == ("idle", 0));
    a_moment();
    assert_eq!(target.lock().unwrap().received, ["Hello. "]);
    assert_eq!(history(&app), ["Hello."]);
    assert_eq!(app.unwritten(), None);
}

#[test]
fn a_cancelled_failure_is_not_kept_either() {
    let (app, _) = app_with_a_plain_key();
    let speech = hears_when_told(&app);
    say(&app);
    model_is_busy(&app);
    app.cancel();
    drop(speech); // the model fails
    a_moment();
    assert_eq!(app.unwritten(), None);
    assert!(app.flow.lock().unwrap().notes.is_empty());
}

#[test]
fn cancelling_with_nothing_to_cancel_does_nothing() {
    let (app, target) = app_with_a_plain_key();
    app.cancel();
    hears(&app, &[Ok("Hello.")]);
    say(&app);
    eventually("written", || stands(&app) == ("idle", 0));
    app.cancel();
    assert_eq!(target.lock().unwrap().received, ["Hello. "]);
}

#[test]
fn cancelling_while_writing_as_you_speak_keeps_only_what_is_written() {
    let (app, target) = app_writing_to(&[]);
    hears(&app, &[Ok("One."), Ok("Two.")]); // a third would panic
    let (ended, cancelled) = (AtomicBool::new(false), AtomicBool::new(false));
    let mut deliver = |text: &str| {
        if text.starts_with("Two") {
            cancelled.store(true, Ordering::SeqCst); // half-way
        }
        app.write_out(text, "paste", &cancelled)
    };
    let mut writer = LiveWriter::new(&app, &ended, &cancelled, &mut deliver);
    for _ in 0..3 {
        writer.write(&second_of_sound());
    }
    let outcome = writer.finish(0);
    assert_eq!(target.lock().unwrap().received, ["One. "]);
    assert_eq!((outcome.text.as_str(), outcome.undelivered.as_str()), ("One. ", ""));
    assert!(outcome.failed_audio.is_empty());
}

// ---- writing the last one again -------------------------------------------------------------

fn again(app: &Arc<App>) {
    app.on_hotkey(hotkey::AGAIN, true);
    app.on_hotkey(hotkey::AGAIN, false);
    eventually("written again", || stands(app) == ("idle", 0));
    assert_eq!(app.unwritten(), None);
}

#[test]
fn the_last_dictation_can_be_written_again_the_same_way() {
    let (app, target) = app_writing_to(&[]);
    app.settings.lock().unwrap().save_history = false; // it does not need the history
    hears(&app, &[Ok("One."), Ok("Two.")]);
    speak(&app).unwrap();
    app.fake_recorder(hotkey::TYPE, Recorder::fake(second_of_sound(), None));
    app.stop_recording(None);
    eventually("written", || stands(&app) == ("idle", 0));
    again(&app);
    again(&app);
    let target = target.lock().unwrap();
    assert_eq!(target.received, ["One. ", "Two. ", "Two. ", "Two. "]);
    assert_eq!(target.outputs, ["paste", "keys", "keys", "keys"]);
}

#[test]
fn after_a_restart_the_last_dictation_comes_from_the_history() {
    let (app, target) = app_writing_to(&[]);
    app.remember("Yesterday.", 1000, false, 0.0);
    again(&app);
    assert_eq!(target.lock().unwrap().received, ["Yesterday. "]);
}

#[test]
fn with_nothing_to_write_again_it_says_so() {
    let (app, target) = app_writing_to(&[]);
    assert!(app.write_again(&NEVER).unwrap_err().contains("nothing to write again"));
    // Also when the person has deleted it.
    hears(&app, &[Ok("Secret.")]);
    speak(&app).unwrap();
    app.clear_history();
    assert!(app.write_again(&NEVER).is_err());
    assert_eq!(target.lock().unwrap().received, ["Secret. "]);
}

#[test]
fn words_that_get_there_the_second_time_no_longer_need_attention() {
    let (app, target) = app_writing_to(&[Err("Could not paste."), Err("Could not paste.")]);
    hears(&app, &[Ok("Do not lose me.")]);
    speak(&app).unwrap_err();
    assert!(app.write_again(&NEVER).is_err());
    assert_eq!(app.unwritten().unwrap().text, "Do not lose me.", "kept once, not twice");
    assert_eq!(app.write_again(&NEVER), Ok(true));
    assert_eq!(app.unwritten(), None);
    assert_eq!(target.lock().unwrap().received, ["Do not lose me. "]);
}

// ---- going to another window ----------------------------------------------------------------

fn moved_after(written: usize) -> NotWritten {
    NotWritten {
        why: "You went to another window, so Sayso stopped typing.".into(),
        written,
        moved: true,
    }
}

#[test]
fn only_what_was_not_typed_before_the_window_changed_is_kept() {
    let (app, target) = app_writing_to(&[]);
    target.lock().unwrap().answers = [Err(moved_after("Write ".len()))].into();
    hears(&app, &[Ok("Write this down.")]);
    let error = speak(&app).unwrap_err();
    assert!(error.contains("another window") && error.contains(KEPT), "{error}");
    assert_eq!(app.unwritten().unwrap().text, "this down.");
    assert_eq!(history(&app), ["Write this down."]);
    // Writing it again, in the right window, writes all of it and settles the matter.
    assert_eq!(app.write_again(&NEVER), Ok(true));
    assert_eq!(target.lock().unwrap().received, ["Write this down. "]);
    assert_eq!(app.unwritten(), None);
}

#[test]
fn while_speaking_the_rest_does_not_end_up_in_the_other_window() {
    let (app, target) = app_writing_to(&[]);
    target.lock().unwrap().answers = [Err(moved_after("One ".len()))].into();
    hears(&app, &[Ok("One two."), Ok("Three.")]);
    let ended = AtomicBool::new(false);
    let mut deliver = |text: &str| app.write_out(text, "keys", &NEVER);
    let mut writer = LiveWriter::new(&app, &ended, &NEVER, &mut deliver);
    writer.write(&second_of_sound());
    writer.write(&second_of_sound());
    let outcome = writer.finish(0);
    assert_eq!(target.lock().unwrap().received, ["Three. "]);
    assert_eq!(outcome.undelivered, "two. ");
    assert_eq!(outcome.text, "One two. Three. ");
    assert!(outcome.error.unwrap().contains("another window"));
}

// ---- all of it at once ----------------------------------------------------------------------

/// Speaks and cancels in a different order each round. Each recording carries its own number.
/// Whatever happens, words arrive in the order they were spoken, none twice and none missing
/// unless cancelled, and the app is ready for more at the end.
#[test]
fn a_busy_day_keeps_everything_in_order() {
    for seed in 1..=40u64 {
        let (app, target) = app_with_a_plain_key();
        *app.fake_speech.lock().unwrap() = Some(Box::new(move |samples| {
            let number = (samples[0] * 1000.0).round() as u64;
            std::thread::sleep(Duration::from_micros(seed * number % 700));
            Ok(format!("Word {number}."))
        }));
        let mut dice = seed;
        let mut cancelled = false;
        let mut spoken = Vec::new();
        let mut speaking = None;
        for number in 10..70 {
            dice = dice.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            match (dice >> 33) % 8 {
                0 if seed % 2 == 0 => {
                    app.cancel();
                    speaking = None;
                    cancelled = true;
                }
                1 => std::thread::sleep(Duration::from_micros((dice >> 40) % 900)),
                2..=4 => {
                    app.stop_recording(None);
                    spoken.extend(speaking.take());
                }
                _ if speaking.is_none() && !app.flow.lock().unwrap().is_full() => {
                    let samples = vec![number as f32 / 1000.0; SAMPLE_RATE as usize];
                    app.fake_recorder(hotkey::PASTE, Recorder::fake(samples, None));
                    speaking = Some(number);
                }
                _ => {}
            }
        }
        app.stop_recording(None);
        spoken.extend(speaking);
        eventually("the queue runs empty", || stands(&app) == ("idle", 0));
        let received = target.lock().unwrap().received.clone();
        let written: Vec<u64> = received
            .iter()
            .map(|text| text.trim_start_matches("Word ").trim_end_matches(". ").parse().unwrap())
            .collect();
        assert!(!written.is_empty() || cancelled, "seed {seed}");
        if cancelled {
            assert!(written.is_sorted_by(|a, b| a < b), "seed {seed}: {written:?}");
            assert!(written.iter().all(|n| spoken.contains(n)), "seed {seed}: {written:?}");
        } else {
            assert_eq!(written, spoken, "seed {seed}");
        }
        assert_eq!(app.unwritten(), None, "seed {seed}");
    }
}

// ---- words while speaking -------------------------------------------------------------------

#[test]
fn words_are_shown_only_for_the_recording_they_belong_to() {
    let (app, _) = app_writing_to(&[]);
    hears(&app, &[Ok("One."), Ok("Two.")]);
    assert!(!app.show_words(0, "too early"));
    record(&app);
    let id = app.flow.lock().unwrap().recording.as_ref().unwrap().id;
    assert!(app.show_words(id, "one"));
    app.stop_recording(None);
    assert!(!app.show_words(id, "one two"), "the recording is over");
    record(&app);
    assert!(!app.show_words(id, "one two"), "somebody is saying something else");
    app.cancel();
    assert!(!app.show_words(id + 1, "never mind"), "cancelled");
}

#[test]
fn text_that_has_to_be_written_goes_before_words_that_are_only_shown() {
    use preview::Reading;
    let (app, target) = app_with_a_plain_key();
    let speech = hears_when_told(&app);
    let settings = Settings::default();
    say(&app);
    model_is_busy(&app);
    record(&app);
    assert!(matches!(app.read_early(&second_of_sound(), &settings), Reading::Busy));
    speech.send("One.").unwrap();
    eventually("the first is written", || target.lock().unwrap().received.len() == 1);
    eventually("nothing is left to write", || stands(&app).1 == 0);
    speech.send("two").unwrap();
    assert!(matches!(app.read_early(&second_of_sound(), &settings), Reading::Text(text) if text == "two"));
    // Somebody else has the model, as when a phrase is written in "as you speak" mode.
    let engine = app.engine.lock().unwrap();
    assert!(matches!(app.read_early(&second_of_sound(), &settings), Reading::Busy));
    drop(engine);
}

#[test]
fn words_that_cannot_be_shown_early_do_no_harm() {
    let (app, target) = app_writing_to(&[]);
    hears(&app, &[Err("The model broke."), Ok("Still here.")]);
    let settings = Settings::default();
    assert!(matches!(
        app.read_early(&second_of_sound(), &settings),
        preview::Reading::GiveUp
    ));
    // Without the model that finds the pauses there is nothing to show, and nothing to wait for.
    let (tx, rx) = mpsc::channel();
    tx.send(second_of_sound()).unwrap();
    app.preview(rx, &NEVER, &mut |_| panic!("no words"));
    assert_eq!(speak(&app), Ok(true));
    assert_eq!(target.lock().unwrap().received, ["Still here. "]);
}

#[test]
fn words_are_shown_only_when_asked_for_and_never_through_the_cloud() {
    let (app, _) = app_writing_to(&[]);
    let vad = models::vad_path(&app.models_dir());
    std::fs::create_dir_all(vad.parent().unwrap()).unwrap();
    std::fs::write(&vad, "").unwrap();
    let wants = |change: &dyn Fn(&mut Settings)| {
        let mut settings = Settings {
            model_id: Some(models::CATALOG[0].id.into()),
            show_words: true,
            ..Settings::default()
        };
        change(&mut settings);
        *app.settings.lock().unwrap() = settings;
        app.wants_preview()
    };
    assert!(wants(&|_| {}));
    assert!(!wants(&|s| s.show_words = false));
    assert!(
        !wants(&|s| s.show_overlay = false),
        "there is no indicator to show them in"
    );
    assert!(!wants(&|s| s.model_id = None));
    for model in cloud::CATALOG {
        assert!(!wants(&|s| s.model_id = Some(model.id.into())), "{}", model.id);
    }
    std::fs::remove_file(vad).unwrap();
    assert!(!wants(&|_| {}));
    assert!(!Settings::default().show_words);
}

// ---- transcripts ----------------------------------------------------------------------------

use transcribing::{Phrase, Scribe};

/// Says something every two seconds, until told that nobody listens.
fn talks(times: usize) -> impl FnOnce(&mut Scribe) -> Option<String> + Send + 'static {
    move |scribe| {
        for i in 0..times {
            let samples = &second_of_sound();
            let at = i as f64 * 2.0;
            if !scribe.write(&Phrase { at, samples, who: None }) || !scribe.heard(at + 2.0) {
                break;
            }
        }
        None
    }
}

fn is_done(app: &App) {
    eventually("the transcript is done", || app.making.lock().unwrap().is_none());
}

fn lines(app: &App, id: u64) -> Vec<String> {
    let transcript = app.transcript(id).unwrap();
    transcript.lines.into_iter().map(|line| line.text).collect()
}

#[test]
fn a_transcript_is_written_down_with_times_and_nowhere_else() {
    let (app, target) = app_writing_to(&[]);
    hears(&app, &[Ok("Hello."), Ok(" "), Ok("Next, new line, please.")]);
    app.settings.lock().unwrap().voice_commands = true;
    let id = app.make_transcript("a.mp3".into(), Some(6.0), None, talks(3)).unwrap();
    is_done(&app);
    let transcript = app.transcript(id).unwrap();
    let said: Vec<_> = transcript
        .lines
        .iter()
        .map(|l| (l.at, l.until, l.text.as_str()))
        .collect();
    assert_eq!(said, [(0.0, 1.0, "Hello."), (4.0, 5.0, "Next, new line, please.")]);
    assert!(transcript.complete && transcript.note.is_none());
    assert_eq!((transcript.title.as_str(), transcript.seconds), ("a.mp3", 6.0));
    assert!(target.lock().unwrap().received.is_empty() && history(&app).is_empty());
    let list = app.list_transcripts();
    assert_eq!((list.len(), list[0].words, list[0].running), (1, 5, false));
    app.delete_transcript(id).unwrap();
    assert!(app.list_transcripts().is_empty() && app.transcript(id).is_err());
}

#[test]
fn a_transcript_that_fails_half_way_keeps_what_it_has() {
    let (app, _) = app_writing_to(&[]);
    hears(&app, &[Ok("One."), Err("No connection.")]); // asking again would panic
    let id = app.make_transcript("a.mp3".into(), None, None, talks(5)).unwrap();
    is_done(&app);
    let transcript = app.transcript(id).unwrap();
    assert_eq!(lines(&app, id), ["One."]);
    assert!(!transcript.complete);
    assert_eq!(transcript.note.as_deref(), Some("No connection."));
    assert_eq!(app.unwritten(), None, "nothing somebody dictated is missing");

    // The same when the file is broken, or nobody speaks in it.
    hears(&app, &[]);
    let note = |listen: fn(&mut Scribe) -> Option<String>| {
        let id = app.make_transcript("b.mp3".into(), None, None, listen).unwrap();
        is_done(&app);
        let transcript = app.transcript(id).unwrap();
        (transcript.complete, transcript.note.unwrap())
    };
    assert_eq!(note(|_| Some("Damaged.".into())), (false, "Damaged.".into()));
    assert_eq!(
        note(|_| None),
        (true, "Nobody seems to speak in this recording.".into())
    );
}

#[test]
fn a_transcript_can_be_watched_and_stopped() {
    let (app, _) = app_writing_to(&[]);
    let speech = hears_when_told(&app);
    let id = app.make_transcript("a.mp3".into(), None, None, talks(100)).unwrap();
    speech.send("One.").unwrap();
    eventually("the first line is there", || lines(&app, id) == ["One."]);
    let list = app.list_transcripts();
    assert_eq!((list.len(), list[0].id, list[0].running), (1, id, true));
    assert!(
        app.make_transcript("b.mp3".into(), None, None, talks(1)).is_err(),
        "one at a time"
    );
    assert!(app.delete_transcript(id).is_err());
    model_is_busy(&app);
    app.stop_transcript();
    speech.send("Two.").unwrap(); // was already being heard
    is_done(&app);
    let transcript = app.transcript(id).unwrap();
    assert_eq!(lines(&app, id), ["One.", "Two."]);
    assert!(!transcript.complete && transcript.note.unwrap().contains("stopped"));
    app.stop_transcript(); // nothing to stop
    hears(&app, &[Ok("Again.")]);
    let next = app.make_transcript("b.mp3".into(), None, None, talks(1)).unwrap();
    is_done(&app);
    assert_eq!(lines(&app, next), ["Again."]);
}

#[test]
fn dictation_goes_before_a_transcript() {
    let (app, target) = app_with_a_plain_key();
    let speech = hears_when_told(&app);
    let id = app.make_transcript("a.mp3".into(), None, None, talks(3)).unwrap();
    model_is_busy(&app);
    say(&app);
    speech.send("From the file.").unwrap();
    // The next answer goes to the person, not to the next phrase of the file.
    speech.send("From me.").unwrap();
    eventually("the dictation is written", || {
        target.lock().unwrap().received == ["From me. "]
    });
    speech.send("File again.").unwrap();
    speech.send("The end.").unwrap();
    is_done(&app);
    assert_eq!(lines(&app, id), ["From the file.", "File again.", "The end."]);
}

#[test]
fn what_was_heard_survives_a_crash() {
    let (app, _) = app_writing_to(&[]);
    let speech = hears_when_told(&app);
    let (go, wait) = mpsc::channel::<()>();
    let id = app
        .make_transcript("a.mp3".into(), None, None, move |scribe| {
            let samples = &second_of_sound();
            scribe.write(&Phrase {
                at: 0.0,
                samples,
                who: None,
            });
            scribe.save(); // as every ten seconds
            let _ = wait.recv();
            None
        })
        .unwrap();
    speech.send("One.").unwrap();
    let saved = || app.transcripts.load(id).is_some_and(|t| t.lines.len() == 1);
    eventually("it is saved meanwhile", saved);
    // Another engine on the same folder, as after a restart.
    let next = App::new(app.data_dir.clone(), hotkeys(|_, _| Ok(())));
    let list = next.list_transcripts();
    assert_eq!((list.len(), list[0].running, list[0].complete), (1, false, false));
    drop(go);
    is_done(&app);
}

#[test]
fn a_file_is_only_transcribed_when_it_can_be() {
    let (app, _) = app_writing_to(&[]);
    let refused = |path: &str| app.start_file_transcript(path).unwrap_err();
    assert!(refused("a.mp3").contains("speech model"));
    app.settings.lock().unwrap().model_id = Some(cloud::CATALOG[0].id.into());
    assert!(refused("a.mp3").contains("API key"));
    app.set_api_key(Some("test".into()));
    assert!(refused("a.mp3").contains("voice-activity"));
    assert!(app.list_transcripts().is_empty(), "nothing is left behind");
}

// ---- calls ----------------------------------------------------------------------------------

use crate::transcripts::{Line, Who};
use calls::{Detector, Source as Device};

/// Takes everything that is not silent for speech.
#[derive(Default)]
struct Loud {
    heard: usize,
    open: Vec<f32>,
    done: VecDeque<(usize, Vec<f32>)>,
}

impl Detector for Loud {
    fn listen(&mut self, sound: &[f32]) {
        self.heard += sound.len();
        if sound.iter().any(|s| *s != 0.0) {
            self.open.extend_from_slice(sound);
        } else {
            self.finish(sound.len());
        }
    }
    fn is_speaking(&self) -> bool {
        !self.open.is_empty()
    }
    fn phrase(&mut self) -> Option<(usize, Vec<f32>)> {
        self.done.pop_front()
    }
    fn end(&mut self) {
        self.finish(0);
    }
}

impl Loud {
    fn finish(&mut self, since: usize) {
        if !self.open.is_empty() {
            let phrase = std::mem::take(&mut self.open);
            self.done.push_back((self.heard - since - phrase.len(), phrase));
        }
    }
}

fn device(ended: Option<&str>) -> (mpsc::Sender<Vec<f32>>, Device) {
    let (tx, sound) = mpsc::channel();
    let recorder = Some(Recorder::fake(Vec::new(), ended.map(str::to_string)));
    (tx, Device { recorder, sound })
}

/// Sound as loud as `level`, or silence.
fn sound(level: f32, seconds: f64) -> Vec<f32> {
    vec![level; (seconds * SAMPLE_RATE as f64) as usize / 512 * 512]
}

const YOU: f32 = 0.1;
const OTHERS: f32 = 0.2;

struct Call {
    app: Arc<App>,
    id: u64,
    you: mpsc::Sender<Vec<f32>>,
    others: mpsc::Sender<Vec<f32>>,
}

/// A call in which `answers` says what is understood, from the loudness and length of a phrase.
fn call(
    answers: impl Fn(f32, f64) -> Result<String, String> + Send + 'static,
    open: impl FnMut(Who) -> Result<Device, String> + Send + 'static,
) -> Call {
    let (app, _) = app_writing_to(&[]);
    *app.fake_speech.lock().unwrap() = Some(Box::new(move |samples: &[f32]| {
        answers(samples[0], samples.len() as f64 / SAMPLE_RATE as f64)
    }));
    let ((you, your_device), (others, their_device)) = (device(Some("Gone.")), device(Some("Gone.")));
    let loud = || Box::<Loud>::default() as Box<dyn Detector>;
    let sides = [
        (loud(), your_device, Duration::ZERO),
        (loud(), their_device, Duration::ZERO),
    ];
    let id = app.make_call_transcript(sides, None, open).unwrap();
    Call { app, id, you, others }
}

fn nothing_to_open(_: Who) -> Result<Device, String> {
    Err("No microphone found.".into())
}

fn by_loudness(level: f32, _: f64) -> Result<String, String> {
    Ok(if level == YOU { "From me." } else { "From them." }.to_string())
}

impl Call {
    fn said(&self) -> Vec<(Who, String)> {
        let lines = self.app.transcript(self.id).unwrap().lines;
        lines.into_iter().map(|l| (l.who.unwrap(), l.text)).collect()
    }

    /// Hangs up, and answers with the finished transcript.
    fn end(self) -> crate::transcripts::Transcript {
        self.app.stop_transcript();
        drop((self.you, self.others));
        is_done(&self.app);
        self.app.transcript(self.id).unwrap()
    }
}

#[test]
fn both_sides_of_a_call_are_written_down_in_order() {
    let call = call(by_loudness, nothing_to_open);
    let summary = call.app.list_transcripts().remove(0);
    assert!(summary.running && summary.listening);
    // You speak first, while the others are quiet; then they do, and you agree at the end.
    for (you, others, seconds) in [
        (YOU, 0.0, 1.0),
        (0.0, 0.0, 1.0),
        (0.0, OTHERS, 2.0),
        (0.0, 0.0, 1.0),
        (YOU, 0.0, 1.0),
    ] {
        call.you.send(sound(you, seconds)).unwrap();
        call.others.send(sound(others, seconds)).unwrap();
    }
    eventually("the first two are written while the call goes on", || {
        call.said().len() == 2
    });
    // Your last words were not finished yet when the call ended.
    let transcript = call.end();
    let whos: Vec<_> = transcript.lines.iter().map(|l| l.who.unwrap()).collect();
    assert_eq!(whos, [Who::You, Who::Others, Who::You]);
    for (line, at) in transcript.lines.iter().zip([0.0, 2.0, 5.0]) {
        assert!((line.at - at).abs() < 0.2, "{line:?} instead of {at}");
    }
    assert!(
        transcript.complete && transcript.note.is_none(),
        "{:?}",
        transcript.note
    );
}

#[test]
fn what_the_speakers_play_is_not_written_down_twice() {
    // The microphone hears the others through the speakers, a little later and worse.
    let answers = |level, seconds| {
        Ok(match (level == YOU, seconds > 1.5) {
            (false, _) => "Shall we meet on Tuesday at nine in the morning?",
            (true, true) => "shall we meet Tuesday at nine in the morning",
            (true, false) => "Tuesday is fine for me.",
        }
        .to_string())
    };
    let call = call(answers, nothing_to_open);
    call.others.send(sound(OTHERS, 2.0)).unwrap();
    call.you.send(sound(0.0, 0.1)).unwrap();
    call.you.send(sound(YOU, 2.0)).unwrap();
    call.you.send(sound(0.0, 1.0)).unwrap();
    call.you.send(sound(YOU, 1.0)).unwrap();
    call.you.send(sound(0.0, 0.5)).unwrap();
    // Nothing of yours is written before it is clear what the others said meanwhile.
    std::thread::sleep(Duration::from_millis(200));
    assert!(call.said().is_empty());
    call.others.send(sound(0.0, 3.0)).unwrap();
    eventually("both are written", || call.said().len() == 2);
    let transcript = call.end();
    let texts: Vec<_> = transcript.lines.iter().map(|l| l.text.as_str()).collect();
    assert_eq!(
        texts,
        [
            "Shall we meet on Tuesday at nine in the morning?",
            "Tuesday is fine for me."
        ]
    );
}

#[test]
fn an_echo_has_the_same_words_at_the_same_time() {
    let line = |who, at: f64, text: &str| Line {
        at,
        until: at + 3.0,
        text: text.into(),
        who: Some(who),
    };
    let theirs = [line(Who::Others, 10.0, "Can you send me the numbers for March?")];
    let echo = |at, text| calls::is_echo(&line(Who::You, at, text), &theirs);
    assert!(echo(10.2, "can you send me the numbers for March"));
    assert!(echo(10.2, "Send me the numbers for much"));
    assert!(echo(10.2, "and send me the number for March"));
    assert!(
        !echo(60.0, "Can you send me the numbers for March?"),
        "you repeat it later"
    );
    assert!(!echo(10.2, "Yes."));
    assert!(!echo(
        10.2,
        "The numbers for March are not ready, I will send them tomorrow."
    ));
    assert!(!echo(10.2, ""));
    assert!(!calls::is_echo(&line(Who::You, 10.0, "Hello."), &[]));
}

#[test]
fn a_call_goes_on_when_a_device_goes_away() {
    // Headphones are unplugged, and the default microphone takes over.
    let (new_you, new_device) = device(None);
    let mut new_device = Some(new_device);
    let (first, second) = call_opening(move |who| {
        assert_eq!(who, Who::You);
        new_device.take().ok_or_else(|| "opened twice".to_string())
    });
    let mut call = first;
    call.you.send(sound(YOU, 1.0)).unwrap();
    call.others.send(sound(0.0, 1.0)).unwrap();
    call.you = second; // the first sender is dropped: the device is gone
    eventually("what was said before is written", || call.said().len() == 1);
    call.others.send(sound(0.0, 9.0)).unwrap();
    std::thread::sleep(Duration::from_millis(200));
    new_you.send(sound(0.0, 0.5)).unwrap();
    new_you.send(sound(YOU, 1.0)).unwrap();
    new_you.send(sound(0.0, 0.5)).unwrap();
    call.others.send(sound(0.0, 5.0)).unwrap();
    eventually("and what was said after", || call.said().len() == 2);
    drop(new_you);
    let transcript = call.end();
    assert_eq!(transcript.lines[0].at, 0.0);
    assert!(transcript.lines[1].at >= 1.4, "{:?}", transcript.lines);
    assert!(transcript.complete);
}

fn call_opening(open: impl FnMut(Who) -> Result<Device, String> + Send + 'static) -> (Call, mpsc::Sender<Vec<f32>>) {
    (call(by_loudness, open), mpsc::channel().0)
}

#[test]
fn a_call_without_a_microphone_says_so_and_keeps_the_others() {
    let (mut call, nobody) = call_opening(nothing_to_open);
    call.you = nobody;
    call.others.send(sound(OTHERS, 1.0)).unwrap();
    call.others.send(sound(0.0, 1.0)).unwrap();
    eventually("the others are written", || call.said().len() == 1);
    let transcript = call.end();
    let note = transcript.note.unwrap();
    assert!(
        note.contains("microphone could not be heard") && note.contains("No microphone found"),
        "{note}"
    );
    assert!(transcript.complete, "it was heard to the end");
}

#[test]
fn ending_a_call_twice_leaves_out_the_rest() {
    let call = call(by_loudness, nothing_to_open);
    let speech = hears_when_told(&call.app);
    for _ in 0..5 {
        call.others.send(sound(OTHERS, 1.0)).unwrap();
        call.others.send(sound(0.0, 1.0)).unwrap();
    }
    model_is_busy(&call.app);
    call.app.stop_transcript();
    let summary = call.app.list_transcripts().remove(0);
    assert!(summary.running && !summary.listening, "the rest is still being written");
    call.app.stop_transcript();
    speech.send("The first.").unwrap();
    is_done(&call.app);
    let transcript = call.app.transcript(call.id).unwrap();
    assert_eq!(transcript.lines.len(), 1);
    assert!(!transcript.complete);
}

#[test]
fn a_call_that_fails_lets_go_of_the_microphone() {
    let call = call(|_, _| Err("No connection.".into()), nothing_to_open);
    call.others.send(sound(OTHERS, 1.0)).unwrap();
    call.others.send(sound(0.0, 1.0)).unwrap();
    is_done(&call.app);
    eventually("nobody listens any more", || call.you.send(Vec::new()).is_err());
    let transcript = call.app.transcript(call.id).unwrap();
    assert_eq!(transcript.note.as_deref(), Some("No connection."));
    assert!(!transcript.complete);
}

#[test]
fn a_call_is_only_listened_to_when_it_can_be_written_down() {
    let (app, _) = app_writing_to(&[]);
    assert!(app.start_call_transcript().unwrap_err().contains("speech model"));
    app.settings.lock().unwrap().model_id = Some(cloud::CATALOG[0].id.into());
    app.set_api_key(Some("test".into()));
    assert!(app.start_call_transcript().unwrap_err().contains("voice-activity"));
    assert!(app.list_transcripts().is_empty(), "nothing is left behind");
}
