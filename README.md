# Fluo 2.0.0 для Windows x64

Fluo собирает визуальные новеллы в одной библиотеке: запуск игр с диска и через Steam, учёт времени и чтения, загрузка данных и обложек из VNDB и SteamGridDB, снимки, статистика, резервные копии и встроенное масштабирование Direct3D 11 (FSR 1.0 и Anime4K).

Начиная с версии **2.0.0**, лаунчер и апскейлер полностью переписаны на **Rust** (интерфейс на Svelte + Tauri / WebView2) без зависимости от .NET Runtime. Форматы базы данных `library.db`, настроек `settings.json`, медиафайлов и резервных копий `.fluobackup` полностью совместимы с Fluo 1.7.1.

## Установка и обновление с 1.7.1

- **Установщик (`Fluo-2.0.0-Setup.exe`)** — обновляет существующую установку 1.7.1 на месте (как для текущего пользователя, так и для всех пользователей), удаляет устаревшие компоненты .NET Runtime, сохраняет вашу библиотеку в `%LOCALAPPDATA%\Fluo` и очищает старый сценарий удаления.
- **Portable (`Fluo-2.0.0-portable.zip`)** — содержит папку `Fluo/` с файлом `portable.txt`; все данные хранятся рядом с программой в `Data/`.

Требования: Windows 10 2004 (сборка 19041) или новее, x64, Microsoft Edge WebView2 Runtime.

[Все выпуски](https://github.com/rm4sk/fluo/releases) · [История переноса на Rust](docs/RUST-PORT.md) · [Сравнение совместимости с 1.7.1](docs/RUST-INTEROP.md) · [Предыдущая версия C# 1.7.1](https://github.com/rm4sk/fluo/tree/v1.7.1)

## Сборка из исходников

Понадобятся Windows x64 с WebView2, PowerShell 7.3 или новее, Rust 1.101.0 для `x86_64-pc-windows-gnu` с `rustfmt` и `clippy`, MinGW-w64 GCC (UCRT64 x64), Node 24.24.0 и pnpm 11.25.0. [Конфигурация CI](.github/workflows/rust-preview.yml) содержит точный порядок настройки.

```powershell
./build.ps1
```

Команда устанавливает зависимости по lock-файлам, прогоняет тесты интерфейса и Rust, собирает `Fluo.exe` и `Fluo.Upscaler.exe` и упаковывает проверенный `Fluo-2.0.0-portable.zip`. Чтобы также собрать установщик `Fluo-2.0.0-Setup.exe`, передайте путь к `ISCC.exe` из Inno Setup 6 через `-Iscc`:

```powershell
./build.ps1 -Iscc "C:\Path\To\ISCC.exe"
```

Для разработки без упаковки используйте `./build-preview.ps1`. Для экспорта чистых исходников из Git — `./scripts/Export-PreviewSource.ps1`.

## Устройство проекта

| Каталог | Назначение |
| --- | --- |
| `crates/desktop` и `ui` | Окно лаунчера, интеграции с Windows, интерфейс и команды Tauri |
| `crates/fluo-core` | SQLite, настройки, чтение, импорт, статистика и сетевые службы |
| `crates/fluo-upscale` и `crates/fluo-upscaler` | [Обмен с лаунчером](docs/UPSCALER_IPC.md), захват окна и вывод Direct3D 11 |
| `installer` | Сценарии Inno Setup 6 для стабильной сборки (`Fluo.iss`) и проверок |
| `Fluo.App/Assets` и `Fluo.Upscaler/Shaders` | Шрифты, значки и исходные шейдеры |

Исходные проекты C# сохранены в истории Git на теге [v1.7.1](https://github.com/rm4sk/fluo/tree/v1.7.1). Только [сравнение с эталоном](docs/RUST-INTEROP.md) требует .NET SDK 8 и истории Git.

## Лицензии

[MIT](LICENSE) · [Google Sans](Fluo.App/Assets/Fonts/OFL.txt) · [Компоненты апскейлера](Fluo.Upscaler/THIRD_PARTY.md). Сборка формирует `NOTICES.txt` для всех поставляемых зависимостей.
