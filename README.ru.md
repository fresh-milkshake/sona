<p><img src="icons/icon.png" width="64" alt="Sona"></p>

# Sona

[English](README.md) · **Русский**

Диктуйте текст в любом приложении или расшифровывайте аудиозаписи. После загрузки модели Sona работает без интернета. Звук остаётся на компьютере.

**[Скачать для Windows x64](https://github.com/fresh-milkshake/sona/releases/latest/download/Sona-Windows-x64.zip)**

| Диктовка | Расшифровка файла |
|:---:|:---:|
| <img src="docs/screenshots/panel.png" width="370" alt="Sona готова к записи"> | <img src="docs/screenshots/transcription.png" width="370" alt="Редактор расшифровки"> |

## Первый запуск

1. Распакуйте архив целиком и запустите `Sona.exe`. Для запуска нужны процессор с поддержкой x86-64-v3 и [WebView2](https://developer.microsoft.com/microsoft-edge/webview2/).
2. Нажмите **[Выбрать модель](docs/screenshots/models.png)**. Для русского, английского или украинского скачайте **TinyASR** (39 МиБ). Если в записи чередуются русский и английский, попробуйте **GigaAM v4** (241 МиБ).
3. Нажмите [код языка](docs/screenshots/speech.png) рядом с моделью и выберите язык речи. Язык интерфейса меняется отдельно в разделе **Настройки → Sona**.

## Как пользоваться

- **Диктовка.** Поставьте курсор в нужное поле, зажмите `Ctrl + Alt + Пробел` и говорите. Отпустите клавиши, чтобы вставить текст.
- **Расшифровка файла.** Установите [FFmpeg и FFprobe](https://ffmpeg.org/download.html#build-windows) и добавьте их в `PATH`. Перетащите запись на панель, отредактируйте текст и нажмите `Ctrl + S` для сохранения в TXT.
- **Выход.** Нажмите правой кнопкой на [значок в трее](docs/screenshots/tray.png) и выберите **Выйти из Sona**.

# License

Sona распространяется по [лицензии MIT](LICENSE).
