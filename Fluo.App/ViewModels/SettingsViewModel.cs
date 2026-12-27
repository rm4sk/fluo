using System.Collections.ObjectModel;
using System.Diagnostics;
using System.IO;
using System.Runtime.CompilerServices;
using System.Text.Json;
using System.Windows;
using System.Windows.Threading;
using CommunityToolkit.Mvvm.ComponentModel;
using CommunityToolkit.Mvvm.Input;
using Fluo.App.Services;
using Fluo.Core;
using Fluo.Core.Backup;
using Fluo.Core.Models;
using Fluo.Core.Settings;
using Fluo.Core.Upscale;

namespace Fluo.App.ViewModels;

/// <summary>Пункт левой навигации страницы настроек.</summary>
public sealed partial class SettingsSection : ObservableObject
{
    public SettingsSection(string key, string title, string icon) { Key = key; Title = title; Icon = icon; }
    public string Key { get; }
    public string Title { get; }
    public string Icon { get; }
    [ObservableProperty] private bool _isActive;
}

/// <summary>Путь в списке директорий (с признаком доступности).</summary>
public sealed class PathEntry
{
    public PathEntry(string path) { Path = path; Exists = Directory.Exists(path); }
    public string Path { get; }
    public bool Exists { get; }
}

/// <summary>Строка редактора глобальных горячих клавиш.</summary>
public sealed partial class HotkeyRow : ObservableObject
{
    private readonly Action _changed;
    public HotkeyRow(HotkeyAction action, Hotkey hotkey, Action changed)
    {
        Action = action; Hotkey = hotkey; _changed = changed;
        Name = HotkeySet.ActionName(action);
    }
    public HotkeyAction Action { get; }
    public Hotkey Hotkey { get; }
    public string Name { get; }
    [ObservableProperty] private string? _warning;
    [ObservableProperty] private bool _isError;

    public bool IsEnabled
    {
        get => Hotkey.Enabled;
        set { if (Hotkey.Enabled == value) return; Hotkey.Enabled = value; OnPropertyChanged(); _changed(); }
    }
}

/// <summary>Профиль масштабирования в списке менеджера профилей.</summary>
public sealed class ProfileEntry
{
    public ProfileEntry(UpscaleProfile p, bool isDefault)
    {
        Profile = p;
        IsDefault = isDefault;
        if (p.GameId is long gid)
        {
            var g = AppServices.Library.Find(gid);
            Kind = "Профиль игры: " + (g?.DisplayTitle ?? "игра удалена из библиотеки");
            Icon = "\uE7FC";
        }
        else if (p.IsBuiltin) { Kind = "Встроенный профиль"; Icon = "\uE72E"; }
        else { Kind = "Общий профиль"; Icon = "\uE8F1"; }
    }
    public UpscaleProfile Profile { get; }
    public string Name => Profile.Name;
    public string Kind { get; }
    public string Icon { get; }
    public bool IsDefault { get; }
    public bool IsBuiltin => Profile.IsBuiltin;
    public bool IsGame => Profile.GameId != null;
    public string AlgorithmName => UpscaleAlgorithms.NameOf(Profile.Settings.Algorithm);
}

public sealed record LicenseInfo(string Name, string License, string Note, string Url);

/// <summary>
/// Страница «Настройки». Все изменения сразу применяются к AppServices.Settings.Current и сохраняются
/// (переключатели и поля — с короткой задержкой, чтобы не писать файл на каждое движение ползунка).
/// </summary>
public sealed partial class SettingsViewModel : ObservableObject
{
    /// <summary>Раздел, к которому нужно прокрутить при открытии (например, со страницы статистики).</summary>
    public static string? PendingSection { get; set; }
    internal event Action? PendingScrollRequested;
    internal void RequestPendingScroll() => PendingScrollRequested?.Invoke();

    private static AppSettings S => AppServices.Settings.Current;
    private static MainViewModel? Main => (Application.Current?.MainWindow as MainWindow)?.ViewModel;

    public IReadOnlyList<SettingsSection> Sections { get; } = new[]
    {
        new SettingsSection("appearance", "Внешний вид", "\uE790"),
        new SettingsSection("library", "Библиотека", "\uE8F1"),
        new SettingsSection("vndb", "VNDB", "\uE774"),
        new SettingsSection("vndbaccount", "\u0410\u043A\u043A\u0430\u0443\u043D\u0442 VNDB", "\uE77B"),
        new SettingsSection("translate", "\u041F\u0435\u0440\u0435\u0432\u043E\u0434 \u043E\u043F\u0438\u0441\u0430\u043D\u0438\u0439", "\uF2B7"),
        new SettingsSection("launch", "Запуск игр", "\uE768"),
        new SettingsSection("time", "Учёт времени", "\uE916"),
        new SettingsSection("discord", "Discord", "\uE8BD"),
        new SettingsSection("media", "Скриншоты", "\uE722"),
        new SettingsSection("overlay", "Оверлей", "\uE81E"),
        new SettingsSection("upscaler", "Upscaler", "\uE740"),
        new SettingsSection("hotkeys", "Горячие клавиши", "\uE765"),
        new SettingsSection("backup", "Резервное копирование", "\uE7B8"),
        new SettingsSection("stats", "Статистика", "\uE9D2"),
        new SettingsSection("about", "Данные и о программе", "\uE946"),
    };

    public SettingsViewModel()
    {
        AppServices.Runtime.AlgorithmOptions.CollectionChanged += (_, _) => OnPropertyChanged(nameof(UnavailableAlgorithmsCount));
        AppServices.Reading.StatusChanged += () => Application.Current?.Dispatcher.BeginInvoke(() => OnPropertyChanged(nameof(ReadingStatusText)));
        AppServices.Discord.StatusChanged += () => Application.Current?.Dispatcher.BeginInvoke(() => OnPropertyChanged(nameof(DiscordStatusText)));
    }

    // ======================= Сохранение =======================
    private static DispatcherTimer? _saveTimer;
    private static bool _exitHooked;

    private static void ScheduleSave()
    {
        if (_saveTimer == null)
        {
            _saveTimer = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(450) };
            _saveTimer.Tick += (_, _) => FlushSave();
        }
        if (!_exitHooked && Application.Current != null)
        {
            _exitHooked = true;
            Application.Current.Exit += (_, _) => FlushSave();
        }
        _saveTimer.Stop();
        _saveTimer.Start();
    }

    /// <summary>Немедленно сохранить отложенные изменения (при уходе со страницы / закрытии).</summary>
    public static void FlushSave()
    {
        if (_saveTimer is not { IsEnabled: true }) return;
        _saveTimer.Stop();
        AppServices.Settings.Save();
    }

    private static void SaveNow()
    {
        _saveTimer?.Stop();
        AppServices.Settings.Save();
    }

    private bool Set<T>(T current, T value, Action<AppSettings> apply, [CallerMemberName] string? name = null)
    {
        if (EqualityComparer<T>.Default.Equals(current, value)) return false;
        apply(S);
        ScheduleSave();
        OnPropertyChanged(name);
        return true;
    }

    private static void ReloadLibraryView() => Main?.Library.Reload();

    // ======================= Внешний вид =======================
    // Выбор темы — SettingsViewModel.Themes.cs

    public bool AnimationsEnabled
    {
        get => S.AnimationsEnabled ?? SystemParameters.ClientAreaAnimation;
        set
        {
            if (!Set(AnimationsEnabled, value, s => s.AnimationsEnabled = value)) return;
            Motion.Refresh();
            SaveNow();
        }
    }

    internal void RefreshMotionPreference() => OnPropertyChanged(nameof(AnimationsEnabled));

    public IReadOnlyList<Opt<string>> AppFonts { get; } = new[]
    {
        new Opt<string>("System", "Системный (Segoe UI)"),
        new Opt<string>("GoogleSans", "Google Sans (бета)"),
    };

    public string AppFont
    {
        get => string.Equals(S.AppFont, "GoogleSans", StringComparison.OrdinalIgnoreCase) ? "GoogleSans" : "System";
        set
        {
            var v = string.Equals(value, "GoogleSans", StringComparison.OrdinalIgnoreCase) ? "GoogleSans" : "System";
            if (Set(AppFont, v, s => s.AppFont = v)) ThemeManager.ApplyFont(v);
        }
    }

    public IReadOnlyList<LanguageOption> AppLanguages => LocalizationService.Languages;

    public string AppLanguage
    {
        get => LocalizationService.Normalize(S.Language);
        set
        {
            var v = LocalizationService.Normalize(value);
            if (Set(AppLanguage, v, s => s.Language = v))
            {
                SaveNow();
                LocalizationService.SetLanguage(v);
            }
        }
    }

    public IReadOnlyList<Opt<bool>> TopNavStyles { get; } = new[]
    {
        new Opt<bool>(false, "Слова («Библиотека» и «Статистика»)"),
        new Opt<bool>(true, "Компактные кнопки-иконки"),
    };

    public bool CompactTopNav
    {
        get => S.CompactTopNav;
        set
        {
            if (Set(S.CompactTopNav, value, s => s.CompactTopNav = value) && Main is { } m)
                m.CompactTopNav = value;
        }
    }

    public bool SplitFilterPanels
    {
        get => S.SplitFilterPanels;
        set
        {
            if (Set(S.SplitFilterPanels, value, s => s.SplitFilterPanels = value) && Main is { } m)
                m.Library.SplitFilterPanels = value;
        }
    }

    public double CoverWidth
    {
        get => Main?.Library.CoverWidth ?? S.CoverWidth;
        set
        {
            var v = Math.Clamp(Math.Round(value), 120, 300);
            if (Main is { } m) m.Library.CoverWidth = v; // сохраняется самой библиотекой
            else Set(S.CoverWidth, v, s => s.CoverWidth = v);
            OnPropertyChanged();
            OnPropertyChanged(nameof(CoverWidthText));
        }
    }
    public string CoverWidthText => $"{CoverWidth:0} px";

    public bool BlurNsfwCovers { get => S.BlurNsfwCovers; set { if (Set(S.BlurNsfwCovers, value, s => s.BlurNsfwCovers = value)) ReloadLibraryView(); } }
    public bool ShowHiddenGames { get => S.ShowHiddenGames; set { if (Set(S.ShowHiddenGames, value, s => s.ShowHiddenGames = value)) ReloadLibraryView(); } }
    public bool HideSpoilerTags { get => S.HideSpoilerTags; set => Set(S.HideSpoilerTags, value, s => s.HideSpoilerTags = value); }
    public bool ShowEroTags { get => S.ShowEroTags; set { if (Set(S.ShowEroTags, value, s => s.ShowEroTags = value)) ReloadLibraryView(); } }

    // ======================= Библиотека =======================
    public ObservableCollection<PathEntry> ScanRoots { get; } = new();
    public ObservableCollection<PathEntry> ExcludedPaths { get; } = new();

    private void LoadPaths()
    {
        ScanRoots.Clear();
        foreach (var p in S.ScanRoots) ScanRoots.Add(new PathEntry(p));
        ExcludedPaths.Clear();
        foreach (var p in S.ExcludedPaths) ExcludedPaths.Add(new PathEntry(p));
        MissingGamesCount = AppServices.Library.Games.Count(g => g.IsMissing);
    }

    [ObservableProperty] private int _missingGamesCount;

    [RelayCommand]
    private void AddScanRoot()
    {
        var f = Dialogs.Dialogs.PickFolder("Директория, в которой лежат папки с играми");
        if (f == null) return;
        if (S.ScanRoots.Contains(f, StringComparer.OrdinalIgnoreCase))
        {
            AppServices.Toasts.Show("Директория уже в списке", f, ToastKind.Info);
            return;
        }
        S.ScanRoots.Add(f);
        SaveNow();
        LoadPaths();
        if (S.SteamDetectVn && Fluo.Core.Library.SteamLibrary.FindCommonDir(f) != null)
            AppServices.Toasts.Show("Добавлена папка Steam", "Из неё будут добавлены только визуальные новеллы (определяются по VNDB).", ToastKind.Success, "Сканировать сейчас", ScanNow);
        else
            AppServices.Toasts.Show("Директория добавлена", f, ToastKind.Success, "Сканировать сейчас", ScanNow);
    }

    [RelayCommand]
    private void RemoveScanRoot(PathEntry? e)
    {
        if (e == null) return;
        if (!Dialogs.Dialogs.Confirm("Убрать директорию", $"Больше не сканировать «{e.Path}»?\n\nИгры, уже добавленные из этой директории, останутся в библиотеке.", "Убрать")) return;
        S.ScanRoots.RemoveAll(x => string.Equals(x, e.Path, StringComparison.OrdinalIgnoreCase));
        SaveNow();
        LoadPaths();
    }

    [RelayCommand]
    private void AddExcludedPath()
    {
        var f = Dialogs.Dialogs.PickFolder("Папка, которую не нужно добавлять в библиотеку при сканировании");
        if (f == null) return;
        if (S.ExcludedPaths.Contains(f, StringComparer.OrdinalIgnoreCase)) return;
        S.ExcludedPaths.Add(f);
        SaveNow();
        LoadPaths();
    }

    [RelayCommand]
    private void RemoveExcludedPath(PathEntry? e)
    {
        if (e == null) return;
        S.ExcludedPaths.RemoveAll(x => string.Equals(x, e.Path, StringComparison.OrdinalIgnoreCase));
        SaveNow();
        LoadPaths();
        AppServices.Toasts.Show("Исключение удалено", "Папка снова будет обнаруживаться при сканировании.", ToastKind.Info, seconds: 3);
    }

    [RelayCommand] private void OpenPath(PathEntry? e) { if (e != null) Shell.OpenFolder(e.Path); }

    public int AutoScanIntervalMinutes { get => S.AutoScanIntervalMinutes; set => Set(S.AutoScanIntervalMinutes, Math.Max(0, value), s => s.AutoScanIntervalMinutes = Math.Max(0, value)); }
    public bool ScanOnStartup { get => S.ScanOnStartup; set => Set(S.ScanOnStartup, value, s => s.ScanOnStartup = value); }
    public bool SteamDetectVn { get => S.SteamDetectVn; set => Set(S.SteamDetectVn, value, s => s.SteamDetectVn = value); }
    public int ScanDepth { get => S.ScanDepth; set => Set(S.ScanDepth, Math.Clamp(value, 1, 8), s => s.ScanDepth = Math.Clamp(value, 1, 8)); }

    public MainViewModel? MainVm => Main;

    [RelayCommand]
    private void ScanNow()
    {
        var m = Main;
        if (m == null) return;
        if (m.IsScanning) { AppServices.Toasts.Show("Сканирование уже выполняется", null, ToastKind.Info, seconds: 3); return; }
        m.ScanCommand.Execute(null);
    }

    // --- Перенос библиотеки (замена префикса пути) ---
    [ObservableProperty] private string _oldPrefix = "";
    [ObservableProperty] private string _newPrefix = "";
    [ObservableProperty] private bool _replaceAlsoInRoots = true;
    [ObservableProperty] private string? _prefixPreview;
    [ObservableProperty] private int _prefixMatches;

    partial void OnOldPrefixChanged(string value) => UpdatePrefixPreview();
    partial void OnNewPrefixChanged(string value) => UpdatePrefixPreview();

    private static bool HasPrefix(string path, string prefix)
    {
        var op = prefix.Trim().TrimEnd('\\');
        if (op.Length == 0 || !path.StartsWith(op, StringComparison.OrdinalIgnoreCase)) return false;
        var rest = path[op.Length..];
        return rest.Length == 0 || rest[0] == '\\';
    }

    private static string Replace(string path, string oldPrefix, string newPrefix)
    {
        var op = oldPrefix.Trim().TrimEnd('\\');
        return newPrefix.Trim().TrimEnd('\\') + path[op.Length..];
    }

    private void UpdatePrefixPreview()
    {
        if (string.IsNullOrWhiteSpace(OldPrefix)) { PrefixMatches = 0; PrefixPreview = null; return; }
        var games = AppServices.Library.Games.Where(g => HasPrefix(g.FolderPath, OldPrefix)).ToList();
        PrefixMatches = games.Count;
        if (games.Count == 0) { PrefixPreview = "Нет игр, путь к которым начинается с этого префикса."; return; }
        var ex = games[0].FolderPath;
        PrefixPreview = $"Будет изменено игр: {games.Count}." +
                        (string.IsNullOrWhiteSpace(NewPrefix) ? "" : $"\nНапример: {ex} → {Replace(ex, OldPrefix, NewPrefix)}");
    }

    [RelayCommand]
    private void BrowseOldPrefix()
    {
        var f = Dialogs.Dialogs.PickFolder("Прежнее расположение (можно ввести путь вручную, если диск недоступен)");
        if (f != null) OldPrefix = f;
    }

    [RelayCommand]
    private void BrowseNewPrefix()
    {
        var f = Dialogs.Dialogs.PickFolder("Новое расположение папок с играми");
        if (f != null) NewPrefix = f;
    }

    [RelayCommand]
    private void ApplyPrefixReplace()
    {
        var op = OldPrefix.Trim();
        var np = NewPrefix.Trim();
        if (op.Length == 0 || np.Length == 0) { Dialogs.Dialogs.Info("Перенос библиотеки", "Укажите прежний и новый путь."); return; }
        if (string.Equals(op.TrimEnd('\\'), np.TrimEnd('\\'), StringComparison.OrdinalIgnoreCase)) { Dialogs.Dialogs.Info("Перенос библиотеки", "Прежний и новый путь совпадают."); return; }
        if (AppServices.Runtime.HasRunning) { Dialogs.Dialogs.Error("Есть запущенные игры", "Закройте запущенные игры перед переносом библиотеки."); return; }
        if (PrefixMatches == 0 && !ReplaceAlsoInRoots) { Dialogs.Dialogs.Info("Перенос библиотеки", "Нет игр с указанным прежним путём."); return; }
        if (!Directory.Exists(np) &&
            !Dialogs.Dialogs.Confirm("Папка не найдена", $"Новый путь «{np}» сейчас недоступен. Всё равно заменить пути? Игры будут отмечены как «папка не найдена», пока диск не будет подключён.", "Заменить"))
            return;
        if (!Dialogs.Dialogs.Confirm("Перенос библиотеки",
                $"Заменить «{op}» на «{np}» в путях {PrefixMatches} {Format.Plural(PrefixMatches, "игры", "игр", "игр")}" +
                (ReplaceAlsoInRoots ? " и в списке директорий сканирования" : "") + "?\n\nСами файлы игр не перемещаются и не изменяются — обновляются только пути в библиотеке Fluo.",
                "Заменить"))
            return;
        try
        {
            int n = AppServices.Db.ReplacePathPrefix(op, np);
            int roots = 0;
            if (ReplaceAlsoInRoots)
            {
                for (int i = 0; i < S.ScanRoots.Count; i++)
                    if (HasPrefix(S.ScanRoots[i], op)) { S.ScanRoots[i] = Replace(S.ScanRoots[i], op, np); roots++; }
                for (int i = 0; i < S.ExcludedPaths.Count; i++)
                    if (HasPrefix(S.ExcludedPaths[i], op)) { S.ExcludedPaths[i] = Replace(S.ExcludedPaths[i], op, np); roots++; }
                S.ScanRoots = S.ScanRoots.Distinct(StringComparer.OrdinalIgnoreCase).ToList();
                SaveNow();
            }
            AppServices.Library.Load();
            LoadPaths();
            UpdatePrefixPreview();
            Log.Info($"Перенос библиотеки: {op} → {np}, игр: {n}, директорий: {roots}");
            AppServices.Toasts.Show("Пути обновлены", $"Игр: {n}" + (ReplaceAlsoInRoots ? $", директорий: {roots}" : ""), ToastKind.Success);
        }
        catch (Exception ex)
        {
            Log.Error("Замена префикса пути", ex);
            Dialogs.Dialogs.Error("Не удалось обновить пути", ex.Message);
        }
    }

    // ======================= VNDB =======================
    public bool VndbAutoIdentify { get => S.VndbAutoIdentify; set => Set(S.VndbAutoIdentify, value, s => s.VndbAutoIdentify = value); }
    public bool VndbAutoLink { get => S.VndbAutoLink; set => Set(S.VndbAutoLink, value, s => s.VndbAutoLink = value); }
    public double VndbAutoLinkThreshold
    {
        get => S.VndbAutoLinkThreshold;
        set
        {
            var v = Math.Round(Math.Clamp(value, 0.6, 1.0), 2);
            if (Set(S.VndbAutoLinkThreshold, v, s => s.VndbAutoLinkThreshold = v)) OnPropertyChanged(nameof(ThresholdText));
        }
    }
    public string ThresholdText => $"{S.VndbAutoLinkThreshold * 100:0}%";
    public bool VndbAutoRefresh { get => S.VndbAutoRefresh; set => Set(S.VndbAutoRefresh, value, s => s.VndbAutoRefresh = value); }
    public int VndbRefreshDays { get => S.VndbRefreshDays; set => Set(S.VndbRefreshDays, Math.Clamp(value, 1, 365), s => s.VndbRefreshDays = Math.Clamp(value, 1, 365)); }
    public string SgdbKeyStatus => Fluo.Core.Media.SgdbKeyStore.Key != null
        ? "Ключ сохранён (в зашифрованном виде). Готовые обложки и баннеры SteamGridDB доступны в окне выбора — двойной щелчок по обложке или баннеру на странице игры."
        : "Нужен для готовых обложек и баннеров из SteamGridDB (бесплатно, после входа на сайт). Без ключа доступны варианты из VNDB.";

    [RelayCommand] private void OpenSgdbKeyPage() => Shell.OpenUrl("https://www.steamgriddb.com/profile/preferences/api");

    [RelayCommand]
    private void SetSgdbKey()
    {
        var k = Fluo.App.Dialogs.Dialogs.Input("API-ключ SteamGridDB", "Вставьте ключ со страницы steamgriddb.com → Preferences → API. Пустое поле — удалить ключ.",
            Fluo.Core.Media.SgdbKeyStore.Key ?? "");
        if (k == null) return;
        Fluo.Core.Media.SgdbKeyStore.Key = k;
        OnPropertyChanged(nameof(SgdbKeyStatus));
    }

    public bool VndbUseScreenshotAsBanner { get => S.VndbUseScreenshotAsBanner; set => Set(S.VndbUseScreenshotAsBanner, value, s => s.VndbUseScreenshotAsBanner = value); }

    public IReadOnlyList<Opt<string>> TitleLanguages { get; } = new[]
    {
        new Opt<string>("romaji", "Латиница (ромадзи)"),
        new Opt<string>("original", "Оригинальное (на языке оригинала)"),
        new Opt<string>("en", "Английское (если есть)"),
        new Opt<string>("ru", "Русское (если есть, иначе английское)"),
    };
    public string VndbTitleLanguage { get => S.VndbTitleLanguage; set => Set(S.VndbTitleLanguage, value ?? "romaji", s => s.VndbTitleLanguage = value ?? "romaji"); }

    public MetadataQueue MetaQueue => AppServices.MetaQueue;
    public int LinkedGamesCount => AppServices.Library.Games.Count(g => g.VndbId != null);

    [RelayCommand]
    private void RefreshAllMetadata()
    {
        var linked = AppServices.Library.Games.Where(g => g.VndbId != null).ToList();
        if (linked.Count == 0) { AppServices.Toasts.Show("Нет игр, связанных с VNDB", "Сначала определите игры через VNDB.", ToastKind.Info); return; }
        if (!Dialogs.Dialogs.Confirm("Обновить метаданные",
                $"Заново загрузить данные VNDB для {linked.Count} {Format.Plural(linked.Count, "игры", "игр", "игр")}? Запросы выполняются в фоне по очереди; ваши названия, обложки и жанры, заданные вручную, не изменятся.",
                "Обновить"))
            return;
        foreach (var g in linked) AppServices.MetaQueue.EnqueueRefresh(g);
        AppServices.Toasts.Show("Обновление поставлено в очередь", $"Игр: {linked.Count}. Ход выполнения — в строке состояния.", ToastKind.Success);
    }

    [RelayCommand]
    private void RetryOfflineQueue()
    {
        bool wasOffline = AppServices.MetaQueue.IsOffline;
        AppServices.MetaQueue.RetryDeferred();
        AppServices.Toasts.Show(wasOffline ? "Повтор отложенных запросов VNDB" : "Отложенных запросов нет",
            wasOffline ? "Запросы, не выполненные без сети, отправлены повторно." : "Очередь VNDB работает в обычном режиме.", ToastKind.Info, seconds: 4);
    }

    // ======================= Запуск игр =======================
    public bool MinimizeLauncherOnPlay { get => S.MinimizeLauncherOnPlay; set => Set(S.MinimizeLauncherOnPlay, value, s => s.MinimizeLauncherOnPlay = value); }
    public bool RestoreLauncherOnExit { get => S.RestoreLauncherOnExit; set => Set(S.RestoreLauncherOnExit, value, s => s.RestoreLauncherOnExit = value); }
    public bool SetPlayingStatusOnFirstLaunch { get => S.SetPlayingStatusOnFirstLaunch; set => Set(S.SetPlayingStatusOnFirstLaunch, value, s => s.SetPlayingStatusOnFirstLaunch = value); }
    public bool ConfirmForceKill { get => S.ConfirmForceKill; set => Set(S.ConfirmForceKill, value, s => s.ConfirmForceKill = value); }

    // Эмуляция локали (японская / русская): программы эмуляции (проверяются в фоне, чтобы не блокировать открытие настроек)
    private static string ToolStatus(Fluo.Core.Launch.LocaleTool? t, string? configured, string exe = "") =>
        t != null ? $"{t.ExePath} ({t.Source})"
        : string.IsNullOrWhiteSpace(configured) ? $"Не найден — если программа установлена, укажите {exe} вручную"
        : $"Не найден по указанному пути: {configured}";

    private string _localeEmulatorStatus = "Проверка…";
    private string _localeRemulatorStatus = "Проверка…";
    private string _ntleasStatus = "Проверка…";
    private int _localeCheckVersion;

    public string LocaleEmulatorStatus => _localeEmulatorStatus;
    public string LocaleRemulatorStatus => _localeRemulatorStatus;
    public string NtleasStatus => _ntleasStatus;
    public bool HasLocaleEmulatorPath => !string.IsNullOrWhiteSpace(S.LocaleEmulatorPath);
    public bool HasLocaleRemulatorPath => !string.IsNullOrWhiteSpace(S.LocaleRemulatorPath);
    public bool HasNtleasPath => !string.IsNullOrWhiteSpace(S.NtleasPath);
    private static string? NtArgs(string? value, Fluo.Core.Launch.LocaleSpec l) =>
        string.IsNullOrWhiteSpace(value) || value.Trim() == l.DefaultNtleasArgs ? null : value.Trim();
    public string NtleasArgs
    {
        get => S.NtleasArgs ?? Fluo.Core.Launch.LocaleEmulation.Japanese.DefaultNtleasArgs;
        set { var v = NtArgs(value, Fluo.Core.Launch.LocaleEmulation.Japanese); Set(S.NtleasArgs, v, s => s.NtleasArgs = v); }
    }
    public string NtleasArgsRu
    {
        get => S.NtleasArgsRu ?? Fluo.Core.Launch.LocaleEmulation.Russian.DefaultNtleasArgs;
        set { var v = NtArgs(value, Fluo.Core.Launch.LocaleEmulation.Russian); Set(S.NtleasArgsRu, v, s => s.NtleasArgsRu = v); }
    }

    private void RefreshLocaleTools()
    {
        OnPropertyChanged(nameof(HasLocaleEmulatorPath));
        OnPropertyChanged(nameof(HasLocaleRemulatorPath));
        OnPropertyChanged(nameof(HasNtleasPath));
        int ver = ++_localeCheckVersion;
        string? lePath = S.LocaleEmulatorPath, lrPath = S.LocaleRemulatorPath, ntPath = S.NtleasPath;
        _ = Task.Run(() =>
        {
            var le = ToolStatus(Fluo.Core.Launch.LocaleEmulation.FindLocaleEmulator(lePath), lePath, "LEProc.exe");
            var lr = ToolStatus(Fluo.Core.Launch.LocaleEmulation.FindLocaleRemulator(lrPath), lrPath, "LRProc.exe");
            var nt = string.IsNullOrWhiteSpace(ntPath)
                ? "Не указан (Ntleas не устанавливается в систему — укажите ntleas.exe или папку с x86 / x64)"
                : ToolStatus(Fluo.Core.Launch.LocaleEmulation.FindNtleas(ntPath, false) ?? Fluo.Core.Launch.LocaleEmulation.FindNtleas(ntPath, true), ntPath);
            Application.Current?.Dispatcher.BeginInvoke(() =>
            {
                if (ver != _localeCheckVersion) return;
                _localeEmulatorStatus = le;
                _localeRemulatorStatus = lr;
                _ntleasStatus = nt;
                OnPropertyChanged(nameof(LocaleEmulatorStatus));
                OnPropertyChanged(nameof(LocaleRemulatorStatus));
                OnPropertyChanged(nameof(NtleasStatus));
            });
        });
    }

    private void SetToolPath(Action<AppSettings> apply)
    {
        apply(S);
        ScheduleSave();
        RefreshLocaleTools();
    }

    [RelayCommand]
    private void BrowseLocaleEmulator()
    {
        var f = Dialogs.Dialogs.PickFile("Locale Emulator — LEProc.exe", "LEProc.exe|LEProc.exe|Программы|*.exe");
        if (f != null) SetToolPath(s => s.LocaleEmulatorPath = f);
    }

    [RelayCommand]
    private void BrowseLocaleRemulator()
    {
        var f = Dialogs.Dialogs.PickFile("Locale Remulator — LRProc.exe", "LRProc.exe|LRProc.exe|Программы|*.exe");
        if (f != null) SetToolPath(s => s.LocaleRemulatorPath = f);
    }

    [RelayCommand]
    private void BrowseNtleas()
    {
        var f = Dialogs.Dialogs.PickFolder("Папка Ntleas (с подпапками x86 и x64)");
        if (f != null) SetToolPath(s => s.NtleasPath = f);
    }

    [RelayCommand] private void ResetLocaleEmulator() => SetToolPath(s => s.LocaleEmulatorPath = null);
    [RelayCommand] private void ResetLocaleRemulator() => SetToolPath(s => s.LocaleRemulatorPath = null);
    [RelayCommand] private void ResetNtleas() => SetToolPath(s => s.NtleasPath = null);
    [RelayCommand] private void RecheckLocaleTools() => RefreshLocaleTools();

    // ======================= Учёт времени и отслеживание чтения =======================
    public IReadOnlyList<Opt<string>> PlaytimeTrackingModes { get; } = new[]
    {
        new Opt<string>("Classic", "Классическое отслеживание (процесс и ввод)"),
        new Opt<string>("Reading", "Отслеживание чтения — встроенный ExStatic (по потоку текста)"),
    };

    public string PlaytimeTrackingMode
    {
        get => S.PlaytimeTrackingMode.Equals("Reading", StringComparison.OrdinalIgnoreCase) ? "Reading" : "Classic";
        set
        {
            var v = value == "Reading" ? "Reading" : "Classic";
            if (Set(PlaytimeTrackingMode, v, s => s.PlaytimeTrackingMode = v))
            {
                OnPropertyChanged(nameof(IsReadingTrackingMode));
                OnPropertyChanged(nameof(ReadingStatusText));
            }
        }
    }
    public bool IsReadingTrackingMode => PlaytimeTrackingMode == "Reading";
    public bool CountOnlyWhenForeground { get => S.CountOnlyWhenForeground; set => Set(S.CountOnlyWhenForeground, value, s => s.CountOnlyWhenForeground = value); }
    public int IdleTimeoutMinutes { get => S.IdleTimeoutMinutes; set => Set(S.IdleTimeoutMinutes, Math.Clamp(value, 0, 60), s => s.IdleTimeoutMinutes = Math.Clamp(value, 0, 60)); }
    public int MinSessionSeconds { get => S.MinSessionSeconds; set => Set(S.MinSessionSeconds, Math.Clamp(value, 0, 600), s => s.MinSessionSeconds = Math.Clamp(value, 0, 600)); }
    public int ProcessGraceSeconds { get => S.ProcessGraceSeconds; set => Set(S.ProcessGraceSeconds, Math.Clamp(value, 2, 120), s => s.ProcessGraceSeconds = Math.Clamp(value, 2, 120)); }
    public int ReadingAfkSeconds { get => S.ReadingAfkSeconds; set => Set(S.ReadingAfkSeconds, Math.Clamp(value, 10, 600), s => s.ReadingAfkSeconds = Math.Clamp(value, 10, 600)); }
    public bool ReadingTrackInClassicMode { get => S.ReadingTrackInClassicMode; set { if (Set(S.ReadingTrackInClassicMode, value, s => s.ReadingTrackInClassicMode = value)) OnPropertyChanged(nameof(ReadingStatusText)); } }
    public bool ReadingTrackClipboard { get => S.ReadingTrackClipboard; set { if (Set(S.ReadingTrackClipboard, value, s => s.ReadingTrackClipboard = value)) OnPropertyChanged(nameof(ReadingStatusText)); } }
    public bool ReadingIgnorePunctuation { get => S.ReadingIgnorePunctuation; set => Set(S.ReadingIgnorePunctuation, value, s => s.ReadingIgnorePunctuation = value); }
    public bool ReadingTrackWebSocketServer { get => S.ReadingTrackWebSocketServer; set { if (Set(S.ReadingTrackWebSocketServer, value, s => s.ReadingTrackWebSocketServer = value)) OnPropertyChanged(nameof(ReadingStatusText)); } }
    public int ReadingWebSocketPort { get => S.ReadingWebSocketPort; set { var v = Math.Clamp(value, 1024, 65535); if (Set(S.ReadingWebSocketPort, v, s => s.ReadingWebSocketPort = v)) OnPropertyChanged(nameof(ReadingStatusText)); } }
    public bool ReadingTrackWebSocketClient { get => S.ReadingTrackWebSocketClient; set { if (Set(S.ReadingTrackWebSocketClient, value, s => s.ReadingTrackWebSocketClient = value)) OnPropertyChanged(nameof(ReadingStatusText)); } }
    public string ReadingWebSocketUrl { get => S.ReadingWebSocketUrl; set { var v = string.IsNullOrWhiteSpace(value) ? "ws://127.0.0.1:6677" : value.Trim(); if (Set(S.ReadingWebSocketUrl, v, s => s.ReadingWebSocketUrl = v)) OnPropertyChanged(nameof(ReadingStatusText)); } }
    public string ReadingStatusText => AppServices.Reading.BuildStatusSummary();

    // ======================= Интеграция с Discord =======================
    public IReadOnlyList<Opt<string>> DiscordRpcModes { get; } = new[]
    {
        new Opt<string>("InGame", "Только во время игры"),
        new Opt<string>("All", "Всегда (в библиотеке и во время игры)"),
    };
    public bool DiscordRpcEnabled { get => S.DiscordRpcEnabled; set { if (Set(S.DiscordRpcEnabled, value, s => s.DiscordRpcEnabled = value)) { SaveNow(); AppServices.Discord.RefreshNow(); } } }
    public string DiscordRpcMode
    {
        get => S.DiscordRpcMode.Equals("All", StringComparison.OrdinalIgnoreCase) ? "All" : "InGame";
        set { var v = value == "All" ? "All" : "InGame"; if (Set(DiscordRpcMode, v, s => s.DiscordRpcMode = v)) { SaveNow(); AppServices.Discord.RefreshNow(); } }
    }
    public bool DiscordShowGameTitle { get => S.DiscordShowGameTitle; set { if (Set(S.DiscordShowGameTitle, value, s => s.DiscordShowGameTitle = value)) AppServices.Discord.RefreshNow(); } }
    public bool DiscordShowCover { get => S.DiscordShowCover; set { if (Set(S.DiscordShowCover, value, s => s.DiscordShowCover = value)) AppServices.Discord.RefreshNow(); } }
    public bool DiscordShowVndbButton { get => S.DiscordShowVndbButton; set { if (Set(S.DiscordShowVndbButton, value, s => s.DiscordShowVndbButton = value)) AppServices.Discord.RefreshNow(); } }
    public bool DiscordShowCharsRead { get => S.DiscordShowCharsRead; set { if (Set(S.DiscordShowCharsRead, value, s => s.DiscordShowCharsRead = value)) AppServices.Discord.RefreshNow(); } }
    public bool DiscordHideNsfw { get => S.DiscordHideNsfw; set { if (Set(S.DiscordHideNsfw, value, s => s.DiscordHideNsfw = value)) AppServices.Discord.RefreshNow(); } }
    public string DiscordClientId
    {
        get => S.DiscordClientId ?? "";
        set
        {
            var v = string.IsNullOrWhiteSpace(value) ? null : value.Trim();
            if (Set(S.DiscordClientId, v, s => s.DiscordClientId = v)) { SaveNow(); AppServices.Discord.RefreshNow(); }
        }
    }
    public string DiscordStatusText => AppServices.Discord.StatusText;

    [RelayCommand] private void ReconnectDiscord() => AppServices.Discord.RefreshNow();
    [RelayCommand] private void OpenDiscordDevPortal() => Shell.OpenUrl("https://discord.com/developers/applications");

    // ======================= Скриншоты и изображения =======================
    public IReadOnlyList<Opt<string>> ScreenshotFormats { get; } = new[]
    {
        new Opt<string>("png", "PNG — без потерь качества"),
        new Opt<string>("jpg", "JPEG — меньше размер файла"),
    };
    public string ScreenshotFormat
    {
        get => S.ScreenshotFormat == "jpg" ? "jpg" : "png";
        set
        {
            if (Set(ScreenshotFormat, value == "jpg" ? "jpg" : "png", s => s.ScreenshotFormat = value == "jpg" ? "jpg" : "png"))
            {
                OnPropertyChanged(nameof(IsJpeg));
                OnPropertyChanged(nameof(ScreenshotPrefixDescription));
            }
        }
    }
    public bool IsJpeg => ScreenshotFormat == "jpg";
    public int JpegQuality { get => S.JpegQuality; set => Set(S.JpegQuality, Math.Clamp(value, 50, 100), s => s.JpegQuality = Math.Clamp(value, 50, 100)); }
    public bool ScreenshotSound { get => S.ScreenshotSound; set => Set(S.ScreenshotSound, value, s => s.ScreenshotSound = value); }

    public bool HasCustomScreenshotsFolder => !string.IsNullOrWhiteSpace(S.ScreenshotsFolder);
    public string ScreenshotsFolderDescription => HasCustomScreenshotsFolder
        ? S.ScreenshotsFolder!
        : $"По умолчанию: {AppPaths.ScreenshotsDir}";

    public string ScreenshotPrefix
    {
        get => S.ScreenshotPrefix ?? "";
        set
        {
            var v = string.IsNullOrWhiteSpace(value) ? null : value;
            if (Set(S.ScreenshotPrefix, v, s => s.ScreenshotPrefix = v))
                OnPropertyChanged(nameof(ScreenshotPrefixDescription));
        }
    }

    public string ScreenshotPrefixDescription
    {
        get
        {
            var sample = ScreenshotService.BuildBaseName(S.ScreenshotPrefix, "Steins;Gate", DateTime.Now) + "." + ScreenshotFormat;
            return $"Добавляется в начало имени файла (можно использовать {{game}} для названия игры). Пример: {sample}";
        }
    }

    [RelayCommand]
    private void BrowseScreenshotsFolder()
    {
        var f = Dialogs.Dialogs.PickFolder("Выберите папку для сохранения скриншотов");
        if (f == null) return;
        S.ScreenshotsFolder = f;
        SaveNow();
        OnPropertyChanged(nameof(HasCustomScreenshotsFolder));
        OnPropertyChanged(nameof(ScreenshotsFolderDescription));
    }

    [RelayCommand]
    private void ResetScreenshotsFolder()
    {
        S.ScreenshotsFolder = null;
        SaveNow();
        OnPropertyChanged(nameof(HasCustomScreenshotsFolder));
        OnPropertyChanged(nameof(ScreenshotsFolderDescription));
    }

    [RelayCommand] private void OpenScreenshotsFolder() { var dir = ScreenshotService.RootFolder; Directory.CreateDirectory(dir); Shell.OpenFolder(dir); }
    [RelayCommand] private void OpenCoversFolder() { Directory.CreateDirectory(AppPaths.CoversDir); Shell.OpenFolder(AppPaths.CoversDir); }
    [RelayCommand] private void OpenBannersFolder() { Directory.CreateDirectory(AppPaths.BannersDir); Shell.OpenFolder(AppPaths.BannersDir); }

    // ======================= Оверлей =======================
    public bool OverlayEnabled { get => S.OverlayEnabled; set => Set(S.OverlayEnabled, value, s => s.OverlayEnabled = value); }
    public bool OverlayAutoHide { get => S.OverlayAutoHide; set => Set(S.OverlayAutoHide, value, s => s.OverlayAutoHide = value); }
    public int OverlayAutoHideSeconds { get => S.OverlayAutoHideSeconds; set => Set(S.OverlayAutoHideSeconds, Math.Clamp(value, 1, 60), s => s.OverlayAutoHideSeconds = Math.Clamp(value, 1, 60)); }
    public bool OverlayShowFps { get => S.OverlayShowFps; set => Set(S.OverlayShowFps, value, s => s.OverlayShowFps = value); }

    // ======================= Upscaler =======================
    public bool UpscalerEnabled { get => S.UpscalerEnabled; set => Set(S.UpscalerEnabled, value, s => s.UpscalerEnabled = value); }
    public ObservableCollection<AlgorithmOption> Algorithms => AppServices.Runtime.AlgorithmOptions;
    public int UnavailableAlgorithmsCount => Algorithms.Count(a => !a.Available);
    public bool UpscalerExeExists => UpscalerClient.ExecutableExists;

    [ObservableProperty] private bool _isCheckingAlgorithms;

    [RelayCommand]
    private async Task RecheckAlgorithms()
    {
        if (!UpscalerClient.ExecutableExists)
        {
            Dialogs.Dialogs.Error("Модуль масштабирования не найден", $"Файл {AppPaths.UpscalerExe} отсутствует. Переустановите Fluo.");
            return;
        }
        IsCheckingAlgorithms = true;
        try
        {
            await AppServices.Runtime.RefreshAlgorithmsAsync();
            OnPropertyChanged(nameof(UnavailableAlgorithmsCount));
            AppServices.Toasts.Show("Проверка алгоритмов завершена",
                UnavailableAlgorithmsCount == 0 ? "Все алгоритмы доступны на этом GPU." : $"Недоступно на этом GPU: {UnavailableAlgorithmsCount}.", ToastKind.Info, seconds: 4);
        }
        finally { IsCheckingAlgorithms = false; }
    }

    public ObservableCollection<ProfileEntry> ProfileEntries { get; } = new();
    public ObservableCollection<UpscaleProfile> SharedProfiles { get; } = new();

    [ObservableProperty] private ProfileEntry? _selectedProfile;
    [ObservableProperty] private UpscaleSettings? _editSettings;
    [ObservableProperty] private bool _isProfileDirty;
    private string _editOriginal = "";
    private bool _suppressProfileSwitch;

    public bool CanModifySelected => SelectedProfile is { IsBuiltin: false };
    public bool HasSelectedProfile => SelectedProfile != null;

    public UpscaleProfile? DefaultProfile
    {
        get
        {
            var id = SafeDefaultId();
            return SharedProfiles.FirstOrDefault(p => p.Id == id);
        }
        set
        {
            if (value == null || value.Id == SafeDefaultId()) return;
            S.DefaultProfileId = value.Id;
            SaveNow();
            OnPropertyChanged();
            Application.Current.Dispatcher.BeginInvoke(() => LoadProfiles()); // не перестраиваем список внутри SelectionChanged
            AppServices.Toasts.Show("Профиль по умолчанию изменён", $"«{value.Name}» будет применяться к играм без собственного профиля.", ToastKind.Success, seconds: 3);
        }
    }

    private static long? SafeDefaultId()
    {
        try { return AppServices.Profiles.Default().Id; } catch { return null; }
    }

    private void LoadProfiles(long? selectId = null)
    {
        selectId ??= SelectedProfile?.Profile.Id;
        List<UpscaleProfile> all;
        try { all = AppServices.Profiles.All(); }
        catch (Exception ex) { Log.Error("Профили масштабирования", ex); all = new(); }
        var defId = SafeDefaultId();
        _suppressProfileSwitch = true; // очистка списков сбрасывает выбор в ListBox/ComboBox — это не действие пользователя
        SharedProfiles.Clear();
        foreach (var p in all.Where(p => p.GameId == null)) SharedProfiles.Add(p);
        ProfileEntries.Clear();
        foreach (var p in all) ProfileEntries.Add(new ProfileEntry(p, p.Id == defId));
        OnPropertyChanged(nameof(DefaultProfile));

        SelectedProfile = ProfileEntries.FirstOrDefault(e => e.Profile.Id == selectId) ?? ProfileEntries.FirstOrDefault();
        _suppressProfileSwitch = false;
        BeginEdit();
    }

    private static string Snapshot(UpscaleSettings? s) => s == null ? "" : JsonSerializer.Serialize(s, SettingsService.Json);

    private void BeginEdit()
    {
        EditSettings = SelectedProfile?.Profile.Settings.Clone();
        _editOriginal = Snapshot(EditSettings);
        IsProfileDirty = false;
        OnPropertyChanged(nameof(CanModifySelected));
        OnPropertyChanged(nameof(HasSelectedProfile));
    }

    private ProfileEntry? _lastSelected;
    partial void OnSelectedProfileChanging(ProfileEntry? value) => _lastSelected = SelectedProfile;

    partial void OnSelectedProfileChanged(ProfileEntry? value)
    {
        if (_suppressProfileSwitch) return;
        if (IsProfileDirty && _lastSelected != null && EditSettings != null)
        {
            var r = Dialogs.Dialogs.Choose("Несохранённые изменения", $"Сохранить изменения профиля «{_lastSelected.Name}»?", "Не сохранять", "Сохранить");
            if (r == 1) SaveSettingsTo(_lastSelected.Profile, EditSettings);
        }
        BeginEdit();
    }

    /// <summary>Вызывается представлением при любом изменении в редакторе профиля.</summary>
    public void OnProfileEdited() => IsProfileDirty = EditSettings != null && Snapshot(EditSettings) != _editOriginal;

    private void SaveSettingsTo(UpscaleProfile p, UpscaleSettings s)
    {
        try
        {
            p.Settings = s.Clone();
            AppServices.Profiles.Save(p);
            AppServices.Toasts.Show("Профиль сохранён", p.Name, ToastKind.Success, seconds: 2);
        }
        catch (Exception ex)
        {
            Log.Error("Сохранение профиля", ex);
            Dialogs.Dialogs.Error("Не удалось сохранить профиль", ex.Message);
        }
    }

    [RelayCommand]
    private void SaveProfile()
    {
        if (SelectedProfile == null || EditSettings == null) return;
        if (EditSettings.TargetWidth < 0 || EditSettings.TargetHeight < 0 || (EditSettings.TargetWidth == 0) != (EditSettings.TargetHeight == 0))
        {
            Dialogs.Dialogs.Error("Некорректное разрешение", "Укажите ширину и высоту области вывода (или 0 × 0 для всего монитора).");
            return;
        }
        SaveSettingsTo(SelectedProfile.Profile, EditSettings);
        LoadProfiles(SelectedProfile.Profile.Id);
    }

    [RelayCommand] private void RevertProfile() => BeginEdit();

    private bool NameTaken(string name, long? exceptId) =>
        AppServices.Profiles.All().Any(p => p.Id != exceptId && string.Equals(p.Name.Trim(), name.Trim(), StringComparison.OrdinalIgnoreCase));

    [RelayCommand]
    private void NewProfile()
    {
        UpscaleSettings from;
        string suggested;
        if (SelectedProfile != null)
        {
            var c = Dialogs.Dialogs.Choose("Новый профиль", "На основе чего создать новый общий профиль?", "Отмена", "Настройки по умолчанию", $"Копия «{SelectedProfile.Name}»");
            if (c <= 0) return;
            if (c == 2)
            {
                from = (IsProfileDirty && EditSettings != null ? EditSettings : SelectedProfile.Profile.Settings).Clone();
                suggested = "Копия — " + SelectedProfile.Name;
            }
            else { from = new UpscaleSettings(); suggested = "Мой профиль"; }
        }
        else { from = new UpscaleSettings(); suggested = "Мой профиль"; }

        var name = Dialogs.Dialogs.Input("Новый профиль", "Название профиля (например, «Anime4K для аниме-графики»):", suggested);
        if (string.IsNullOrWhiteSpace(name)) return;
        if (NameTaken(name, null) && !Dialogs.Dialogs.Confirm("Название уже используется", $"Профиль «{name}» уже существует. Создать ещё один с таким же названием?", "Создать")) return;
        try
        {
            var p = AppServices.Profiles.CreateShared(name.Trim(), from);
            IsProfileDirty = false;
            LoadProfiles(p.Id);
            AppServices.Toasts.Show("Профиль создан", p.Name, ToastKind.Success, seconds: 3);
        }
        catch (Exception ex)
        {
            Log.Error("Создание профиля", ex);
            Dialogs.Dialogs.Error("Не удалось создать профиль", ex.Message);
        }
    }

    [RelayCommand]
    private void RenameProfile()
    {
        var e = SelectedProfile;
        if (e == null || e.IsBuiltin) return;
        var name = Dialogs.Dialogs.Input("Переименовать профиль", "Новое название:", e.Name);
        if (string.IsNullOrWhiteSpace(name) || name.Trim() == e.Name) return;
        if (NameTaken(name, e.Profile.Id) && !Dialogs.Dialogs.Confirm("Название уже используется", $"Профиль «{name}» уже существует. Всё равно переименовать?", "Переименовать")) return;
        try
        {
            e.Profile.Name = name.Trim();
            AppServices.Profiles.Save(e.Profile);
            var keepDirty = IsProfileDirty ? EditSettings : null;
            LoadProfiles(e.Profile.Id);
            if (keepDirty != null) { EditSettings = keepDirty; OnProfileEdited(); }
        }
        catch (Exception ex) { Dialogs.Dialogs.Error("Не удалось переименовать профиль", ex.Message); }
    }

    [RelayCommand]
    private void DeleteProfile()
    {
        var e = SelectedProfile;
        if (e == null || e.IsBuiltin) return;
        int users = AppServices.Library.Games.Count(g => g.UpscaleProfileId == e.Profile.Id);
        var msg = $"Удалить профиль «{e.Name}»?" +
                  (users > 0 ? $"\n\nОн назначен {users} {Format.Plural(users, "игре", "играм", "играм")} — они будут использовать профиль по умолчанию." : "") +
                  (e.IsDefault ? "\n\nЭто профиль по умолчанию — вместо него будет использоваться встроенный." : "");
        if (!Dialogs.Dialogs.Confirm("Удалить профиль", msg, "Удалить", danger: true)) return;
        try
        {
            AppServices.Profiles.Delete(e.Profile);
            IsProfileDirty = false;
            LoadProfiles(-1);
            AppServices.Toasts.Show("Профиль удалён", e.Name, ToastKind.Info, seconds: 3);
        }
        catch (Exception ex) { Dialogs.Dialogs.Error("Не удалось удалить профиль", ex.Message); }
    }

    // ======================= Горячие клавиши =======================
    public bool HotkeysEnabled
    {
        get => S.HotkeysEnabled;
        set
        {
            if (S.HotkeysEnabled == value) return;
            S.HotkeysEnabled = value;
            SaveNow();
            AppServices.Runtime.ApplyHotkeys();
            OnPropertyChanged();
            ValidateHotkeys();
        }
    }

    private HotkeySet _editHotkeys = new();
    public ObservableCollection<HotkeyRow> HotkeyRows { get; } = new();
    [ObservableProperty] private string? _hotkeyConflicts;
    [ObservableProperty] private bool _hasHotkeyChanges;

    private void ResetHotkeyEditor(HotkeySet set)
    {
        _editHotkeys = set;
        HotkeyRows.Clear();
        foreach (var a in Enum.GetValues<HotkeyAction>()) HotkeyRows.Add(new HotkeyRow(a, set.Get(a), ValidateHotkeys));
        ValidateHotkeys();
    }

    /// <summary>Сочетания, которые сейчас зарегистрированы самим Fluo (их пробная регистрация вернёт «занято»).</summary>
    private static List<Hotkey> OwnRegistered()
    {
        var res = new List<Hotkey>();
        if (!S.HotkeysEnabled) return res;
        foreach (var a in Enum.GetValues<HotkeyAction>()) { var h = S.Hotkeys.Get(a); if (!h.IsEmpty && h.Enabled) res.Add(h); }
        foreach (var st in AppServices.Runtime.Running)
            if (st.Settings.UseCustomHotkeys)
                foreach (var a in Enum.GetValues<HotkeyAction>()) { var h = st.Settings.Hotkeys.Get(a); if (!h.IsEmpty && h.Enabled) res.Add(h); }
        return res;
    }

    /// <summary>Вызывается при изменении сочетания в HotkeyBox.</summary>
    public void OnHotkeyEdited() => ValidateHotkeys();

    /// <summary>
    /// Какие из сочетаний заняты другими программами. Если игры не запущены, собственные сочетания Fluo на миг снимаются,
    /// все проверяются пробной регистрацией и сразу регистрируются заново — так результат точен.
    /// Во время игры собственные (зарегистрированные) сочетания не проверяются, чтобы не мешать управлению.
    /// </summary>
    private HashSet<HotkeyRow> ProbeBusy()
    {
        var busy = new HashSet<HotkeyRow>();
        var candidates = HotkeyRows.Where(r => !r.Hotkey.IsEmpty && r.Hotkey.Enabled).ToList();
        if (candidates.Count == 0) return busy;
        try
        {
            if (AppServices.Runtime.Running.Count == 0)
            {
                AppServices.Hotkeys.UnregisterAll();
                try
                {
                    foreach (var r in candidates) if (!AppServices.Hotkeys.IsAvailable(r.Hotkey)) busy.Add(r);
                }
                finally { AppServices.Hotkeys.Apply(S.Hotkeys, S.HotkeysEnabled); }
            }
            else
            {
                var own = OwnRegistered();
                foreach (var r in candidates)
                    if (!own.Any(o => o.SameCombination(r.Hotkey)) && !AppServices.Hotkeys.IsAvailable(r.Hotkey)) busy.Add(r);
            }
        }
        catch (Exception ex) { Log.Warn("Проверка горячих клавиш: " + ex.Message); }
        return busy;
    }

    private void ValidateHotkeys()
    {
        var conflicts = _editHotkeys.InternalConflicts();
        var busy = ProbeBusy();
        foreach (var row in HotkeyRows)
        {
            var hk = row.Hotkey;
            string? warn = null;
            bool error = false;
            if (!hk.IsEmpty && hk.Enabled)
            {
                if (HotkeyRows.Any(o => o != row && o.Hotkey.Enabled && o.Hotkey.SameCombination(hk)))
                {
                    warn = "Это сочетание уже назначено другому действию.";
                    error = true;
                }
                else if (busy.Contains(row))
                {
                    warn = "Сочетание занято другой программой — Fluo не сможет его зарегистрировать.";
                    error = true;
                }
                else warn = hk.GameConflictWarning();
            }
            row.Warning = warn;
            row.IsError = error;
        }
        HotkeyConflicts = conflicts.Count > 0 ? string.Join("\n", conflicts) : null;
        HasHotkeyChanges = Enum.GetValues<HotkeyAction>().Any(a =>
        {
            var x = _editHotkeys.Get(a); var y = S.Hotkeys.Get(a);
            return x.Key != y.Key || x.Modifiers != y.Modifiers || x.Enabled != y.Enabled;
        });
    }

    [RelayCommand]
    private void ApplyHotkeys()
    {
        var conflicts = _editHotkeys.InternalConflicts();
        if (conflicts.Count > 0)
        {
            Dialogs.Dialogs.Error("Конфликт горячих клавиш", string.Join("\n", conflicts) + "\n\nНазначьте разные сочетания и повторите.");
            return;
        }
        S.Hotkeys = _editHotkeys.Clone();
        SaveNow();
        AppServices.Runtime.ApplyHotkeys(); // сам покажет уведомление, если какие-то сочетания заняты
        ValidateHotkeys();
        AppServices.Toasts.Show("Горячие клавиши применены", S.HotkeysEnabled ? null : "Глобальные горячие клавиши сейчас выключены.", ToastKind.Success, seconds: 3);
    }

    [RelayCommand] private void RevertHotkeys() => ResetHotkeyEditor(S.Hotkeys.Clone());

    [RelayCommand]
    private void ResetHotkeysToDefault()
    {
        ResetHotkeyEditor(new HotkeySet());
        AppServices.Toasts.Show("Восстановлены сочетания по умолчанию", "Нажмите «Применить», чтобы сохранить их.", ToastKind.Info, seconds: 4);
    }

    // ======================= Резервное копирование =======================
    public bool BackupIncludeScreenshots { get => S.BackupIncludeScreenshots; set => Set(S.BackupIncludeScreenshots, value, s => s.BackupIncludeScreenshots = value); }

    [ObservableProperty] private bool _isBackupBusy;
    [ObservableProperty] private string? _backupProgress;
    [ObservableProperty] private string? _backupReport;
    [ObservableProperty] private bool _backupReportOk;
    [ObservableProperty] private bool _canCancelBackup;
    private CancellationTokenSource? _backupCts;

    private static string EffectiveBackupFolder => string.IsNullOrWhiteSpace(S.AutoBackupFolder) ? AppPaths.BackupsDir : S.AutoBackupFolder!;

    [RelayCommand]
    private async Task CreateBackup()
    {
        if (IsBackupBusy) return;
        try { Directory.CreateDirectory(EffectiveBackupFolder); } catch { }
        var file = Dialogs.Dialogs.SaveFile("Сохранить резервную копию библиотеки", $"Резервная копия Fluo|*{BackupService.Extension}",
            $"Fluo-backup-{DateTime.Now:yyyyMMdd-HHmm}{BackupService.Extension}", EffectiveBackupFolder);
        if (file == null) return;
        if (!file.EndsWith(BackupService.Extension, StringComparison.OrdinalIgnoreCase)) file += BackupService.Extension;

        IsBackupBusy = true;
        CanCancelBackup = true;
        BackupReport = null;
        BackupProgress = "Подготовка…";
        _backupCts = new CancellationTokenSource();
        try
        {
            await AppServices.Backup.CreateAsync(file, S.BackupIncludeScreenshots, new Progress<string>(p => BackupProgress = p), _backupCts.Token);
            long size = new FileInfo(file).Length;
            BackupReportOk = true;
            BackupReport = $"Резервная копия создана и проверена: {file} ({Format.FileSize(size)}).";
            AppServices.Toasts.Show("Резервная копия создана", $"{Path.GetFileName(file)} · {Format.FileSize(size)}", ToastKind.Success, "Показать", () => Shell.ShowInExplorer(file));
        }
        catch (OperationCanceledException)
        {
            BackupReportOk = false;
            BackupReport = "Создание резервной копии отменено.";
        }
        catch (Exception ex)
        {
            Log.Error("Резервное копирование", ex);
            BackupReportOk = false;
            BackupReport = "Ошибка: " + ex.Message;
            Dialogs.Dialogs.Error("Не удалось создать резервную копию", ex.Message);
        }
        finally
        {
            IsBackupBusy = false;
            CanCancelBackup = false;
            BackupProgress = null;
            _backupCts?.Dispose();
            _backupCts = null;
        }
    }

    [RelayCommand]
    private void CancelBackup()
    {
        _backupCts?.Cancel();
        BackupProgress = "Отмена…";
    }

    private static string DescribeManifest(BackupManifest m)
    {
        long size = m.Files.Sum(f => f.Size);
        int shots = m.Files.Count(f => f.Path.StartsWith("Screenshots/", StringComparison.OrdinalIgnoreCase));
        int covers = m.Files.Count(f => f.Path.StartsWith("Covers/", StringComparison.OrdinalIgnoreCase));
        return $"Создана: {Format.Date(m.CreatedUtc)}\n" +
               $"Компьютер: {(string.IsNullOrEmpty(m.Machine) ? "—" : m.Machine)}\n" +
               $"Версия Fluo: {(string.IsNullOrEmpty(m.AppVersion) ? "—" : m.AppVersion)}\n" +
               $"Игр в библиотеке: {m.Games}\n" +
               $"Файлов: {m.Files.Count} ({Format.FileSize(size)}) · обложек: {covers} · скриншотов: {(shots > 0 ? shots.ToString() : "не включены")}";
    }

    private async Task<(string? path, VerifyReport? report)> PickAndVerifyAsync(string title)
    {
        var file = Dialogs.Dialogs.PickFile(title, $"Резервная копия Fluo|*{BackupService.Extension}|Все файлы|*.*",
            Directory.Exists(EffectiveBackupFolder) ? EffectiveBackupFolder : null);
        if (file == null) return (null, null);
        IsBackupBusy = true;
        CanCancelBackup = true;
        BackupReport = null;
        BackupProgress = "Проверка целостности архива…";
        _backupCts = new CancellationTokenSource();
        try
        {
            var rep = await AppServices.Backup.VerifyAsync(file, _backupCts.Token);
            BackupReportOk = rep.Ok;
            BackupReport = rep.Ok
                ? $"Архив в порядке: проверено файлов — {rep.FilesChecked}, контрольные суммы совпадают, база данных цела.\n{DescribeManifest(rep.Manifest!)}"
                : "Архив повреждён или не подходит:\n• " + string.Join("\n• ", rep.Errors.Take(8)) + (rep.Errors.Count > 8 ? $"\n…и ещё {rep.Errors.Count - 8}" : "");
            return (file, rep);
        }
        catch (OperationCanceledException)
        {
            BackupReportOk = false;
            BackupReport = "Проверка отменена.";
            return (null, null);
        }
        catch (Exception ex)
        {
            BackupReportOk = false;
            BackupReport = "Ошибка проверки: " + ex.Message;
            return (null, null);
        }
        finally
        {
            IsBackupBusy = false;
            CanCancelBackup = false;
            BackupProgress = null;
            _backupCts?.Dispose();
            _backupCts = null;
        }
    }

    [RelayCommand]
    private async Task VerifyBackup()
    {
        if (IsBackupBusy) return;
        var (file, rep) = await PickAndVerifyAsync("Выберите резервную копию для проверки");
        if (file == null || rep == null) return;
        if (rep.Ok) Dialogs.Dialogs.Info("Резервная копия в порядке", BackupReport ?? "");
        else Dialogs.Dialogs.Error("Резервная копия повреждена", BackupReport ?? "");
    }

    [RelayCommand]
    private async Task RestoreBackup()
    {
        if (IsBackupBusy) return;
        if (AppServices.Runtime.HasRunning)
        {
            Dialogs.Dialogs.Error("Есть запущенные игры", "Закройте запущенные игры перед восстановлением из резервной копии.");
            return;
        }
        var (file, rep) = await PickAndVerifyAsync("Выберите резервную копию для восстановления");
        if (file == null || rep == null) return;
        if (!rep.Ok)
        {
            Dialogs.Dialogs.Error("Восстановление невозможно", (BackupReport ?? "") + "\n\nТекущие данные не изменены.");
            return;
        }
        var m = rep.Manifest!;
        var ok = Dialogs.Dialogs.Confirm("Восстановить библиотеку из резервной копии?",
            DescribeManifest(m) + "\n\n" +
            "ВНИМАНИЕ: текущие данные библиотеки Fluo (база игр, время, оценки, коллекции, настройки, профили масштабирования, обложки, баннеры и скриншоты) будут заменены данными из этой копии.\n\n" +
            "Прежние данные не удаляются — они будут сохранены в папке «_before_restore_…» внутри папки данных Fluo.\n" +
            "Файлы и папки самих игр не затрагиваются.\n\n" +
            "После восстановления Fluo автоматически перезапустится.",
            "Восстановить", danger: true);
        if (!ok) return;

        IsBackupBusy = true;
        BackupProgress = "Восстановление данных…";
        try
        {
            _saveTimer?.Stop(); // отложенное сохранение настроек не должно перезаписать восстановленные
            var safety = await Task.Run(() => AppServices.Backup.Restore(file));
            // Загружаем восстановленные настройки в память: при закрытии приложение сохранит именно их
            AppServices.Settings.Load();
            try { AppServices.MetaQueue.Dispose(); } catch { }
            Log.Info("Восстановление завершено, перезапуск. Прежние данные: " + safety);
            Dialogs.Dialogs.Info("Восстановление завершено", $"Библиотека восстановлена. Прежние данные сохранены в:\n{safety}\n\nFluo будет перезапущен.");
            RestartApp();
        }
        catch (Exception ex)
        {
            Log.Error("Восстановление из резервной копии", ex);
            BackupReportOk = false;
            BackupReport = "Ошибка восстановления: " + ex.Message;
            Dialogs.Dialogs.Error("Не удалось восстановить библиотеку", ex.Message + "\n\nТекущие данные возвращены на место. Подробности — в журнале.");
        }
        finally
        {
            IsBackupBusy = false;
            BackupProgress = null;
        }
    }

    /// <summary>
    /// Перезапуск: новый экземпляр стартует с небольшой задержкой, чтобы текущий успел освободить
    /// мьютекс единственного экземпляра (иначе новый процесс просто активирует старое окно и закроется).
    /// </summary>
    private static void RestartApp()
    {
        try
        {
            var exe = Environment.ProcessPath;
            if (!string.IsNullOrEmpty(exe))
            {
                // Новый экземпляр с --restart дождётся освобождения мьютекса единственного экземпляра
                Process.Start(new ProcessStartInfo(exe, "--restart") { UseShellExecute = false, WorkingDirectory = AppPaths.AppDir });
            }
        }
        catch (Exception ex) { Log.Warn("Перезапуск: " + ex.Message); }
        Application.Current.Shutdown();
    }

    public bool AutoBackupEnabled { get => S.AutoBackupEnabled; set => Set(S.AutoBackupEnabled, value, s => s.AutoBackupEnabled = value); }
    public int AutoBackupIntervalDays { get => S.AutoBackupIntervalDays; set => Set(S.AutoBackupIntervalDays, Math.Clamp(value, 1, 365), s => s.AutoBackupIntervalDays = Math.Clamp(value, 1, 365)); }
    public int AutoBackupKeep { get => S.AutoBackupKeep; set => Set(S.AutoBackupKeep, Math.Clamp(value, 1, 100), s => s.AutoBackupKeep = Math.Clamp(value, 1, 100)); }
    public string AutoBackupFolderText => EffectiveBackupFolder;
    public bool IsDefaultBackupFolder => string.IsNullOrWhiteSpace(S.AutoBackupFolder);
    public string LastAutoBackupText => S.LastAutoBackupUtc is DateTime d ? Format.Date(d) : "ещё не выполнялось";

    [RelayCommand]
    private void BrowseBackupFolder()
    {
        var f = Dialogs.Dialogs.PickFolder("Папка для автоматических резервных копий", EffectiveBackupFolder);
        if (f == null) return;
        S.AutoBackupFolder = string.Equals(f.TrimEnd('\\'), AppPaths.BackupsDir.TrimEnd('\\'), StringComparison.OrdinalIgnoreCase) ? null : f;
        SaveNow();
        OnPropertyChanged(nameof(AutoBackupFolderText));
        OnPropertyChanged(nameof(IsDefaultBackupFolder));
    }

    [RelayCommand]
    private void ResetBackupFolder()
    {
        S.AutoBackupFolder = null;
        SaveNow();
        OnPropertyChanged(nameof(AutoBackupFolderText));
        OnPropertyChanged(nameof(IsDefaultBackupFolder));
    }

    [RelayCommand]
    private void OpenBackupFolder()
    {
        try { Directory.CreateDirectory(EffectiveBackupFolder); } catch { }
        Shell.OpenFolder(EffectiveBackupFolder);
    }

    // ======================= Статистика =======================
    public int StatsTopGenres { get => S.StatsTopGenres; set => Set(S.StatsTopGenres, Math.Clamp(value, 3, 30), s => s.StatsTopGenres = Math.Clamp(value, 3, 30)); }
    public bool StatsIncludeHidden { get => S.StatsIncludeHidden; set => Set(S.StatsIncludeHidden, value, s => s.StatsIncludeHidden = value); }
    public int StatsMonths { get => S.StatsMonths; set => Set(S.StatsMonths, Math.Clamp(value, 3, 36), s => s.StatsMonths = Math.Clamp(value, 3, 36)); }

    // ======================= Данные и о программе =======================
    public string DataFolder => AppPaths.DataRoot;
    public string LogsFolder => AppPaths.LogsDir;
    public bool IsPortable => AppPaths.IsPortable;
    public string PortableText => AppPaths.IsPortable
        ? "Портативный режим включён: рядом с Fluo.exe найден файл portable.txt, поэтому все данные хранятся в папке Data рядом с программой."
        : "Чтобы включить портативный режим, создайте пустой файл portable.txt рядом с Fluo.exe — тогда данные будут храниться в папке Data рядом с программой. Существующие данные при этом не переносятся автоматически: перенесите их через резервную копию.";
    public string AppFolder => AppPaths.AppDir;
    public string Version => "Fluo " + (typeof(SettingsViewModel).Assembly.GetName().Version?.ToString(3) ?? "1.0.0");
    public string RuntimeInfo => $".NET {Environment.Version} · {(Environment.Is64BitProcess ? "x64" : "x86")} · {Environment.OSVersion.VersionString}";

    public IReadOnlyList<LicenseInfo> Licenses { get; } = new[]
    {
        new LicenseInfo("AMD FidelityFX Super Resolution 1.0", "MIT", "Алгоритм масштабирования FSR (EASU + RCAS)", "https://github.com/GPUOpen-Effects/FidelityFX-FSR"),
        new LicenseInfo("Anime4K", "MIT", "Шейдеры апскейла аниме-графики", "https://github.com/bloc97/Anime4K"),
        new LicenseInfo("Vortice.Windows", "MIT", "Обёртки Direct3D 11 / DXGI для .NET", "https://github.com/amerkoleci/Vortice.Windows"),
        new LicenseInfo("Microsoft.Data.Sqlite / SQLitePCLRaw", "MIT / Apache-2.0", "Доступ к SQLite из .NET", "https://github.com/dotnet/efcore"),
        new LicenseInfo("SQLite", "Public domain", "Локальная база данных библиотеки", "https://www.sqlite.org/copyright.html"),
        new LicenseInfo("CommunityToolkit.Mvvm", "MIT", "MVVM-инфраструктура интерфейса", "https://github.com/CommunityToolkit/dotnet"),
        new LicenseInfo("Данные VNDB", "ODbL / условия VNDB", "Метаданные визуальных новелл © VNDB.org и участники", "https://vndb.org/d17"),
    };

    [RelayCommand] private void OpenDataFolder() => Shell.OpenFolder(AppPaths.DataRoot);
    [RelayCommand] private void OpenLogsFolder() { Directory.CreateDirectory(AppPaths.LogsDir); Shell.OpenFolder(AppPaths.LogsDir); }
    [RelayCommand] private void OpenAppFolder() => Shell.OpenFolder(AppPaths.AppDir);
    [RelayCommand] private void OpenVndb() => Shell.OpenUrl("https://vndb.org");
    [RelayCommand] private void OpenUrl(string? url) { if (!string.IsNullOrWhiteSpace(url)) Shell.OpenUrl(url!); }

    [RelayCommand]
    private void CopyDataPath()
    {
        try
        {
            Clipboard.SetText(AppPaths.DataRoot);
            AppServices.Toasts.Show("Путь скопирован", AppPaths.DataRoot, ToastKind.Success, seconds: 2);
        }
        catch { }
    }

    /// <summary>Обновить вычисляемые значения при повторном показе страницы.</summary>
    public void OnShown()
    {
        HookSync();
        LoadPaths();
        UpdatePrefixPreview();
        RefreshLocaleTools();
        OnPropertyChanged(nameof(LastAutoBackupText));
        OnPropertyChanged(nameof(LinkedGamesCount));
        OnPropertyChanged(nameof(CoverWidth));
        OnPropertyChanged(nameof(CoverWidthText));
        OnPropertyChanged(nameof(UnavailableAlgorithmsCount));
        if (!IsProfileDirty) LoadProfiles();
        if (!HasHotkeyChanges) ResetHotkeyEditor(S.Hotkeys.Clone()); else ValidateHotkeys();
    }
}
