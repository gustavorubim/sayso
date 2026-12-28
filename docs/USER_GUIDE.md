<p align="center"><img src="../resources/icon.png" width="112" alt="Sayso icon"></p>

# Sayso user and developer guide

[Back to the project README](../README.md)

Hold a keyboard shortcut, speak, let go — your words appear wherever the cursor is. Email, chat, documents, code
editors: any app.

Speech recognition runs on your computer with open models you choose and download from
[Hugging Face](https://huggingface.co). No account or subscription is needed for local recognition, and audio stays on the machine unless you choose cloud transcription. If you
want the most accurate transcription instead, you can pick a cloud model through your own
[OpenRouter](https://openrouter.ai) key, and Sayso keeps track of what it costs.

Runs on Windows, macOS (Apple silicon) and Linux.

![The main window while dictating: the shortcut keys light up and the app is listening](images/listening.png)

While you speak, a small indicator at the bottom of the screen shows your voice level:

<p align="center"><img src="images/indicator.png" width="380" alt="The listening indicator, with bars that follow your voice"></p>

**New here?** [Install it](#install), pick a model under **Speech models**, click into any text field, hold
`Ctrl+Shift+Space` (`⌥ Space` on macOS) and talk. Then see [which shortcut to use when](#paste-type-and-rewrite).

## Paste, Type and Rewrite

There are four ways to dictate, and each can have its own shortcut. Two questions decide which one to use: how the
text gets into the app, and whether it should be tidied first.

| | Writes what you said | Tidies it first |
| --- | --- | --- |
| **All at once** | **Paste** | **Paste + rewrite** |
| **Key by key** | **Type** | **Type + rewrite** |

![The four shortcuts under Settings, each with its own keys or mouse button](images/shortcuts.png)

### Paste or Type?

**Use Paste unless it does not work.** It is faster and copies your text exactly. Switch to **Type** when
nothing appears after you dictate, or when an app or a form does not allow pasting.

| | Paste | Type |
| --- | --- | --- |
| How it works | Puts the text on the clipboard for a moment and presses `Ctrl+V` (`⌘V` on macOS) | Enters the text as typing. On Windows it presses the real keys, one after another |
| Speed | Instant, at any length | A short sentence is quick; a long paragraph takes a few seconds |
| Works in | Nearly every app | Also in apps that block or ignore pasting |
| Your clipboard | Text you had copied is put back. A copied picture or file cannot be, so copy it again | Not touched |
| Accents and symbols | Kept exactly | On Windows, those your keyboard has no key for become the nearest plain one: `é` → `e`, `—` → `-` |
| "New line" | A line break inside the text | The Enter key, which sends the message in many chat apps |

While Sayso types, leave the cursor where it is. If you go to another window on Windows, it stops, so that the rest
does not end up there. Open Sayso to copy what is missing, or go back and
[write it again](#cancel-or-write-it-again).

Only **Paste** is ready from the start. To add **Type**, open **Settings**, click **Set** on the Type card and press
the keys you want, or a mouse button on Windows.

### As spoken or rewritten?

**Paste** and **Type** write what you said. The two **+ rewrite** shortcuts send the text to a language model first,
which fixes typos and removes false starts. For example:

> **You say:** so um i was thinking we could maybe meet on on thursday instead if thats ok with every one
>
> **It writes something like:** Could we meet on Thursday instead, if that works for everyone?

That takes a moment longer and needs your own OpenRouter key. You can also have it written as an email, a chat message
or notes. See [Rewrite with a language model](#rewrite-with-a-language-model).

### Hold or press?

Each shortcut has its own choice:

- **Hold to talk:** hold it, speak, let go. Best for a sentence or two.
- **Press on/off:** press once to start and again to stop. Best for longer dictation.

You do not have to wait for the text before you speak again. Sayso writes everything in the order you said it, and the
indicator shows how much is still to come.

### Cancel, or write it again

Two more shortcuts are there if you want them. Set them under **Settings**:

- **Cancel** throws away what you are saying. If you have already finished, it stops everything that is not written yet.
  Words that are already at the cursor stay there.
- **Write the last one again** puts your last dictation at the cursor once more, for when the cursor was in the wrong
  place.

## Features

- **Four global shortcuts.** Paste your words or type them key by key, as spoken or tidied by a language model. Set
  only the ones you want. Each has its own keys, or a spare mouse button on Windows, and its own choice between holding
  to talk and pressing to start and stop.
- **Text lands at the cursor.** [Pasted in one go or typed key by key](#paste-or-type), or just copied.
- **Keep talking.** Start the next dictation while the last one is still being written. Change your mind and cancel it,
  or have the last one written again.
- **Write as you speak.** Optionally, each sentence is typed as soon as you pause, while you keep talking, instead of
  everything arriving at the end.
- **Choose your model.** Ten speech models in a dropdown; picking one downloads it from Hugging Face with progress,
  cancel and resume. Switch whenever you like.
- **Cloud models, if you want them.** Seven of the most accurate transcription models on OpenRouter, with your own
  key, and a running total of what they cost by session, day, week and month.
- **Rewriting.** Optional shortcuts that dictate and then have a language model tidy the result —
  typos, false starts, clumsy phrasing — using your own [OpenRouter](https://openrouter.ai) key and any model there.
- **Computer audio.** An optional shortcut that writes down what you hear through your speakers or
  headphones — the other side of a call, a video, a podcast — at the cursor, as it is said.
- **Dictionary.** Fix names and jargon the model gets wrong, or define spoken shortcuts ("my address") that expand
  into longer text. Fix a word straight from History, and share the list as a file that any spreadsheet can open.
- **Spoken line breaks.** Pause and say "new line" or "new paragraph". In the middle of a sentence, as in "a new line
  of products", the words are simply written.
- **Filler removal.** Optionally drop "um" and "uh".
- **No lost words.** If your text cannot be written where the cursor is, or the cloud cannot be reached, Sayso keeps
  it: open the window to copy the text or try the recording again.
- **History.** The last 300 dictations, searchable, stored locally. Can be turned off.
- **Listening indicator.** A small pill at the bottom of the screen shows your voice level and when text is being
  written, and if you like, your words as you say them. It never takes keyboard focus.
- **Long recordings.** Dictate for up to 15 minutes at a time, or 4 hours when writing as you speak or capturing
  computer audio. At the limit Sayso writes what it has and says so.
- **Fast, and stays fast.** Recognition typically takes a fraction of a second, and Sayso asks the system to keep
  it that way while other programs are busy. See [Performance](#performance).
- **Lives in the tray**, optionally starting at login, and tells you when an update is ready.

## Transcripts

Open **Transcripts** and choose a recording: an interview, a lecture, a voice memo, or a video. Sayso writes down what is
said, with the time of each phrase, and you can watch the lines appear. It uses the model you chose under **Speech
models**; with Parakeet Ultra, an hour of speech takes a few minutes on a recent computer.

- Keep dictating meanwhile. What you say goes first, and the file waits.
- **Copy the text**, **Save with times**, or **Save as subtitles** (`.srt`), which video players and editors can open.
- MP3, M4A, WAV, FLAC, OGG, MP4, MOV, MKV and WebM files work. Opus sound, which many voice messages use, does not yet.
- Transcripts stay on this computer until you delete them, also when history is turned off.
- With a cloud model everything that is said is sent and billed; the page says so before you start.

### Both sides of a call

**Write down a call…** listens to your microphone and to everything the computer plays, and writes both down with a
name: **You** and **Others**. It works with any calling app, in the browser too. The tray menu can start and end it as
well, and the tray icon says so while it listens.

- **Tell the others first.** In many places the law says so. Sayso asks you every time before it starts.
- **Wear headphones if you can.** Without them the microphone also hears the others. Sayso leaves out what it
  recognizes as an echo, but a few words may slip through.
- Everybody else is **Others**: Sayso does not tell them apart. Music and videos you play are written down too.
- If you unplug a headset, Sayso goes on with the default microphone.
- **End** stops listening at once. The last sentences are still written down; **Stop** leaves them out.
- A call can be four hours long. Only the words are kept, never the sound.
- It needs the same as [computer audio](#settings): Windows, macOS 14.6 or newer, or Linux with a "Monitor" input.

## Speech models

| Model | Languages | Download | Good for |
| --- | --- | --- | --- |
| [Parakeet Ultra](https://huggingface.co/moondream/parakeet-ultra) | 25 European languages | 672 MB | Best all-round choice: fast and accurate |
| [Cohere Transcribe](https://huggingface.co/CohereLabs/cohere-transcribe-03-2026) | 14 languages | 2.9 GB | Highest accuracy |
| [Qwen3-ASR 0.6B](https://huggingface.co/Qwen/Qwen3-ASR-0.6B) | 30 languages and 22 Chinese dialects | 989 MB | Wide language coverage, mixed-language speech |
| [Parakeet TDT 0.6B v3](https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3) | 25 European languages | 671 MB | The original that Ultra is built on |
| [Whisper Large v3 Turbo](https://huggingface.co/openai/whisper-large-v3-turbo) | About 100 | 1.04 GB | Widest language coverage |
| [Distil-Whisper Large v3.5](https://huggingface.co/distil-whisper/distil-large-v3.5) | English | 984 MB | Whisper-level English, faster |
| [Whisper Small](https://huggingface.co/openai/whisper-small) | About 100 | 375 MB | Older or low-memory machines |
| [Canary 180M Flash](https://huggingface.co/nvidia/canary-180m-flash) | English, Spanish, German, French | 207 MB | Smallest download, second most accurate |
| [SenseVoice Small](https://huggingface.co/FunAudioLLM/SenseVoiceSmall) | Chinese, Cantonese, English, Japanese, Korean | 240 MB | East Asian languages, very fast |
| [Moonshine Base](https://huggingface.co/UsefulSensors/moonshine-base) | English | 287 MB | Near-instant short phrases |

![The speech models screen, with the model dropdown and download list](images/models.png)

Models run through [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx) using 8-bit quantized ONNX exports. Each
model has its own license; check its model card before commercial use.

### Cloud models

With an OpenRouter key (the one Rewrite uses), you can pick a model that runs in the cloud instead. These are the
most accurate transcription models on OpenRouter, by word error rate on the
[Artificial Analysis leaderboard](https://artificialanalysis.ai/speech-to-text/non-streaming):

| Model | Maker | Words wrong | About, per hour of speech |
| --- | --- | --- | --- |
| MAI-Transcribe 2.5 | Microsoft | 1.95% | $0.10 |
| Voxtral Small Transcribe 3 | Mistral | 2.09% | $0.24 |
| Scribe v2 | ElevenLabs | 2.18% | $0.22 |
| Voxtral Mini Transcribe 3 | Mistral | 2.22% | $0.21 |
| Grok STT 2.0 | xAI | 2.29% | $0.10 |
| Gemini 3.5 Transcribe | Google | 2.60% | $0.30 |
| GPT Transcribe | OpenAI | 3.31% | $0.27 |

- The recording is sent to OpenRouter, and on to the model's maker, each time you dictate. Nothing else changes:
  the shortcuts, the dictionary and writing as you speak all work the same.
- Words from your dictionary are passed along as hints, so names and jargon come out right more often.
- Every request is billed to your OpenRouter account. Sayso adds up the cost OpenRouter reports for each one and
  shows it for this session, today, this week and this month, under Speech models and on the Dictate screen. It can
  also show what the whole account has spent, in every app that uses the key.
- If the cloud cannot be reached, or the key is refused, a model on this computer writes your words instead, if you
  have downloaded one, and Sayso tells you why.

![Cloud models with their accuracy and price, and what they have cost so far](images/cloud.png)

## Performance

Every model was scored on the same 300 recordings of deliberately difficult English speech (42 minutes, 7,019
words, from LibriSpeech test-other), on a 16-core desktop CPU (Intel i7-13700F) with no GPU involved.

| Model | Word error rate | Speed | A 7-second dictation takes |
| --- | --- | --- | --- |
| Cohere Transcribe | 3.1% | 9× real time | about 0.75 s |
| Canary 180M Flash | 4.0% | 15× | about 0.5 s |
| Parakeet Ultra | 4.5% | 22× | about 0.3 s |
| Parakeet TDT 0.6B v3 | 4.9% | 22× | about 0.3 s |
| Whisper Large v3 Turbo | 4.9% | 5× | about 1.5 s |
| Qwen3-ASR 0.6B | 5.4% | 6× | about 1.1 s |
| SenseVoice Small | 7.4% | 57× | about 0.1 s |
| Whisper Small | 7.5% | 5× | about 1.5 s |
| Moonshine Base | 7.7% | 38× | about 0.2 s |

Word error rate is the share of words a model got wrong; lower is better. Models within about half a point of
each other are not reliably different on a set this size, and the set is English audiobook speech, so it says
nothing about other languages, where Whisper, Qwen3-ASR and SenseVoice have the widest reach.

Two settings matter for speed:

- **Priority.** The speech engine is a background process, and Windows slows those down. Sayso opts out. On the
  same machine, Parakeet went from 5× to 24× real time with that one change.
- **Threads.** Up to six, never more than the machine's physical cores. More than eight made every model slower.

GPU acceleration was tested and gave no gain with these models, so Sayso runs on the CPU.

To measure your own machine, build from source and run:

```bash
core/target/release/sayso-core bench --data-dir <your Sayso data folder> --wav speech.wav
```

Add `--eval <folder>` to score accuracy on your own recordings: the folder holds pairs of files, `name.wav` and
`name.txt` with the correct words.

## Rewrite with a language model

Turn this on under **Rewrite**. Your regular shortcuts keep writing exactly what you said. The rewrite shortcuts
transcribe on your computer and then send the **text** to OpenRouter to be cleaned up before it is written: one pastes
it (`Ctrl+Shift+Alt+Space` by default, `⌥⇧ Space` on macOS), the other types it key by key (not set at first).

- You bring your own OpenRouter API key. It is stored encrypted by your operating system and is billed to your account.
- Pick any OpenRouter model and edit the instructions it follows ("use British spelling", "keep it casual").
- **Style** decides what the result looks like: as you said it, an email, a chat message, or notes with one point per
  line. New lines are added only when the text is pasted or copied. When it is typed, a new line is the Enter key, which
  sends the message in many apps, so email and notes stay in one paragraph there.
- Only the transcribed text is sent, only when you use a rewrite shortcut. Audio is sent only if you also pick a
  cloud speech model.
- If the rewrite fails, your words are written as spoken, so nothing is lost.

![The Rewrite screen: API key, shortcuts, model and instructions](images/rewrite.png)

## Settings

Besides the [four shortcuts](#paste-type-and-rewrite), you can choose whether text is written after you finish or as
you speak, pick a microphone, and have Sayso start when you log in.

![More settings: computer audio, microphone, output and the listening indicator](images/settings.png)

**Test the microphone** listens for four seconds and tells you whether you are too quiet, too loud or just right.

**Show words while you speak** puts what Sayso has understood so far into the indicator. The words can still change:
what gets written is worked out once you stop, as always. It is off at first, because it keeps the processor busier. It
needs a speech model on this computer that is quick enough, such as Parakeet Ultra; a slower one says so and stops.
Cloud models never do this, since it would send and bill your recording many times over.

**Deliver text by** changes what the two Paste shortcuts and computer audio do: paste, insert the text as typed
characters, or only copy it so you can paste it yourself. The two Type shortcuts always type.

A shortcut can be any key held with Ctrl, Alt or Win, or a key nobody types with on its own: F1 to F24, Pause, Insert,
or a media key. On Windows it can also be the wheel button or a side button of the mouse.

**Programmable keypads** work when each key is set to send something Sayso can tell apart from typing. F13 to F24 are
ideal, because no ordinary keyboard has them. Out of the box many keypads send plain letters, which Sayso refuses,
since that letter would stop working on your main keyboard too. Change them in the software that came with the keypad.
A keypad with four keys fits well: one for each way to dictate.

**Computer audio** (off by default, `Ctrl+Shift+Alt+H`) transcribes what your default sound output is playing
rather than the microphone, so on a call it writes the other people, not you. It works on Windows, and on Linux
when the sound system exposes a "Monitor" input, and on macOS 14.6 and newer. Tell people before you
transcribe a conversation with them; in many places the law requires it.

While writing as you speak, shortcuts made of keys always use press-to-start and press-to-stop. Text is typed while you
are still talking, and held keys would turn that typing into other shortcuts. A mouse button can still be held, and
the rewrite shortcuts are not affected because they write at the end.

## Privacy and security

- **Audio stays on your computer** unless you pick a cloud speech model. It is held in memory for the length of a
  dictation and never written to disk. With a cloud model, each recording is sent to OpenRouter to be transcribed.
  A recording that could not be transcribed stays in memory until you try it again, throw it away or quit.
- **The network is used for four things only:** downloading models from Hugging Face, checking GitHub for
  updates, and, only if you choose to, sending the transcribed text to OpenRouter for a rewrite or the recording
  to OpenRouter for a cloud model.
- **Downloads are verified.** Every model file is pinned to an exact revision and checked against a SHA-256
  checksum before it is used.
- **Your OpenRouter key is encrypted** by the operating system's credential store. The interface can set or remove
  it but cannot read it back.
- **Rewrite replies are not trusted.** Before a reply is written at your cursor, control characters are removed, it
  may not add line breaks you did not dictate, and a reply far longer than what you said is discarded.
- **Dictations are kept out of clipboard history** and cloud clipboard sync.
- **The log file holds errors only**, never what you dictate, and stays on your computer. Settings shows where it is.
- **What you type stays yours.** To hear your shortcuts in front of every program, Sayso checks each key press on
  Windows against them. It does not keep or send any of it.
- **The interface is locked down.** It runs sandboxed, cannot navigate away from the app, and can call only a fixed
  list of engine functions; it cannot start a recording by itself.

Report vulnerabilities privately; see [SECURITY.md](../SECURITY.md).

## Install

Download the installer for your system from the
[Releases page](https://github.com/gustavorubim/sayso/releases). GitHub shows only the first ten files; click
**Show all assets** to see the rest.

| System | File |
| --- | --- |
| Windows | `Sayso-…-windows-x64-setup.exe` |
| macOS (Apple silicon) | `Sayso-…-mac-arm64.dmg` |
| Linux | `Sayso-…-linux-x86_64.AppImage` or `Sayso-…-linux-amd64.deb` |

Then open the app, pick a model under **Speech models**, and hold the shortcut (`Ctrl+Shift+Space` on Windows and
Linux, `⌥ Space` on macOS).

Installing a newer version over an existing one replaces it and keeps your models, settings and history.

**Beta versions** appear on the Releases page marked "Pre-release". They are for trying changes early and are not
offered through the app's own updater unless you are already running a beta.

### Platform notes

- **Installers are not code-signed yet.** Windows SmartScreen will ask you to confirm ("More info" → "Run anyway").
- **Opening it on macOS the first time.** macOS says it could not verify the app. Click **Done**, open
  **System Settings → Privacy & Security**, scroll to the message about Sayso and click **Open Anyway**. You only
  do this once per version.
- **If macOS says "Sayso is damaged and can't be opened".** The app is not damaged. macOS marks everything a
  browser downloads, and it refuses marked apps that Apple has not notarized; Sayso is not notarized yet. Drag
  Sayso to Applications, then run this in Terminal and open it again:

  ```bash
  xattr -cr /Applications/Sayso.app
  ```

  That removes the download mark from Sayso only. Versions 0.4.0 and older always need it, because they were
  published without a valid signature. Newer versions are signed, but some Macs still show this message.
- **macOS** asks for two permissions: Microphone (to hear you) and Accessibility (to paste into other apps). The first
  time you use computer audio or write down a call, it also asks to record the sound of other apps.
- **Linux** needs an X11 session. Global shortcuts and simulated paste are not available on Wayland yet.
- **Updates.** Windows and Linux AppImage builds download new versions themselves and offer **Restart to update**.
  On macOS and with the `.deb`, the app tells you a new version is out and links to the download.
- **Coming from "Shortcut to Text"?** Sayso is the same app under a new name. It moves your models and settings over
  the first time it starts. Uninstall the old app yourself; the Sayso installer does not remove it.

## Build from source

You need [Node.js](https://nodejs.org) 22 or newer and [Rust](https://rustup.rs) (stable).

```bash
git clone https://github.com/gustavorubim/sayso.git
cd sayso
npm install
npm run dev
```

`npm run dev` compiles the Rust core, then starts the app with hot reload for the interface. It uses its own data
folder, so it can run next to an installed copy.

Linux also needs: `sudo apt install pkg-config libasound2-dev libx11-dev libxi-dev libxtst-dev libxdo-dev`.

To build an installer for the system you are on: `npm run dist` (output in `dist/`).

Before opening a pull request, run what CI runs:

```bash
npm run check
```

```bash
npm run core:test
```

More in [CONTRIBUTING.md](../CONTRIBUTING.md) and [docs/ARCHITECTURE.md](ARCHITECTURE.md).

## How it is built

- **`core/`** — a Rust program that owns everything time-critical: the global shortcuts, microphone capture, speech
  recognition, model downloads, pasting, and the optional rewrite request.
- **`src/`** — an Electron app (TypeScript and React) for the settings window, tray icon, and listening indicator.

The two talk over a small JSON protocol, so the core can be reused by other front ends later.

### How changes are checked

- **Every pull request:**
  - formatting, lint and unit tests for both halves: the engine's protocol, settings, model catalog and text
    handling, and every screen of the interface against a simulated engine;
  - **audio tests:** real recordings through real speech models, checking accuracy, very short and very long
    recordings, other sample rates, silence, and writing as you speak. These exist because of 0.4.0, where a
    one-line tuning change made Whisper repeat itself while every other test passed;
  - the macOS-only parts of the engine are linted, even when no Mac is free to run them;
  - a packaged-app test that builds the real app, starts it, opens every screen, has it transcribe a recording,
    kills its engine to see it come back, and floods the engine with requests;
- **Pushes to main, manual CI runs and releases:** macOS checks in addition to Linux and Windows, and stress tests for what goes wrong: requests from many threads at once, malformed requests, the app being killed while it saves, and downloads that are cut off, corrupted or oversized. Full stress tests include hundreds of dictations in a row with
  memory watched for leaks, switching models back and forth, a ten-minute recording, and audio no microphone
  should produce.
- **Every release:** all of that on Windows, macOS and Linux. The installers are built once and the app from
  that same build is what gets tested, so what is published is what passed. A release can also be rehearsed
  end to end without publishing anything.
- **Every week:** an audit of the dependencies against known vulnerabilities.

## Roadmap

Shipped so far: dictation at the cursor, ten downloadable models, writing as you speak, the rewrite shortcut,
computer-audio transcription, in-app update notices, and the performance and security work described above.

Next, roughly in order:

- **Signed installers** for Windows and macOS, which removes the install warnings and enables self-update on macOS
- **Word-by-word text** with streaming models, not only at pauses
- **Rewriting with a local language model**, with no network at all
- **Per-app settings**, such as a different model or rewrite style in your code editor
- **Wayland support** on Linux
- **A transcript window** as an alternative to typing at the cursor for long recordings

Considered and set aside: GPU acceleration. It works, but gave no speed-up with the 8-bit models Sayso uses; it
would need full-precision models several times the size. It may return if there is demand.

## License

[MIT](../LICENSE). Speech models are licensed separately by their authors. Audio files are read with
[Symphonia](https://github.com/pdeljanov/Symphonia), used unchanged under the Mozilla Public License 2.0.
