# Распознавание коротких записей с TinyASR

Самостоятельная утилита принимает WAV через стандартный ввод. Выводит распознанную фразу в UTF-8. Нет сети, доступа к микрофону, записи звука на диск и чтения ключей Мики. Формат записи — стандартный заголовок PCM из 44 байтов, моно, 16 бит, 16 кГц, до 50 секунд. Аргумент языка — `ru`, `en` или `uk`.

Утилита и её сборочные файлы распространяются на условиях GPL-3.0-or-later. Библиотека, языковой пакет и Silero VAD взяты без изменений из [TinyASR 8bdecc4](https://github.com/dkaraush/tinyasr/tree/8bdecc4d2bdd3eb53f3c7961372f8b102ea86dd0). В комплект включены лицензия, дополнительное разрешение авторов и исходники. Описание обучения и модели см. в [карточке Telegram](https://huggingface.co/TelegramMessenger/TinyASR). Исходный код остального приложения использует собственную лицензию.

## Повторная сборка

Нужны Python 3.10+ и Rust 1.101. В папке `source` распакованного комплекта достаточно команды `python build.py upstream ../rebuilt`. Скрипт использует исходники в `upstream` и обе модели уровнем выше. Интернет не требуется. Для собственной модификации библиотеки пересчитайте ожидаемую сумму дерева исходников в скрипте. Проверка нужна для воспроизводимой сборки официальной версии.

Для первой сборки из репозитория выполните следующие команды. Новая папка в `target` не попадёт в историю Git. Пример для PowerShell из корня проекта.

```powershell
git -c core.autocrlf=false clone --filter=blob:none --no-checkout https://github.com/dkaraush/tinyasr.git target/tinyasr-src
git -C target/tinyasr-src config core.autocrlf false
git -C target/tinyasr-src sparse-checkout set --no-cone /Cargo.toml /README.md /LICENSE /LICENSE-EXCEPTION.md /src/ /models/en-ru-uk.tzf.gz /models/silero_vad.onnx.gz
git -C target/tinyasr-src checkout --detach 8bdecc4d2bdd3eb53f3c7961372f8b102ea86dd0
python dev/tinyasr/build.py target/tinyasr-src target/tinyasr
python dev/tinyasr/test_engine.py target/tinyasr/tinyasr.exe frontend/src/assets/voice/mika-intro.mp3
```

Для последней проверки нужен FFmpeg в PATH или полный путь к нему в переменной `FFMPEG`. Проверка выполняется локально на согласованном примере. Утилита работает из своей папки. Перемещайте папку целиком.

Перед сборкой Мики запишите SHA-256 файла `target/tinyasr/tinyasr.exe` в переменную окружения `MIKA_TINYASR_SHA256`. В PowerShell это `$env:MIKA_TINYASR_SHA256 = (Get-FileHash target/tinyasr/tinyasr.exe).Hash.ToLowerInvariant()`. Передайте Tauri параметр `--config tauri.tinyasr.conf.json` из `crates/mika-gui`, а скрипту `dev/package_windows.py` из корня проекта — `--tinyasr target/tinyasr`. Эти шаги и проверку обеих копий выполняет задание `candidate` в GitHub Actions. Декодер для тестового MP3 в поставку не входит.
