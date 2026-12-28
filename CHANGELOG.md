# Changelog

Notable changes to Sayso. The format follows [Keep a Changelog](https://keepachangelog.com), and versions
follow [Semantic Versioning](https://semver.org).

## 1.0.0

### Added

- Transcripts: have an audio or video file written down, with the time of each phrase. Copy the text, or save it with
  times or as subtitles
- Write down a call, both sides of it: what you say and what the others say, each with a name and a time. Use headphones
  for the best result
- Computer audio on macOS 14.6 and newer

### Fixed

- Computer audio is written when the sound stops, not only when it starts again
- On Linux, the list of microphones no longer depends on opening each of them

## 0.9.0

### Added

- See your words while you speak: an option in Settings shows them in the listening indicator, a second or so behind
  you. It works with the model you already have


## 0.8.0

### Added

- Speak again without waiting: the next dictation can start while the last one is still being written. Everything is
  written in the order you said it
- A shortcut to cancel a dictation, while you speak or before it is written
- A shortcut to write the last dictation again
- Rewrite styles: have your words written as an email, a chat message or notes
- A microphone test in Settings that says whether you are too quiet, too loud or just right
- Fix a wrong word straight from History, and save the dictionary to a file or add words from one

### Changed

- Typing key by key stops when you go to another window (on Windows), so the rest does not end up there. Sayso keeps
  what is missing

### Fixed

- One unreadable entry in the record of cloud costs no longer empties the whole record
- Update checks while offline leave one line in the log file instead of a page

## 0.7.2

### Added

- A log file with what went wrong, to help find a problem. It never contains what you dictate. Settings shows where
  it is

### Fixed

- Words are no longer lost when they cannot be written where the cursor is, or when the speech model or the cloud
  fails. They are saved to History first, and the window offers to copy them or to try the recording again
- When writing as you speak, one failure no longer drops everything you say after it
- A recording that reaches its limit of 15 minutes, or whose microphone is unplugged, is written and says why. Before,
  it went on listening to nothing. When writing as you speak, the limit is now 4 hours
- Pressing a shortcut while Sayso is still writing now says so instead of doing nothing
- A damaged settings file no longer resets everything. Settings that can be read are kept, and a copy of the last
  saved ones is used if the file cannot be read at all
- "New line" and "new paragraph" are written as words in the middle of a sentence. Pause around them to get a break
- Removing fillers no longer deletes "um" where it is a word, as in Portuguese and German
- Dictionary entries such as "C++", ".net" and Japanese words now work
- A shortcut that another program has taken, and a chosen microphone that is not connected, are now reported clearly
- The indicator no longer stays on "Listening" if the speech engine stops
- A slow answer from OpenRouter no longer holds up the rest of the window
- A rewrite that was cut short is no longer used in place of your words

## 0.7.1

### Fixed

- On Windows, keyboard shortcuts did nothing, and the listening indicator did not appear, while a program that takes
  every key for itself was in front. Sayso now hears its shortcuts there too, and keeps them from that program

## 0.7.0

### Added

- Four shortcuts in place of two: paste, type key by key, and both again with the text rewritten first. They sit side
  by side under Settings. Each has its own choice between holding to talk and pressing to start and stop
- Every shortcut can now be keys or, on Windows, a mouse button. Before, the typing shortcut could only be a mouse
  button and the others only keys. Your current shortcuts are kept
- Media, volume, browser, Pause, Scroll Lock and Insert keys can be shortcuts on their own, as F1 to F24 already could

### Fixed

- Recording a shortcut did nothing, without a word, when the key could not be used, such as the plain letters many
  programmable keypads send. Sayso now says why and what to do instead
- While a shortcut is being recorded, Sayso's current shortcuts no longer start a dictation
- On Windows, text is no longer written while Ctrl, Shift, Alt or Win is still held down from stopping the recording,
  which could turn it into other shortcuts

## 0.6.0

### Added

- Cloud speech models. Under Speech models, pick one of seven of the most accurate transcription models on
  OpenRouter (Microsoft, Mistral, ElevenLabs, xAI, Google and OpenAI), using the same API key as Rewrite. Each shows
  its accuracy and roughly what an hour of speech costs. Dictionary words are passed on as hints. If the cloud cannot
  be reached, a model on this computer writes your words instead, if you have downloaded one
- A tracker of what the cloud has cost since Sayso started, today, this week and this month, from the cost OpenRouter
  reports with every request, plus what the whole OpenRouter account has spent. History shows the cost of each
  dictation

### Fixed

- Updated `serde_json`, which the speech engine uses to read every request and reply, to fix two known
  vulnerabilities (RUSTSEC-2026-0649 and RUSTSEC-2026-0650)

## 0.5.0

### Added

- Typing shortcut (Windows). Record a spare mouse button under Settings to dictate with it. It types your words key
  by key, for apps that do not take pasted text, and has its own choice between holding and pressing to start and stop

### Fixed

- Updated two libraries with known vulnerabilities (`cookie` and `url`)

## 0.4.4

### Fixed

- Settings and history are now saved in one step. If the app was killed or the computer lost power while saving,
  the file could be left half-written and the app would start again with default settings
- A very short tap on the shortcut could crash the speech engine with some models (Whisper among them)
- The app now keeps restarting the speech engine if it stops. It used to give up after the third time in a
  session, however long the session had lasted
- Asking the engine to transcribe something that is not a file (a device name such as `CON` on Windows) made it
  stop answering; it is now refused
- Audio containing values a sound card should never produce (not-a-number, infinities, far out of range) is
  cleaned before it reaches the speech model

### Changed

- Releases are tested harder. New stress tests cover hundreds of dictations in a row, model switching,
  ten-minute recordings, hostile audio, a flood of requests, the engine being killed mid-save, and interrupted
  or corrupted downloads
- The installers that are published are now the very ones that were tested, and a release can be rehearsed
  without publishing anything
- The build pipeline no longer uses the deprecated Node 20 runtime, and duplicated work was removed from it

## 0.4.3

### Added

- A "Check for updates" button in the sidebar, under the version number

### Fixed

- Ending a dictation with "new line" or "new paragraph" now leaves the line break; it used to be dropped and
  replaced by a space

### Changed

- A much larger test suite guards every release: audio regression tests that run real recordings through real
  speech models, tests for the engine's protocol and state, tests for every screen of the interface, and a
  packaged-app check that transcribes a recording
- `sayso-core fetch` downloads models from the command line, with the same checksum verification as the app

### Removed

- The Intel Mac build. macOS releases are for Apple silicon only from now on; 0.4.2 is the last version with
  an Intel installer

## 0.4.2

### Fixed

- Whisper models are accurate again. Version 0.4.0 shortened the silence Whisper appends to audio; measured
  on a real test set, that raised Whisper Large v3 Turbo's word error rate from 4.9% to 8.6%. The engine's own
  setting is restored. Whisper is somewhat slower than in 0.4.0 as a result

### Changed

- The README explains how to open Sayso on a Mac that reports it as damaged; the real fix, notarization by
  Apple, needs a Developer ID certificate

### Added

- Three speech models: **Parakeet Ultra** (now the recommended model), **Cohere Transcribe** (the most accurate
  in our tests) and **Qwen3-ASR 0.6B** (30 languages and 22 Chinese dialects)
- `sayso-core bench --eval <folder>` scores every installed model for word error rate and speed on a folder of
  recordings with known transcripts

### Changed

- The benchmark mode now runs the way the app does, with the system asked not to throttle it; pass
  `--background` to measure an ordinary background process

## 0.4.1

### Fixed

- macOS no longer reports the downloaded app as "damaged": builds made without a Developer ID certificate are
  now signed ad hoc, and CI checks the signature of the packaged app

### Changed

- Releases are built only after the full check suite passes on the tagged commit
- CI now builds the real app on each system, starts it, and has it check itself
- Tags with a suffix (`v0.5.0-beta.1`) publish as pre-releases that are not offered to stable users
- The interface is linted with ESLint, formatted with Prettier, and has unit tests
- A weekly dependency audit opens an issue when a shipped dependency has a known vulnerability
- The smoke test opens every screen, and a failure on one screen no longer blanks the whole window

## 0.4.0

### Changed

- Faster recognition, most of all when the computer is busy: the speech engine asks Windows not to throttle it
  and runs at slightly raised priority. With a game running, a 7-second clip went from about 1.15 s to 0.45 s
- Uses up to six threads (never more than the number of physical cores) instead of four
- Whisper models append 3 s of silence instead of the engine's longer default, roughly halving their time on
  short dictations

### Added

- Computer audio: an optional third shortcut that writes down what the computer is playing (a call, a video),
  at the cursor, each time the speaker pauses. Windows; Linux where a "Monitor" input exists
- `sayso-core bench`, a benchmark mode for measuring recognition speed and tuning options

### Security

- Model downloads are pinned to an exact revision and every file is checked against a SHA-256 checksum
- The interface can only call an explicit list of core methods, and only from the app's own pages
- Windows can no longer be navigated away from the app or open new windows; browser permissions are denied
- Rewrite replies are stripped of control characters, cannot add line breaks that were not dictated, and are
  rejected if far longer than what was said
- Dictations are kept out of clipboard history and cloud clipboard sync, and are cleared from the clipboard when
  the previous contents cannot be restored
- A crash inside a request no longer leaves the speech engine running but unresponsive
- Downloads and rewrite requests refuse non-HTTPS redirects
- Packaged apps can no longer be run as a plain Node.js runtime or load code from outside the app archive
- macOS entitlements reduced to the two the app needs
- Release builds verify the speech engine's checksum, compile before any signing secret is available, pin
  third-party actions to commit hashes, and no longer use a build cache

## 0.3.0

### Changed

- **The app is now called Sayso** (it was "Shortcut to Text"), with a new icon and colours. The repository moved to
  `gustavorubim/sayso`. Models, settings and history are carried over on first start. The old app is not removed
  automatically; uninstall it yourself.

### Added

- Write as you speak: an option in Settings to type each sentence at every pause while you keep talking
- Rewrite shortcut: a second, optional shortcut that dictates and then cleans up the text with a language model
  through OpenRouter, using your own API key, with a choice of model and editable instructions
- A "Try it" box on the Rewrite screen to test the key, model and instructions on typed text
- History marks dictations that were rewritten

## 0.2.1

### Fixed

- The tray icon and window icon were missing in the installed app

## 0.2.0

### Added

- Update notice in the sidebar: "Restart to update" once a new version has downloaded (Windows, Linux AppImage),
  or a download link where the app cannot update itself (macOS, Linux .deb)
- "Check for updates" in Settings
- The app checks for updates every six hours while it runs

### Changed

- Development runs use their own data folder, so `npm run dev` works while the installed app is open

## 0.1.1

### Fixed

- macOS installers now build when no code-signing secrets are configured

### Added

- Screenshots in the README

## 0.1.0

First version, released as "Shortcut to Text".

### Added

- Global dictation shortcut with hold-to-talk and press-to-toggle modes
- Text delivery by paste (with clipboard restore), simulated typing, or clipboard only
- Seven speech models downloadable from Hugging Face: Parakeet TDT 0.6B v3, Whisper Large v3 Turbo,
  Distil-Whisper Large v3.5, Whisper Small, Canary 180M Flash, SenseVoice Small, Moonshine Base
- Model downloads with progress, cancel and resume
- Dictionary replacements, spoken line breaks, and optional filler removal
- Local, searchable dictation history
- Listening indicator, tray icon, and open-at-login
- Installers for Windows, macOS and Linux built by GitHub Actions
