# Architecture

```
┌──────────────────────── Electron ────────────────────────┐
│  main process (src/main)                                  │
│    windows · tray · login item · auto-update              │
│        │ IPC (contextBridge, src/preload)                 │
│  renderer (src/renderer)                                  │
│    settings window · listening indicator                  │
└────────────┬──────────────────────────────────────────────┘
             │ JSON lines over stdin / stdout
┌────────────┴──────────── Rust core (core/) ───────────────┐
│  main thread:  global hotkey + OS event pump (hotkey.rs)  │
│  rpc thread:   requests from Electron (rpc.rs)            │
│  workers:      recording (audio.rs) · transcription       │
│                (engine.rs) · downloads (download.rs)      │
│  state:        app.rs · queue.rs (what is written when)   │
└───────────────────────────────────────────────────────────┘
```

## Why two processes

Electron's `globalShortcut` reports key presses but not releases, so hold-to-talk needs native code. Putting the
hotkey, audio and inference in one Rust process keeps the hot path — key down to text pasted — free of the JavaScript
event loop, and a crash in native code cannot take the interface down with it. Electron restarts the core if it exits.

## The dictation path

1. `hotkey.rs` receives press/release on the main thread and calls `App::on_hotkey`.
2. `audio.rs` opens the microphone on its own thread and emits a `level` event every 50 ms.
3. On release, the recording is mixed to mono, resampled to 16 kHz, and handed to a worker thread.
4. `engine.rs` runs the model. Audio longer than 25 s is first split at pauses with Silero VAD. When a cloud model
   is chosen, `cloud.rs` sends the audio to OpenRouter as WAV instead (in pieces of at most two minutes, cut where it
   is quietest), and `spending.rs` records the cost the reply reports. If that fails, the best downloaded local
   model runs instead and the reason is shown after the text is written.
5. `textproc.rs` applies filler removal, spoken line breaks, and dictionary replacements.
6. `paste.rs` puts the text on the clipboard, sends the paste keystroke, and restores the clipboard.

One dictation can be recorded while earlier ones go through steps 4–6. `app/queue.rs` keeps them in a queue, and one
thread writes them in the order they were spoken. Results are announced when nobody is speaking. Cancelling drops the
recording or, without one, everything still to be written; a thread that is waiting for a slow model is left behind and
its answer ignored. Text is held back while Ctrl, Shift, Alt or Win is held to record the next dictation.

Variations on this path:

- **Writing as you speak.** The recorder also streams 16 kHz audio to a worker (`App::live_worker`) that runs the
  voice-activity model on it and performs steps 4–6 for each utterance as soon as the speaker pauses.
- **Shortcut slots.** `hotkey.rs` has one slot for each thing a shortcut can do: paste, type, the same two with a
  rewrite, computer audio, cancel, and write again. Any slot can hold keys or, on Windows, a mouse button, which `mouse.rs` watches with a
  low-level hook that exists only while one is in use. While the interface records a new shortcut it sends
  `pause_shortcuts`, so keys that are already taken reach the window. A pause ends by itself after a minute.
- **Programs that take every key** (Windows). A registered shortcut is silent while another program keeps all keys with
  a keyboard hook. `keyboard.rs` therefore also watches the shortcut keys with a hook of its own and renews it twice a
  second, because the newest hook is asked first. It compares each key with the shortcuts and passes on everything
  else; nothing typed is kept.
- **Typing shortcuts.** In step 6, `keys.rs` types the text key by key instead of pasting it. On Windows it looks at the
  window in front before each character and stops when that changes. The rest is kept (see below).
- **Computer audio.** This shortcut records the default output device (a WASAPI loopback on Windows)
  through the same live path. Audio is streamed to the worker and dropped, so memory stays flat on long calls.
- **Files.** `decode.rs` reads audio and video files piece by piece, on a thread that survives a broken file.
  `app/transcribing.rs` cuts the sound at the pauses and transcribes phrase by phrase. It waits whenever a dictation
  needs the model. `transcripts.rs` keeps the result.
- **Calls.** `app/calls.rs` records the microphone and the computer's sound side by side, each with a voice detector of
  its own. Your phrases wait until the others' are written, so that an echo from the speakers can be recognized by its
  words and left out. A device that goes away is opened again. Only the main process can start this, after a question
  the person has to answer.
- **Words while you speak.** `app/preview.rs` listens along on a copy of the sound and has the chosen model read the
  unfinished phrase again and again. Its words only reach the indicator, never the text that is written, and anything
  that has to be written goes first. A dedicated streaming model was measured and made twice as many mistakes in
  English; the numbers are at the top of that file.
- **Rewrite shortcuts.** Between steps 5 and 6, `rewrite.rs` sends the text to OpenRouter and the reply is delivered
  instead. If the request fails, the plain transcript is delivered and the error is shown.

7. `status` events drive the indicator window, which Electron shows without activating so focus never moves.

## When something fails

Words must survive whatever goes wrong after they were spoken:

- Text goes into the history before it is written. Text that could not be written, and audio that could not be
  transcribed (at most 15 minutes of it), is held in memory by `App::keep_unwritten`. The interface offers to copy it,
  try it again (`retry_unwritten`) or throw it away.
- While writing as you speak, `LiveWriter` carries on after a failure. Text goes out with the next piece, and audio
  that failed is kept.
- A recording that reaches its limit, or whose microphone is unplugged, ends like any other and then says why.
- Lasting problems, such as a shortcut another program has taken or a damaged settings file, are kept by
  `App::set_problem` until they are solved, so the window can show them whenever it opens. If it is hidden, Electron
  shows a notification.
- `settings.json` is read one field at a time, so one bad value costs only that setting. If the file cannot be read,
  `settings.backup.json` is used.
- Errors from both processes go to `logs/sayso.log`. Nothing dictated may be put in an error message.

## Protocol

One JSON object per line. The full list of methods and events, with types, is in
[`src/shared/types.ts`](../src/shared/types.ts); the Rust side is [`core/src/rpc.rs`](../core/src/rpc.rs).

```
→ {"id": 7, "method": "download_model", "params": {"id": "whisper-small"}}
← {"id": 7, "result": null}
← {"event": "download-progress", "payload": {"id": "whisper-small", "downloaded": 1048576, "total": 377293849, "done": false, "error": null}}
```

You can drive the core by hand, which is useful when debugging:

```bash
echo '{"id":1,"method":"list_models"}' | core/target/debug/sayso-core --data-dir /tmp/stt
```

`transcribe_file` (params: `{"path": "speech.wav"}`) runs the selected model on a WAV file without a microphone.
Add `"live": true` to push the file through the write-as-you-speak path and get the pieces back in order.

## Data on disk

Everything lives in Electron's per-user data folder (`%APPDATA%/sayso`,
`~/Library/Application Support/sayso`, `~/.config/sayso`):

| File | Contents |
| --- | --- |
| `settings.json` | All settings, including dictionary replacements |
| `settings.backup.json` | A copy of the settings as last saved |
| `history.json` | The last 300 dictations |
| `transcripts/<id>.json` | One transcript each, kept until deleted |
| `spending.json` | What cloud models and rewriting cost, per hour, for about a year |
| `*.damaged.json` | A file that could not be read, set aside instead of overwritten |
| `logs/sayso.log` | Errors, up to about 1 MB, and the file before it as `sayso.old.log` |
| `models/<id>/` | Downloaded model files |
| `models/_vad/` | The shared voice-activity model |
| `openrouter.key` | The OpenRouter API key, encrypted by the operating system's credential store |

## Security model

- The renderer is sandboxed with context isolation. It can call only the core methods listed in
  `RENDERER_METHODS` in `src/main/index.ts`, and only from the app's own pages. Starting a recording, reading a
  file, and handing over the API key are reachable from the main process alone.
- Windows cannot navigate away from the app's pages or open new windows, and all browser permission requests are
  denied.
- Model files are pinned to a repository revision and verified against SHA-256 checksums in `core/src/models.rs`.
- A rewrite reply is treated as untrusted: see `sanitize` in `core/src/rewrite.rs`.
- External links open in the system browser and only for `huggingface.co`, `github.com` and `openrouter.ai`.
- Network access is limited to model downloads from Hugging Face, update checks against GitHub Releases, and
  requests to OpenRouter: the transcribed text when a rewrite shortcut is used, and the recording when a cloud
  speech model is chosen.
- The OpenRouter key is encrypted with Electron's `safeStorage`. The interface can set or remove it but cannot
  read it back; the core receives it at start-up and keeps it in memory only.
- Audio is held in memory only for the length of a dictation, or until the user deals with it if it could not be
  transcribed, and is never written to disk. It leaves the computer only when the user has chosen a cloud model.
