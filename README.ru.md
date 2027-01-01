<p align="left"><img src="icons/icon.png" width="64" alt="Sona"></p>

# Sona

[English](README.md) · **Русский**

Диктовка и расшифровка речи для Windows. Зажмите **Ctrl + Alt + Пробел**, надиктуйте текст и отпустите клавиши. Sona вставит текст на месте курсора. Распознавание работает на процессоре, аудио остаётся на компьютере.

**[Скачать для Windows x64 →](https://github.com/fresh-milkshake/sona/releases/latest/download/Sona-Windows-x64.zip)**

![Tauri](https://img.shields.io/badge/Tauri-2-24C8D8?style=for-the-badge&logo=tauri&logoColor=white)
![Rust](https://img.shields.io/badge/Rust-000000?style=for-the-badge&logo=rust&logoColor=white)
![ONNX Runtime](https://img.shields.io/badge/ONNX_Runtime-594DD4?style=for-the-badge&logo=onnx&logoColor=white)
![FFmpeg](https://img.shields.io/badge/FFmpeg-007808?style=for-the-badge&logo=ffmpeg&logoColor=white)

| Диктовка | Расшифровка файла |
|:---:|:---:|
| <img src="docs/screenshots/panel.png" width="370" alt="Диктовка"> | <img src="docs/screenshots/transcription.png" width="370" alt="Расшифровка файла"> |

## Возможности

- Диктуйте в активное поле без переключения окон. При вставке текста Sona сохраняет содержимое буфера обмена.
- Перетащите запись на панель, отредактируйте расшифровку и сохраните её в TXT.
- Исправляйте имена и названия в редакторе. Sona запоминает правки, а в настройках их можно посмотреть и удалить.
- Скачивайте, переключайте и удаляйте модели в [одном меню](docs/screenshots/models.png). **TinyASR** (39 МиБ) включает английский, русский и украинский. **GigaAM v4** (241 МиБ) распознаёт английский и русский.

## Установка

1. Распакуйте [архив](https://github.com/fresh-milkshake/sona/releases/latest/download/Sona-Windows-x64.zip) и запустите `Sona.exe`. Оставьте папку `assets` рядом с приложением.
2. Нажмите **Выбрать модель** и скачайте нужную модель. Аккаунт GitHub не требуется. После установки можно работать без интернета.
3. Для расшифровки файлов добавьте [FFmpeg и FFprobe](https://ffmpeg.org/download.html#build-windows) в `PATH`. Для диктовки с микрофона они не нужны.

Нажмите [код языка](docs/screenshots/speech.png) рядом с моделью и начните вводить название или код. Английский и русский всегда сверху. В TinyASR дополнительные пакеты доступны через **Ещё языки**. GigaAM учитывает выбор в спорных местах и продолжает узнавать слова на обоих языках. Sona запоминает выбор для каждой модели. Язык интерфейса меняется отдельно в разделе **Настройки → Sona**.

Для запуска нужны процессор с поддержкой x86-64-v3 и [WebView2](https://developer.microsoft.com/microsoft-edge/webview2/).

## Обновления

При запуске и каждые 12 часов Sona проверяет [новые релизы на GitHub](https://github.com/fresh-milkshake/sona/releases/latest). Точка на шестерёнке означает, что доступна новая стабильная версия. В разделе **Настройки → Sona** можно установить её, проверить обновления вручную или отключить автопроверку. Перед заменой файлов Sona проверит подпись архива. Сохраните текст перед перезапуском.

## Горячие клавиши

| Сочетание | Действие |
|---|---|
| `Ctrl + Alt + Пробел` | Удерживать для диктовки, отпустить для вставки |
| `Ctrl + Shift + P` | Приостановить или продолжить запись |
| `Ctrl + Shift + M` | Переключить мини-панель во время записи |
| `Ctrl + O` / `Ctrl + S` | Открыть аудио / сохранить текст |

Сочетания можно изменить в разделе **Настройки → Клавиши**. Левый клик по значку в трее открывает панель, правый — [меню у значка](docs/screenshots/tray.png).

[Руководство](README.txt) · [Сборка и тесты](BUILD.txt) · [Лицензии компонентов](assets/licenses)
