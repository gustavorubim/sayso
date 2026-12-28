//! JSON-lines protocol with the desktop shell.
//!
//! Request  (stdin):  `{"id": 1, "method": "get_settings", "params": {...}}`
//! Response (stdout): `{"id": 1, "result": ...}` or `{"id": 1, "error": "..."}`
//! Event    (stdout): `{"event": "status", "payload": ...}`

use std::io::{BufRead, Write};
use std::sync::Arc;

use serde::Serialize;
use serde_json::{json, Value};

use crate::app::App;
use crate::settings::Settings;
use crate::{audio, download, models};

fn write_line(v: &Value) {
    let stdout = std::io::stdout();
    let mut lock = stdout.lock();
    let _ = writeln!(lock, "{v}");
    let _ = lock.flush();
}

static QUIET: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Stops events being written to stdout. For command-line use and tests, where nothing is
/// listening and the lines would only be noise.
pub fn set_quiet(quiet: bool) {
    QUIET.store(quiet, std::sync::atomic::Ordering::Relaxed);
}

/// Send an event to the shell.
pub fn emit(event: &str, payload: impl Serialize) {
    if QUIET.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    write_line(&json!({ "event": event, "payload": payload }));
}

pub fn serve(app: Arc<App>) {
    let stdin = std::io::stdin();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let req: Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("bad request: {e}");
                continue;
            }
        };
        let id = req.get("id").cloned().unwrap_or(Value::Null);
        let method = req.get("method").and_then(Value::as_str).unwrap_or("").to_string();
        let params = req.get("params").cloned().unwrap_or(Value::Null);
        if !SLOW.contains(&method.as_str()) {
            answer(&app, &id, &method, params);
            continue;
        }
        let (worker_app, worker_id) = (app.clone(), id.clone());
        // Named like this thread, which may survive a panic (see main.rs).
        let worker = std::thread::Builder::new()
            .name("rpc".into())
            .spawn(move || answer(&worker_app, &worker_id, &method, params));
        if let Err(e) = worker {
            write_line(&json!({ "id": id, "error": format!("Could not start: {e}") }));
        }
    }
}

/// Requests that wait for the network or a speech model. Each gets a thread of its own, so the
/// rest of the interface keeps working meanwhile.
const SLOW: &[&str] = &[
    "get_account_usage",
    "list_rewrite_models",
    "get_transcript",
    "list_transcripts",
    "retry_unwritten",
    "rewrite_text",
    "start_call_transcript",
    "start_file_transcript",
    "test_microphone",
    "transcribe_file",
];

fn answer(app: &Arc<App>, id: &Value, method: &str, params: Value) {
    // A panic in a handler must not kill this thread: the process would stay alive, so
    // the shell would not restart it, and every later request would hang.
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| dispatch(app, method, params)));
    match outcome {
        Ok(Ok(result)) => write_line(&json!({ "id": id, "result": result })),
        Ok(Err(error)) => write_line(&json!({ "id": id, "error": error })),
        Err(_) => write_line(&json!({ "id": id, "error": "The speech engine hit an internal error." })),
    }
}

fn str_param(params: &Value, key: &str) -> Result<String, String> {
    params
        .get(key)
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| format!("missing parameter: {key}"))
}

fn id_param(params: &Value) -> Result<u64, String> {
    let id = params.get("id").and_then(Value::as_u64);
    id.ok_or_else(|| "missing parameter: id".into())
}

fn to_value(v: impl Serialize) -> Result<Value, String> {
    serde_json::to_value(v).map_err(|e| e.to_string())
}

pub(crate) fn dispatch(app: &Arc<App>, method: &str, params: Value) -> Result<Value, String> {
    match method {
        "get_settings" => to_value(app.settings.lock().unwrap().clone()),
        "save_settings" => {
            let new: Settings = serde_json::from_value(params).map_err(|e| e.to_string())?;
            app.save_settings(new)?;
            to_value(app.settings.lock().unwrap().clone())
        }
        "pause_shortcuts" => {
            app.pause_shortcuts(params.get("paused").and_then(Value::as_bool).unwrap_or(false))?;
            Ok(Value::Null)
        }
        "get_status" => to_value(app.status()),
        "get_problems" => to_value(app.problems()),
        "get_unwritten" => to_value(app.unwritten()),
        "retry_unwritten" => {
            app.retry_unwritten()?;
            to_value(app.unwritten())
        }
        "discard_unwritten" => {
            app.discard_unwritten();
            Ok(Value::Null)
        }
        "list_models" => {
            let mut list = models::list(&app.models_dir(), &app.downloading());
            list.extend(models::cloud_list(app.has_api_key()));
            to_value(list)
        }
        "get_spending" => to_value(app.spending()),
        "get_account_usage" => to_value(app.account_usage()?),
        "download_model" => {
            download::start(app.clone(), &str_param(&params, "id")?)?;
            Ok(Value::Null)
        }
        "cancel_download" => {
            app.cancel_download(&str_param(&params, "id")?);
            Ok(Value::Null)
        }
        "delete_model" => {
            app.delete_model(&str_param(&params, "id")?)?;
            Ok(Value::Null)
        }
        "list_input_devices" => to_value(audio::input_devices()),
        "test_microphone" => to_value(app.test_microphone()?),
        "get_history" => to_value(app.history.lock().unwrap().clone()),
        "delete_history_item" => {
            app.delete_history_item(id_param(&params)?);
            Ok(Value::Null)
        }
        "list_transcripts" => to_value(app.list_transcripts()),
        "get_transcript" => to_value(app.transcript(id_param(&params)?)?),
        "delete_transcript" => {
            app.delete_transcript(id_param(&params)?)?;
            Ok(Value::Null)
        }
        "stop_transcript" => {
            app.stop_transcript();
            Ok(Value::Null)
        }
        "start_call_transcript" => to_value(app.start_call_transcript()?),
        "start_file_transcript" => to_value(app.start_file_transcript(&str_param(&params, "path")?)?),
        "clear_history" => {
            app.clear_history();
            Ok(Value::Null)
        }
        "get_default_settings" => to_value(Settings::default()),
        "set_api_key" => {
            let key = params
                .get("key")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|k| !k.is_empty());
            app.set_api_key(key.map(str::to_string));
            Ok(Value::Null)
        }
        "list_rewrite_models" => to_value(crate::rewrite::list_models()?),
        "toggle_recording" => {
            app.toggle(crate::app::Kind::Dictate, None);
            Ok(Value::Null)
        }
        "toggle_capture" => {
            app.toggle(crate::app::Kind::Capture, None);
            Ok(Value::Null)
        }
        "transcribe_file" => {
            let path = str_param(&params, "path")?;
            if params.get("live").and_then(Value::as_bool).unwrap_or(false) {
                to_value(app.transcribe_file_live(&path)?)
            } else {
                to_value(app.transcribe_file(&path)?)
            }
        }
        "rewrite_text" => to_value(app.rewrite_text(&str_param(&params, "text")?)?),
        "copy_text" => {
            crate::paste::copy(&str_param(&params, "text")?)?;
            Ok(Value::Null)
        }
        other => Err(format!("unknown method: {other}")),
    }
}
