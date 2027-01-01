# Sona

A compact Windows app for **offline Russian dictation and audio transcription**. Hold a shortcut to type at the cursor or drop a recording onto the panel. Both engines run locally on the CPU.

[![Windows x64](https://img.shields.io/badge/Windows-x64-0078D4)](#installation) [![Rust](https://img.shields.io/badge/Rust-1.92-222222?logo=rust)](https://www.rust-lang.org/) [![Tauri 2](https://img.shields.io/badge/Tauri-2-24C8DB?logo=tauri&logoColor=white)](https://tauri.app/) [![FFmpeg](https://img.shields.io/badge/FFmpeg-007c32?logo=ffmpeg&logoColor=white)](https://ffmpeg.org/download.html#build-windows)

<p align="center"><img src="docs/screenshots/models.png" width="408" alt="Sona with TinyASR selected and GigaAM v4 available to download"></p>

## Installation

1. Download [Sona for Windows x64](https://github.com/fresh-milkshake/sona/releases/latest/download/Sona-Windows-x64.zip), extract the folder and run `Sona.exe`. Requires an x86-64-v3 CPU and WebView2. For files, install FFmpeg and FFprobe on your PATH.
2. Open the model menu and download **TinyASR** (39 MiB) for dictation or **GigaAM v4** (241 MiB) for longer speech. Install, switch or remove either model from the same menu.
3. Hold **Ctrl + Alt + Space** to dictate. Release to insert the text. Use **Ctrl + O** to open a file and **Ctrl + S** to save the transcript.

[Model downloads](https://github.com/fresh-milkshake/sona/releases/tag/models-v1) use HTTPS and are verified with SHA-256. Public downloads require no sign-in. While the repository is private, allow Sona to use your Git Credential Manager login or set `SONA_GITHUB_TOKEN` with read access to repository contents.

[User guide (RU)](README.txt) · [Build and tests (RU)](BUILD.txt) · [Third-party notices](assets/licenses)
