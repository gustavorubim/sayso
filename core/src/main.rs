//! Sayso — native core.
//!
//! Runs as a child process of the desktop shell and talks JSON lines over
//! stdin/stdout (see `rpc.rs`). The main thread owns the global hotkey and the
//! OS event pump; everything else runs on worker threads.

mod app;
mod audio;
#[cfg(test)]
mod audio_tests;
mod bench;
mod cloud;
mod decode;
mod download;
mod engine;
mod history;
mod hotkey;
mod keyboard;
mod keys;
mod models;
mod mouse;
mod paste;
mod perf;
mod rewrite;
mod rpc;
#[cfg(test)]
mod rpc_tests;
mod settings;
mod spending;
#[cfg(test)]
mod stress_tests;
#[cfg(test)]
mod test_support;
mod textproc;
mod transcripts;
#[cfg(test)]
mod upgrade_tests;

use std::path::PathBuf;
use std::sync::{mpsc, Arc};

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("bench") => std::process::exit(bench::run()),
        Some("fetch") => std::process::exit(download::fetch_command()),
        _ => {}
    }

    // If a worker thread panics, state may be half-updated and locks poisoned. Exit so the
    // shell starts a fresh core instead of talking to a broken one. (Request handlers catch
    // their own panics first; see rpc.rs.)
    std::panic::set_hook(Box::new(|info| {
        // This ends up in the log file. Errors about slicing quote the text, which may be what
        // somebody dictated, so leave that part out.
        let message = info.payload_as_str().unwrap_or("unknown reason");
        let message = message.split(" of `").next().unwrap_or_default();
        let place = info.location().map(ToString::to_string).unwrap_or_default();
        eprintln!("panicked at {place}: {message}");
        if std::thread::current().name() != Some("rpc") {
            std::process::exit(101);
        }
    }));

    // The core has no window, so the system may treat it as background work and park it on
    // slow cores or behind busier programs. Recognition is what the user is waiting for.
    if !perf::request_full_speed() && cfg!(windows) {
        eprintln!("could not opt out of power throttling; recognition may be slower under load");
    }

    let data_dir = data_dir_from_args();
    if let Err(e) = std::fs::create_dir_all(&data_dir) {
        eprintln!("cannot create data dir {}: {e}", data_dir.display());
        std::process::exit(2);
    }

    let (hk_tx, hk_rx) = mpsc::channel();
    let app = Arc::new(app::App::new(data_dir, hk_tx));

    {
        let app = app.clone();
        std::thread::Builder::new()
            .name("rpc".into())
            .spawn(move || {
                rpc::serve(app);
                // stdin closed: the shell is gone, so are we.
                std::process::exit(0);
            })
            .expect("could not start the request thread");
    }

    app.warm_engine();
    hotkey::run(app, hk_rx);
}

fn data_dir_from_args() -> PathBuf {
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        if a == "--data-dir" {
            if let Some(p) = args.next() {
                return PathBuf::from(p);
            }
        }
    }
    std::env::temp_dir().join("sayso")
}
