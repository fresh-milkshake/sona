<p align="left"><img src="icons/icon.png" width="64" alt="Sona"></p>

# Sona

**English** · [Русский](README.ru.md)

Offline dictation and audio transcription for Windows. Hold **Ctrl + Alt + Space** to speak, then release to type at the cursor. Sona runs on the CPU and keeps your audio on your computer.

**[Download for Windows x64 →](https://github.com/fresh-milkshake/sona/releases/latest/download/Sona-Windows-x64.zip)**

![Tauri](https://img.shields.io/badge/Tauri-2-24C8D8?style=for-the-badge&logo=tauri&logoColor=white)
![Rust](https://img.shields.io/badge/Rust-000000?style=for-the-badge&logo=rust&logoColor=white)
![ONNX Runtime](https://img.shields.io/badge/ONNX_Runtime-594DD4?style=for-the-badge&logo=onnx&logoColor=white)
![FFmpeg](https://img.shields.io/badge/FFmpeg-007808?style=for-the-badge&logo=ffmpeg&logoColor=white)

| Dictation | File transcription |
|:---:|:---:|
| <img src="docs/screenshots/panel-en.png" width="370" alt="Dictation"> | <img src="docs/screenshots/transcription-en.png" width="370" alt="File transcription"> |

## Features

- Dictate into the active text field without switching windows or replacing the clipboard.
- Drop a recording onto the panel, edit the transcript and save it as a TXT file.
- Teach Sona how to spell names by correcting them in the editor. Review or forget saved corrections in settings.
- Install, switch or remove models from the [model menu](docs/screenshots/models-en.png). **TinyASR** (39 MiB) includes English, Russian and Ukrainian. **GigaAM v4** (241 MiB) recognises English and Russian.

## Installation

1. Extract the [ZIP archive](https://github.com/fresh-milkshake/sona/releases/latest/download/Sona-Windows-x64.zip) and run `Sona.exe`. Keep the `assets` folder next to it.
2. Click **Choose a model** and download a model. No GitHub account is required. Once installed, recognition works offline.
3. For audio files, add [FFmpeg and FFprobe](https://ffmpeg.org/download.html#build-windows) to your `PATH`. Microphone dictation works without them.

Click the [language code](docs/screenshots/speech-en.png) next to the model to search by name or code. English and Russian stay at the top. TinyASR offers optional downloads under **More languages**. GigaAM uses the selected language to resolve close calls and can still recognise both languages in the same recording. Sona remembers your choice per model. The interface language is separate under **Settings → Sona**.

The Windows build requires an x86-64-v3 CPU and [WebView2](https://developer.microsoft.com/microsoft-edge/webview2/).

## Updates

Sona checks [GitHub Releases](https://github.com/fresh-milkshake/sona/releases/latest) at startup and every 12 hours. A dot on the settings icon marks a new stable version. Open **Settings → Sona** to install it, check manually or turn automatic checks off. Sona verifies the archive signature before replacing files and restarting. Save your transcript first.

## Shortcuts

| Shortcut | Action |
|---|---|
| `Ctrl + Alt + Space` | Hold to dictate, release to insert |
| `Ctrl + Shift + P` | Pause or resume recording |
| `Ctrl + Shift + M` | Toggle the mini panel while recording |
| `Ctrl + O` / `Ctrl + S` | Open audio / save text |

Change shortcuts under **Settings → Keys**. Left-click the tray icon to show Sona or right-click for a [quick menu](docs/screenshots/tray-en.png) beside the icon.

[User guide (RU)](README.txt) · [Build and tests (RU)](BUILD.txt) · [Third-party licenses](assets/licenses)
