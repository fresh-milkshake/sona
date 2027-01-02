<p><img src="icons/icon.png" width="64" alt="Sona"></p>

# Sona

**English** · [Русский](README.ru.md)

Dictate into any text field or turn a recording into a text file. Once you download a model, Sona works offline and your audio stays on your PC.

**[Download for Windows x64](https://github.com/fresh-milkshake/sona/releases/latest/download/Sona-Windows-x64.zip)**

| Dictation | File transcription |
|:---:|:---:|
| <img src="docs/screenshots/panel-en.png" width="370" alt="Sona ready to record"> | <img src="docs/screenshots/transcription-en.png" width="370" alt="Transcript editor"> |

## Get started

1. Extract the entire ZIP and run `Sona.exe`. You’ll need an x86-64-v3 CPU and [WebView2](https://developer.microsoft.com/microsoft-edge/webview2/).
2. Click **[Choose a model](docs/screenshots/models-en.png)**. Download **TinyASR** (39 MiB) for English, Russian or Ukrainian. Choose **GigaAM v4** (241 MiB) for recordings that mix English and Russian.
3. Click the [language code](docs/screenshots/speech-en.png) next to the model and select the language you speak. To switch the interface to English, click the gear, select **Sona → English** and save.

## Using Sona

- **Dictate.** Click where you want the text. Hold `Ctrl + Alt + Space` while speaking and release to insert the text.
- **Transcribe a file.** Install [FFmpeg and FFprobe](https://ffmpeg.org/download.html#build-windows) and add them to `PATH`. Drag a recording onto Sona, edit the transcript and press `Ctrl + S` to save it as TXT.
- **Quit.** Right-click the [Sona icon in the system tray](docs/screenshots/tray-en.png) and choose **Quit Sona**.

# License

Sona is licensed under the [MIT License](LICENSE).
