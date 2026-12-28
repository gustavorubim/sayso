<p align="center"><img src="resources/icon.png" width="112" alt="Sayso icon"></p>

# Sayso

Hold a shortcut, speak, and your words appear wherever the cursor is. Sayso is a local-first speech-to-text desktop app for email, chat, documents, code editors and other apps.

**Windows · macOS (Apple silicon) · Linux (X11)**

[Download the latest release](https://github.com/gustavorubim/sayso/releases/latest) · [User guide](docs/USER_GUIDE.md) · [Changelog](CHANGELOG.md)

![The main window while dictating: the shortcut keys light up and the app is listening](docs/images/listening.png)

## Install

Download an installer for your system from [Releases](https://github.com/gustavorubim/sayso/releases).

| System | Installer |
| --- | --- |
| Windows | `Sayso-…-windows-x64-setup.exe` |
| macOS (Apple silicon) | `Sayso-…-mac-arm64.dmg` |
| Linux | `Sayso-…-linux-x86_64.AppImage` or `Sayso-…-linux-amd64.deb` |

1. Open Sayso and choose a model under **Speech models**. Local models download from Hugging Face.
2. Put your cursor into any text field.
3. Hold `Ctrl+Shift+Space` (Windows/Linux) or `⌥ Space` (macOS), speak, and release.

See [platform permissions and installation notes](docs/USER_GUIDE.md#platform-notes), including the current installer-signing limitations, before installing.

## Paste, Type and Rewrite

| Mode | As spoken | Cleaned up by a language model |
| --- | --- | --- |
| Clipboard paste | Paste | Paste + rewrite |
| Key-by-key input | Type | Type + rewrite |

Local recognition needs no account or subscription. Sayso can also use your own OpenRouter key for optional cloud transcription or rewrite. Learn when to [paste or type](docs/USER_GUIDE.md#paste-or-type) and how to [set shortcuts](docs/USER_GUIDE.md#settings).

## Features

- Choose downloadable speech models, change microphones, and dictate as you speak or at the end of a recording.
- Add custom dictionary entries, filler removal, and spoken line breaks.
- Search dictation history (stored locally and optional) and recover text if delivery fails.
- Transcribe computer audio on supported platforms.
- Turn audio and video files into transcripts with times, or into subtitles.
- Write down both sides of a call while it happens.
- Optional cloud speech and rewrite with per-session usage/cost reporting.

<p align="center"><img src="docs/images/indicator.png" width="380" alt="Listening indicator with bars following your voice"></p>

## Speech models

See the [model catalog and cloud options](docs/USER_GUIDE.md#speech-models), and the [measured CPU performance and accuracy](docs/USER_GUIDE.md#performance). Model licenses vary; check the model card before commercial use.

## Privacy and security

Audio stays on your computer with local speech models. Optional cloud speech sends recordings to OpenRouter; optional rewrite sends the transcribed text. See the [privacy and security details](docs/USER_GUIDE.md#privacy-and-security), [trusted model downloads](docs/USER_GUIDE.md#privacy-and-security) and [private vulnerability reporting instructions](SECURITY.md).

## Build from source

Install the prerequisites in the [development guide](docs/USER_GUIDE.md#build-from-source), then run:

```bash
git clone https://github.com/gustavorubim/sayso.git
cd sayso
npm ci
npm run dev
```

Before opening a pull request, run `npm run check` and `npm run core:test`. See [CONTRIBUTING.md](CONTRIBUTING.md), [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md), [architecture](docs/ARCHITECTURE.md), and [CI runs](https://github.com/gustavorubim/sayso/actions/workflows/ci.yml).

## Documentation

- [User and developer guide](docs/USER_GUIDE.md): modes, shortcuts, models, settings, platform notes, tests, and [roadmap](docs/USER_GUIDE.md#roadmap).
- [Architecture](docs/ARCHITECTURE.md): internals and protocol.
- [Changelog](CHANGELOG.md): published changes.

## License

[MIT](LICENSE). Speech models are licensed separately by their authors. Audio files are read with
[Symphonia](https://github.com/pdeljanov/Symphonia), used unchanged under the Mozilla Public License 2.0.
