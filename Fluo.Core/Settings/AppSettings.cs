using Fluo.Core.Models;

namespace Fluo.Core.Settings;

public sealed class AppSettings
{
    public int SchemaVersion { get; set; } = CurrentSchema;
    public const int CurrentSchema = 2;

    // Внешний вид
    public string Language { get; set; } = "ru";         // ru / en / uk / ja
    public string Theme { get; set; } = "Dark";
    public string? ThemeAccent { get; set; }             // пользовательский акцент #RRGGBB (null — цвет темы)
    public string? ThemeAccent2 { get; set; }            // второй акцент: кнопка «Играть», индикаторы
    public string? ThemeAccentOwner { get; set; }        // тема, для которой сохранены акценты прежней версии
    public bool? AnimationsEnabled { get; set; }         // null — следовать настройке Windows до первого выбора
    public string AppFont { get; set; } = "System";      // System / GoogleSans
    public bool CompactTopNav { get; set; } = false;     // false — слова «Библиотека» / «Статистика», true — компактные кнопки-иконки
    public bool SplitFilterPanels { get; set; } = true;  // бета: разделять панель фильтров на 3 отдельные карточки
    public double CoverWidth { get; set; } = 180;          // ширина обложки в сетке
    public string ViewMode { get; set; } = "Grid";         // Grid / List
    public string SortBy { get; set; } = "Title";
    public bool SortDescending { get; set; }
    public bool BlurNsfwCovers { get; set; } = true;
    public bool ShowHiddenGames { get; set; }
    public bool HideSpoilerTags { get; set; } = true;
    public bool ShowEroTags { get; set; } = false;

    // Библиотека / сканирование
    public List<string> ScanRoots { get; set; } = new();
    public List<string> ExcludedPaths { get; set; } = new();
    public int AutoScanIntervalMinutes { get; set; } = 0;   // 0 = выкл
    public bool ScanOnStartup { get; set; } = true;
    public int ScanDepth { get; set; } = 3;
    /// <summary>Если в директориях сканирования есть папка Steam (steamapps\common) — добавлять из неё только визуальные новеллы (по данным VNDB).</summary>
    public bool SteamDetectVn { get; set; } = true;
    /// <summary>Кэш: Steam AppID, которые не нашлись в VNDB (не VN), и когда это проверено. Перепроверка раз в 30 дней.</summary>
    public Dictionary<int, DateTime> SteamNonVnChecked { get; set; } = new();
    /// <summary>Кэш: Steam AppID → id VN в VNDB (игра — визуальная новелла).</summary>
    public Dictionary<int, string> SteamVnCache { get; set; } = new();
    /// <summary>Игры Steam (не VN), которые пользователь решил оставить в библиотеке — не предлагать убрать снова.</summary>
    public List<long> SteamNonVnKept { get; set; } = new();
    /// <summary>Видимость категорий боковой панели: нет ключа — автоматически (пустые скрыты), true — всегда показывать, false — скрыть.</summary>
    public Dictionary<string, bool> SidebarCategoryVisibility { get; set; } = new();

    // VNDB
    public bool VndbAutoIdentify { get; set; } = true;
    public bool VndbAutoLink { get; set; } = true;
    public double VndbAutoLinkThreshold { get; set; } = 0.92;
    public bool VndbAutoRefresh { get; set; } = true;
    public int VndbRefreshDays { get; set; } = 30;
    public bool VndbUseScreenshotAsBanner { get; set; } = true;
    public string VndbTitleLanguage { get; set; } = "romaji"; // romaji / original / en

    // Перевод описаний
    public bool TranslateEnabled { get; set; } = false;
    public string TranslateService { get; set; } = "google";   // google / mymemory / lingva
    public string TranslateTarget { get; set; } = "ru";
    public bool TranslateAuto { get; set; } = false;           // переводить сразу при открытии страницы
    public string LingvaInstance { get; set; } = "https://lingva.ml";

    // Аккаунт VNDB (токен хранится отдельно, в зашифрованном файле)
    public string? VndbUserId { get; set; }
    public string? VndbUsername { get; set; }
    public List<string> VndbPermissions { get; set; } = new();
    public DateTime? VndbConnectedUtc { get; set; }
    public DateTime? VndbTokenCheckedUtc { get; set; }
    public bool VndbTokenInvalid { get; set; }
    public DateTime? VndbLastSyncUtc { get; set; }
    public DateTime? VndbLastCheckUtc { get; set; }
    public bool VndbInitialSyncDone { get; set; }
    public bool VndbSyncEnabled { get; set; } = true;          // автоматическая синхронизация
    public bool VndbSyncStatus { get; set; } = true;
    public bool VndbSyncVote { get; set; } = true;
    public bool VndbSyncNotes { get; set; } = true;
    public bool VndbSyncOnStartup { get; set; } = true;
    public bool VndbSyncOnExit { get; set; } = true;
    public int VndbCheckIntervalMinutes { get; set; } = 30;    // 0 = не проверять периодически
    public bool VndbPlaytimeInNotes { get; set; } = false;     // «Добавлять игровое время в Notes VNDB»
    public bool VndbPlaytimeConsent { get; set; } = false;

    // Запуск игр
    public bool MinimizeLauncherOnPlay { get; set; } = true;
    public bool RestoreLauncherOnExit { get; set; } = true;
    public bool SetPlayingStatusOnFirstLaunch { get; set; } = true;
    public bool ConfirmForceKill { get; set; } = true;
    // Эмуляция локали (японская / русская): пути к программам (пусто — поиск установленной программы в системе)
    public string? LocaleEmulatorPath { get; set; }   // LEProc.exe или его папка
    public string? LocaleRemulatorPath { get; set; }  // LRProc.exe или его папка
    public string? NtleasPath { get; set; }           // ntleas.exe или папка с x86 / x64
    public string? NtleasArgs { get; set; }           // для японской локали; null — "C932" "L1041" "FMS PGothic" "P4"
    public string? NtleasArgsRu { get; set; }         // для русской локали; null — "C1251" "L1049"

    // Обновления (GitHub Releases)
    public bool CheckUpdatesOnStartup { get; set; } = true;
    /// <summary>Скачивать новую версию в фоне и устанавливать её при закрытии Fluo.</summary>
    public bool AutoInstallUpdates { get; set; }
    public DateTime? LastUpdateCheckUtc { get; set; }
    public string? SkippedUpdateVersion { get; set; }

    // Учёт времени и встроенное отслеживание чтения (аналог ExStatic)
    public string PlaytimeTrackingMode { get; set; } = "Classic"; // Classic / Reading
    public bool CountOnlyWhenForeground { get; set; } = true;
    public int IdleTimeoutMinutes { get; set; } = 3;          // 0 = не учитывать простой
    public int MinSessionSeconds { get; set; } = 10;
    public int ProcessGraceSeconds { get; set; } = 6;
    public int ReadingAfkSeconds { get; set; } = 60;          // пауза чтения без новых строк (в режиме Reading)
    public bool ReadingTrackInClassicMode { get; set; } = true; // считать символы и в классическом режиме
    public bool ReadingTrackClipboard { get; set; } = true;   // перехват текста из буфера обмена (Textractor / LunaTranslator / OCR)
    public bool ReadingTrackWebSocketClient { get; set; } = false; // подключение к texthooker/Agent/Luna WebSocket
    public string ReadingWebSocketUrl { get; set; } = "ws://127.0.0.1:6677";
    public bool ReadingTrackWebSocketServer { get; set; } = true;  // встроенный локальный WebSocket-сервер (совместим с ExStatic)
    public int ReadingWebSocketPort { get; set; } = 6969;
    public bool ReadingIgnorePunctuation { get; set; } = true; // исключать пробелы и знаки препинания (как в ExStatic)

    // Интеграция с Discord (Discord Rich Presence)
    public bool DiscordRpcEnabled { get; set; } = false;
    public string DiscordRpcMode { get; set; } = "InGame";    // InGame / All
    public bool DiscordShowGameTitle { get; set; } = true;
    public bool DiscordShowCover { get; set; } = true;
    public bool DiscordShowVndbButton { get; set; } = true;
    public bool DiscordShowCharsRead { get; set; } = true;
    public bool DiscordHideNsfw { get; set; } = true;
    public string? DiscordClientId { get; set; }              // опциональный Discord Application ID

    // Резервное копирование
    public bool AutoBackupEnabled { get; set; } = false;
    public int AutoBackupIntervalDays { get; set; } = 7;
    public string? AutoBackupFolder { get; set; }
    public int AutoBackupKeep { get; set; } = 5;
    public DateTime? LastAutoBackupUtc { get; set; }
    public bool BackupIncludeScreenshots { get; set; } = true;

    // Статистика
    public int StatsTopGenres { get; set; } = 10;
    public bool StatsIncludeHidden { get; set; } = false;
    public int StatsMonths { get; set; } = 12;

    // Изображения
    public string ScreenshotFormat { get; set; } = "png";   // png / jpg
    public int JpegQuality { get; set; } = 92;
    public bool ScreenshotSound { get; set; } = true;
    public string? ScreenshotsFolder { get; set; }          // null — папка по умолчанию (AppPaths.ScreenshotsDir)
    public string? ScreenshotPrefix { get; set; }           // кастомный префикс имени файла (поддерживает {game})
    public int CoverMaxWidth { get; set; } = 0;              // 0 = как есть

    // Оверлей
    public bool OverlayEnabled { get; set; } = true;
    public bool OverlayAutoHide { get; set; } = true;
    public int OverlayAutoHideSeconds { get; set; } = 3;
    public bool OverlayShowFps { get; set; } = true;

    // Upscaler
    public bool UpscalerEnabled { get; set; } = true;
    public long? DefaultProfileId { get; set; }

    // Горячие клавиши (глобальные)
    public bool HotkeysEnabled { get; set; } = true;
    public HotkeySet Hotkeys { get; set; } = new();

    // Окно
    public double WindowWidth { get; set; } = 1400;
    public double WindowHeight { get; set; } = 860;
    public bool WindowMaximized { get; set; }
}
