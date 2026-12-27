using System.Collections.ObjectModel;
using System.IO;
using System.Windows;
using System.Windows.Media.Imaging;
using CommunityToolkit.Mvvm.ComponentModel;
using CommunityToolkit.Mvvm.Input;
using Fluo.App.Services;
using Fluo.Core;
using Fluo.Core.Library;
using Fluo.Core.Models;
using Fluo.Core.Stats;
using Fluo.Core.Vndb;

namespace Fluo.App.ViewModels;

public sealed record InfoRow(string Label, string Value, string? Url = null)
{
    public bool IsLink => Url != null;
}

public sealed class TagView
{
    public VnTag Tag { get; init; } = null!;
    public string Name => Tag.Name;
    public double Rating => Tag.Rating;
    public bool IsSpoiler => Tag.Spoiler > 0;
    public double Weight => Math.Clamp(Tag.Rating / 3.0, 0.25, 1.0);
    public string Tooltip => $"{Tag.Name}\nВес: {Tag.Rating:0.0} / 3" + (Tag.Spoiler > 0 ? $"\nСпойлер (уровень {Tag.Spoiler})" : "");
    public string Url => $"https://vndb.org/{Tag.Id}";
}

public sealed record TagGroup(string Name, List<TagView> Tags);

public sealed record CharacterInfoRow(string Label, string Value, string? Url = null, bool IsAlt = false)
{
    public bool IsLink => Url != null;
}

public sealed partial class CharacterItem : ObservableObject
{
    public VnCharacter Ch { get; }
    private readonly bool _showSpoilers;
    private BitmapSource? _portrait;
    private bool _loadingPortrait;

    [ObservableProperty] private bool _showTranslated;
    [ObservableProperty] private string? _translatedDescription;
    [ObservableProperty] private bool _isTranslating;

    public CharacterItem(VnCharacter ch, bool showSpoilers)
    {
        Ch = ch;
        _showSpoilers = showSpoilers;
        Description = VndbMarkup.ToPlainText(ch.Description, hideSpoilers: !showSpoilers);
        InfoRows = BuildInfoRows(ch, showSpoilers);
        if (TranslateAvailable && Description is { Length: > 0 } d && AppServices.Translator.GetCached(d) is { } cached)
            _translatedDescription = cached;
    }

    public string Id => Ch.Id;
    public string Name => Ch.Name;
    public string? Original => !string.IsNullOrWhiteSpace(Ch.Original) && Ch.Original != Ch.Name ? Ch.Original : null;
    public string Url => $"https://vndb.org/{Ch.Id}";
    public string RoleName => Ch.Role switch
    {
        "main" => "Главный герой",
        "primary" => "Главный персонаж",
        "side" => "Второстепенный",
        "appears" => "Эпизодический",
        _ => Ch.Role,
    };
    public bool IsMainRole => Ch.Role is "main" or "primary";
    public bool IsSpoiler => Ch.Spoiler > 0;
    public string SpoilerBadge => Ch.Spoiler >= 2 ? "Сильный спойлер" : "Спойлер";
    public bool IsNsfwPortrait => AppServices.Settings.Current.BlurNsfwCovers && Ch.ImageSexual >= 1.0;
    public bool HasImage => !string.IsNullOrWhiteSpace(Ch.ImageUrl);

    private string? EffectiveSex => _showSpoilers ? (Ch.SexSpoiler ?? Ch.Sex) : Ch.Sex;
    public string? SexGlyph => EffectiveSex switch { "f" => "♀", "m" => "♂", "b" => "⚥", _ => null };
    public string? SexTooltip => EffectiveSex switch { "f" => "Женский", "m" => "Мужской", "b" => "Оба", "a" => "Бесполый", _ => null };
    public bool IsFemale => EffectiveSex == "f";
    public bool IsMale => EffectiveSex == "m";
    public string? BloodTypeText => string.IsNullOrWhiteSpace(Ch.BloodType) ? null : Ch.BloodType.ToUpperInvariant();
    public string? BloodTypeTooltip => BloodTypeText != null ? $"Группа крови: {BloodTypeText}" : null;

    public string Initials
    {
        get
        {
            var words = Name.Split(' ', StringSplitOptions.RemoveEmptyEntries);
            if (words.Length == 0) return "?";
            if (words.Length == 1) return words[0][..Math.Min(2, words[0].Length)].ToUpperInvariant();
            return ("" + char.ToUpperInvariant(words[0][0]) + char.ToUpperInvariant(words[1][0]));
        }
    }

    public List<CharacterInfoRow> InfoRows { get; }
    public bool HasInfoRows => InfoRows.Count > 0;

    public string? Description { get; }
    public bool HasDescription => !string.IsNullOrWhiteSpace(Description);
    public string? DescriptionShown => ShowTranslated && TranslatedDescription != null ? TranslatedDescription : Description;
    public bool TranslateAvailable => AppServices.Settings.Current.TranslateEnabled && HasDescription;
    public string TranslateButtonText => IsTranslating ? "Перевод…" : ShowTranslated ? "Оригинал" : "Перевести";

    partial void OnShowTranslatedChanged(bool value) { OnPropertyChanged(nameof(DescriptionShown)); OnPropertyChanged(nameof(TranslateButtonText)); }
    partial void OnTranslatedDescriptionChanged(string? value) { OnPropertyChanged(nameof(DescriptionShown)); }
    partial void OnIsTranslatingChanged(bool value) { OnPropertyChanged(nameof(TranslateButtonText)); }

    [RelayCommand]
    private async Task ToggleTranslate()
    {
        if (ShowTranslated) { ShowTranslated = false; return; }
        if (string.IsNullOrWhiteSpace(Description) || IsTranslating) return;
        var cached = AppServices.Translator.GetCached(Description);
        if (cached != null) { TranslatedDescription = cached; ShowTranslated = true; return; }
        IsTranslating = true;
        try
        {
            var text = Description;
            TranslatedDescription = await Task.Run(() => AppServices.Translator.TranslateAsync(text, CancellationToken.None));
            ShowTranslated = true;
        }
        catch (Exception ex)
        {
            AppServices.Toasts.Show("Не удалось перевести описание", ex.Message, ToastKind.Warning);
        }
        finally { IsTranslating = false; }
    }

    private static readonly (string Group, string Label)[] TraitGroupOrder =
    {
        ("Hair", "Волосы"),
        ("Eyes", "Глаза"),
        ("Body", "Телосложение"),
        ("Clothes", "Одежда"),
        ("Items", "Предметы"),
        ("Personality", "Характер"),
        ("Role", "Роль"),
        ("Engages in", "Занятия"),
        ("Subject of", "Связано с"),
        ("Engages in (Sexual)", "Откровенное (занятия)"),
        ("Subject of (Sexual)", "Откровенное (связано с)"),
    };

    private static bool IsSexualGroup(string? group) =>
        !string.IsNullOrEmpty(group) && group.Contains("Sexual", StringComparison.OrdinalIgnoreCase);

    private static int GroupSortIndex(string group)
    {
        for (int i = 0; i < TraitGroupOrder.Length; i++)
            if (string.Equals(TraitGroupOrder[i].Group, group, StringComparison.OrdinalIgnoreCase)) return i;
        return TraitGroupOrder.Length;
    }

    private static string GroupLabel(string group)
    {
        foreach (var (g, l) in TraitGroupOrder)
            if (string.Equals(g, group, StringComparison.OrdinalIgnoreCase)) return l;
        return group;
    }

    private static List<CharacterInfoRow> BuildInfoRows(VnCharacter ch, bool showSpoilers)
    {
        var raw = new List<(string Label, string Value, string? Url)>();
        bool showEro = AppServices.Settings.Current.ShowEroTags;

        if (ch.Aliases.Count > 0)
            raw.Add(("Псевдонимы", string.Join("\n", ch.Aliases), null));

        if (ch.Age is int age)
            raw.Add(("Возраст", age.ToString(), null));

        var meas = new List<string>();
        if (ch.Height is int h) meas.Add($"Рост: {h} см");
        if (ch.Weight is int w) meas.Add($"Вес: {w} кг");
        if (ch.Bust != null || ch.Waist != null || ch.Hips != null)
        {
            var bwh = $"Грудь-Талия-Бёдра: {ch.Bust?.ToString() ?? "?"}-{ch.Waist?.ToString() ?? "?"}-{ch.Hips?.ToString() ?? "?"} см";
            if (!string.IsNullOrWhiteSpace(ch.Cup)) bwh += $" ({ch.Cup})";
            meas.Add(bwh);
        }
        if (meas.Count > 0)
            raw.Add(("Параметры", string.Join(", ", meas), null));

        if (ch.Birthday is { Length: >= 2 } b && b[0] >= 1 && b[0] <= 12 && b[1] >= 1 && b[1] <= 31)
            raw.Add(("День рождения", $"{b[1]} {MonthGenitive(b[0])}", null));

        var grouped = ch.Traits
            .Where(t => (showSpoilers || t.Spoiler == 0) && (showEro || !IsSexualGroup(t.Group)))
            .GroupBy(t => string.IsNullOrWhiteSpace(t.Group) ? "Прочее" : t.Group!, StringComparer.OrdinalIgnoreCase)
            .OrderBy(g => GroupSortIndex(g.Key))
            .ThenBy(g => g.Key, StringComparer.OrdinalIgnoreCase);

        foreach (var g in grouped)
        {
            var vals = g
                .OrderBy(t => t.Name, StringComparer.OrdinalIgnoreCase)
                .Select(t => t.Spoiler > 0 ? t.Name + " ⚠" : t.Name)
                .Distinct()
                .ToList();
            if (vals.Count > 0)
                raw.Add((GroupLabel(g.Key), string.Join(", ", vals), null));
        }

        if (ch.VoiceActors.Count > 0)
        {
            if (ch.VoiceActors.Count == 1)
            {
                var va = ch.VoiceActors[0];
                var label = string.IsNullOrWhiteSpace(va.Note) ? va.Name : $"{va.Name} ({va.Note})";
                raw.Add(("Озвучка", label, $"https://vndb.org/{va.StaffId}"));
            }
            else
            {
                var names = ch.VoiceActors.Select(va => string.IsNullOrWhiteSpace(va.Note) ? va.Name : $"{va.Name} ({va.Note})");
                raw.Add(("Озвучка", string.Join(", ", names), $"https://vndb.org/{ch.VoiceActors[0].StaffId}"));
            }
        }

        var rows = new List<CharacterInfoRow>(raw.Count);
        for (int i = 0; i < raw.Count; i++)
            rows.Add(new CharacterInfoRow(raw[i].Label, raw[i].Value, raw[i].Url, IsAlt: i % 2 == 1));
        return rows;
    }

    private static string MonthGenitive(int m) => m switch
    {
        1 => "января", 2 => "февраля", 3 => "марта", 4 => "апреля", 5 => "мая", 6 => "июня",
        7 => "июля", 8 => "августа", 9 => "сентября", 10 => "октября", 11 => "ноября", 12 => "декабря", _ => m.ToString(),
    };

    public BitmapSource? Portrait
    {
        get
        {
            if (_portrait == null && !_loadingPortrait && HasImage)
            {
                _loadingPortrait = true;
                var cacheDir = System.IO.Path.Combine(AppPaths.CacheDir, "Characters");
                _ = Task.Run(async () =>
                {
                    var bmp = await ImageLoader.LoadCachedRemoteAsync(Ch.ImageUrl, cacheDir, Ch.Id, 480);
                    Application.Current?.Dispatcher.BeginInvoke(() => { _portrait = bmp; OnPropertyChanged(nameof(Portrait)); });
                });
            }
            return _portrait;
        }
    }
}

public sealed record CharacterGroup(string Name, List<CharacterItem> Items);

public sealed partial class ScreenshotItem : ObservableObject
{
    public Screenshot Shot { get; }
    private BitmapSource? _thumb;
    private bool _loading;
    public ScreenshotItem(Screenshot s) => Shot = s;
    public string Path => Shot.FullPath;
    public string DateText => Shot.CreatedUtc.ToLocalTime().ToString("d MMM yyyy, HH:mm", Format.Ru);
    public string Info => $"{Shot.Width}×{Shot.Height} · {Format.FileSize(Shot.FileSize)} · {SourceName}";
    public string SourceName => Shot.Source switch
    {
        "hotkey" => "горячая клавиша", "overlay" => "оверлей", "import" => "импорт", "upscaled" => "масштабированный кадр", _ => "вручную",
    };
    public BitmapSource? Thumb
    {
        get
        {
            if (_thumb == null && !_loading)
            {
                _loading = true;
                _ = Task.Run(async () =>
                {
                    var b = await ImageLoader.LoadAsync(Path, 400);
                    Application.Current.Dispatcher.Invoke(() => { _thumb = b; OnPropertyChanged(nameof(Thumb)); });
                });
            }
            return _thumb;
        }
    }
}

public sealed record SyncRowView(string Name, string Local, string Server, string State, string BrushKey)
{
    public System.Windows.Media.Brush StateBrush => (System.Windows.Media.Brush)Application.Current.FindResource(BrushKey);
}

public sealed class SessionRow
{
    public PlaySession S { get; init; } = null!;
    public string DateText => S.StartUtc.ToLocalTime().ToString("d MMMM yyyy", Format.Ru);
    public string TimeText => S.StartUtc.ToLocalTime().ToString("HH:mm") + " – " + (S.EndUtc?.ToLocalTime().ToString("HH:mm") ?? (S.State == SessionState.Running ? "идёт" : "?"));
    public string DurationText => Format.Duration(S.DurationSeconds);
    public string CharsText
    {
        get
        {
            if (S.CharsRead <= 0) return "";
            var c = S.CharsRead.ToString("N0", Format.Ru) + " симв.";
            if (S.DurationSeconds >= 30)
            {
                var cph = (int)Math.Round(S.CharsRead * 3600.0 / S.DurationSeconds);
                return $"{c} · {cph.ToString("N0", Format.Ru)} симв/ч";
            }
            return c;
        }
    }
    public string StateText => S.State switch
    {
        SessionState.Running => "Идёт сейчас",
        SessionState.Recovered => "Восстановлена после сбоя",
        _ => "",
    };
    public double Bar { get; init; }
}

/// <summary>Страница игры.</summary>
public sealed partial class GameDetailViewModel : ObservableObject
{
    public Game Game { get; }
    public GameItem Item { get; }

    [ObservableProperty] private string _tab = "description";
    [ObservableProperty] private BitmapSource? _banner;
    [ObservableProperty] private GameRunState? _runState;
    [ObservableProperty] private bool _showSpoilers;
    [ObservableProperty] private bool _screenshotsNewestFirst = true;
    [ObservableProperty] private string _newGenre = "";
    [ObservableProperty] private string? _reviewText;

    public ObservableCollection<ScreenshotItem> Screenshots { get; } = new();
    public ObservableCollection<SessionRow> Sessions { get; } = new();
    public LaunchSettingsModel Launch { get; }
    public UpscaleSettingsModel Upscale { get; }

    public static IReadOnlyList<Opt<GameStatus>> StatusOptions { get; } =
        Enum.GetValues<GameStatus>().Select(s => new Opt<GameStatus>(s, StatisticsService.StatusName(s))).ToList();

    public GameDetailViewModel(Game g)
    {
        Game = g;
        Item = new GameItem(g);
        _reviewText = g.UserReview;
        _vndbNotesText = g.VndbNotes;
        _notesBaseline = g.VndbNotes;
        _showSpoilers = !AppServices.Settings.Current.HideSpoilerTags;
        AppServices.Sync.Changed += OnSyncChanged;
        if (TranslateAvailable && AppServices.Settings.Current.TranslateAuto) _ = TranslateAsync(interactive: false);
        else if (TranslateAvailable && Game.Meta?.Description is { } d && AppServices.Translator.GetCached(d) is { } c) TranslatedDescription = c;
        Launch = new LaunchSettingsModel(g);
        Upscale = new UpscaleSettingsModel(g);
        AppServices.Library.GameUpdated += OnGameUpdated;
        AppServices.Screenshots.Changed += OnScreenshotsChanged;
        AppServices.Runtime.Running.CollectionChanged += OnRunningChanged;
        AppServices.Sessions.SessionEnded += OnSessionEnded;
        RunState = AppServices.Runtime.StateOf(g.Id);
        _ = LoadBannerAsync();
        LoadScreenshots();
        LoadSessions();
        _ = LoadDiskSizeAsync();
    }

    public void Detach()
    {
        AppServices.Library.GameUpdated -= OnGameUpdated;
        AppServices.Screenshots.Changed -= OnScreenshotsChanged;
        AppServices.Runtime.Running.CollectionChanged -= OnRunningChanged;
        AppServices.Sessions.SessionEnded -= OnSessionEnded;
        AppServices.Sync.Changed -= OnSyncChanged;
        _trCts?.Cancel();
        _charCts?.Cancel();
        // Несохранённые Notes VNDB сохраняем при уходе со страницы, чтобы текст не потерялся
        if (VndbNotesDirty) SaveVndbNotes();
    }

    private string? _notesBaseline;

    private void OnSyncChanged() => Application.Current?.Dispatcher.BeginInvoke(RefreshSync);

    // ---------------- Блок состояния VNDB ----------------
    public bool VndbAccountConnected => AppServices.Sync.IsConnected;
    public bool ShowSyncBlock => HasVndb;
    public bool SyncReady => VndbAccountConnected && AppServices.Settings.Current.VndbInitialSyncDone;
    public bool IsRemovedFromVndbList => AppServices.Sync.IsRemoved(Game.Id);
    public List<SyncRowView> SyncRows
    {
        get
        {
            var rows = AppServices.Sync.GetGameInfo(Game).Select(f => new SyncRowView(
                SyncFields.Name(f.Field),
                f.Field switch
                {
                    SyncFields.Status => StatisticsService.StatusName(Game.Status) + " → " + VndbSyncService.VndbStatusName(f.LocalValue),
                    SyncFields.Notes => string.IsNullOrEmpty(Game.VndbNotes) ? "(пусто)" : $"{Game.VndbNotes!.Length} симв.",
                    _ => VndbSyncService.Display(f.Field, f.LocalValue),
                },
                f.Field == SyncFields.Notes
                    ? (f.ServerValue == null ? "—" : f.ServerValue.Length == 0 ? "(пусто)" : $"{f.ServerValue.Length} симв.")
                    : f.ServerValue == null ? "—" : VndbSyncService.Display(f.Field, f.ServerValue),
                VndbSyncService.StateName(f.State) + (f.State == FieldSyncState.Error && f.Error != null ? ": " + f.Error : ""),
                VndbUi.StateBrush(f.State))).ToList();
            rows.Add(new SyncRowView("Игровое время", "Игровое время в лаунчере: " + Format.Duration(Game.TotalSeconds), "—",
                "Синхронизация игрового времени с VNDB не поддерживается напрямую", "MutedBrush"));
            return rows;
        }
    }

    public string SyncSummary
    {
        get
        {
            if (!VndbAccountConnected) return "Аккаунт VNDB не подключён — данные хранятся только локально";
            if (!AppServices.Settings.Current.VndbInitialSyncDone) return "Ожидает первичной синхронизации аккаунта";
            if (IsRemovedFromVndbList) return "Запись удалена из списка VNDB — синхронизация приостановлена";
            var info = AppServices.Sync.GetGameInfo(Game);
            if (info.Any(i => i.State == FieldSyncState.Conflict)) return VndbSyncService.StateName(FieldSyncState.Conflict);
            if (info.Any(i => i.State == FieldSyncState.Error)) return VndbSyncService.StateName(FieldSyncState.Error);
            if (info.Any(i => i.State == FieldSyncState.Running)) return VndbSyncService.StateName(FieldSyncState.Running);
            if (info.Any(i => i.State == FieldSyncState.Pending)) return VndbSyncService.StateName(FieldSyncState.Pending) + (AppServices.Sync.IsOffline ? " (нет соединения)" : "");
            if (info.Any(i => i.State == FieldSyncState.Unknown)) return VndbSyncService.StateName(FieldSyncState.Unknown);
            return VndbSyncService.StateName(FieldSyncState.Synced);
        }
    }

    public string LastSyncText
    {
        get
        {
            var last = AppServices.Sync.GetGameInfo(Game).Max(i => i.SyncedUtc);
            return last == null ? "Последняя успешная синхронизация: —" : "Последняя успешная синхронизация: " + Format.Date(last);
        }
    }

    public bool HasSyncConflicts => AppServices.Sync.GetGameInfo(Game).Any(i => i.State == FieldSyncState.Conflict);

    private void RefreshSync()
    {
        foreach (var p in new[] { nameof(SyncRows), nameof(SyncSummary), nameof(LastSyncText), nameof(HasSyncConflicts), nameof(VndbAccountConnected),
                     nameof(SyncReady), nameof(IsRemovedFromVndbList), nameof(VndbNotesHint) })
            OnPropertyChanged(p);
    }

    [RelayCommand]
    private async Task SyncNow()
    {
        if (!SyncReady) { VndbUi.OpenAccountSettings(); return; }
        AppServices.Sync.RetryFailed();
        await AppServices.Sync.ProcessAsync(full: true, CancellationToken.None, manual: true);
        RefreshSync();
    }

    [RelayCommand] private void SyncDetails() => VndbUi.ShowGameDetails(Game);
    [RelayCommand] private void ResolveConflicts() => VndbUi.ShowReview();
    [RelayCommand] private Task DeleteFromVndbList() => VndbUi.DeleteEntryAsync(Game);
    [RelayCommand] private void ResumeVndbSync() => AppServices.Sync.ResetGame(Game);
    [RelayCommand] private void ConnectVndb() => VndbUi.OpenAccountSettings();

    private void OnRunningChanged(object? s, System.Collections.Specialized.NotifyCollectionChangedEventArgs e)
    {
        RunState = AppServices.Runtime.StateOf(Game.Id);
        OnPropertyChanged(nameof(IsRunning));
        OnPropertyChanged(nameof(PlayText));
    }

    private void OnSessionEnded(Fluo.Core.Launch.GameSession s)
    {
        if (s.Game.Id != Game.Id) return;
        Application.Current.Dispatcher.BeginInvoke(() => { LoadSessions(); RefreshAll(); });
    }

    private void OnGameUpdated(Game g)
    {
        if (g.Id != Game.Id) return;
        Application.Current.Dispatcher.BeginInvoke(() =>
        {
            Item.Refresh(true);
            _ = LoadBannerAsync();
            // Notes изменены не на этой странице (например, принято значение с VNDB) — обновляем поле, если пользователь его не редактирует
            if ((VndbNotesText ?? "").Replace("\r\n", "\n") == (_notesBaseline ?? "")) VndbNotesText = Game.VndbNotes;
            _notesBaseline = Game.VndbNotes;
            if (_charactersBuilt || Tab == "characters") RebuildCharacters();
            RefreshAll();
        });
    }

    private void OnScreenshotsChanged(long gameId)
    {
        if (gameId == Game.Id) Application.Current.Dispatcher.BeginInvoke(LoadScreenshots);
    }

    private void RefreshAll()
    {
        OnPropertyChanged(string.Empty);
    }

    private async Task LoadBannerAsync()
    {
        var path = AppPaths.FromStoragePath(Game.BannerPath) ?? AppPaths.FromStoragePath(Game.CoverPath);
        Banner = await ImageLoader.LoadAsync(path, 1600);
    }

    // ---------------- Заголовок ----------------
    public string Title => Game.DisplayTitle;
    public string? AltTitle => Game.Meta?.AltTitle is { } a && a != Title ? a : null;
    public string Subtitle => string.Join("  ·  ", new[]
    {
        Game.Meta?.Developers.FirstOrDefault(), Game.Year?.ToString(), Game.Engine is { } e && e != "Неизвестно" ? e : null,
    }.Where(x => !string.IsNullOrEmpty(x)));
    /// <summary>Строка под студией: выбранный релиз VNDB — язык, Relation, переводчик.</summary>
    public string ReleaseLine
    {
        get
        {
            var parts = new List<string>();
            if (Game.Release is { } r)
            {
                parts.Add(Fluo.App.Dialogs.ReleasePickerDialog.LanguagesText(r));
                parts.Add(Fluo.App.Dialogs.ReleasePickerDialog.RelationName(r.Rtype));
            }
            if (Game.Translators.Count > 0) parts.Add("Переводчик: " + string.Join(", ", Game.Translators));
            return string.Join("  ·  ", parts);
        }
    }
    public bool HasReleaseLine => ReleaseLine.Length > 0;
    public string ReleaseToolTip => Game.Release is { } r
        ? $"{r.Title}\n{r.Url}" + (string.IsNullOrWhiteSpace(Game.TranslatorManual) ? "" : "\nПереводчик указан вручную")
        : "Переводчик указан вручную";
    [ObservableProperty] private bool _isLoadingReleases;

    [RelayCommand]
    private async Task ChooseRelease()
    {
        if (Game.VndbId == null || IsLoadingReleases) return;
        IsLoadingReleases = true;
        List<ReleaseInfo> list;
        try { list = await AppServices.Metadata.GetReleasesAsync(Game.VndbId, CancellationToken.None); }
        catch (Exception ex)
        {
            AppServices.Toasts.Show("Не удалось загрузить релизы VNDB", ex.Message, ToastKind.Error, seconds: 8);
            return;
        }
        finally { IsLoadingReleases = false; }
        if (list.Count == 0) { AppServices.Toasts.Show("Релизы не найдены", "В VNDB нет релизов этой новеллы.", ToastKind.Info); return; }
        var (res, rel) = Fluo.App.Dialogs.ReleasePickerDialog.Show(Game.DisplayTitle, list, Game.Release?.Id);
        if (res == Fluo.App.Dialogs.ReleasePickerDialog.Result.Cancel) return;
        Game.Release = res == Fluo.App.Dialogs.ReleasePickerDialog.Result.Picked ? rel : null;
        AppServices.Library.Save(Game);
        RefreshAll();
    }

    [RelayCommand]
    private void EditTranslator()
    {
        var hint = Game.Release?.Publishers is { Count: > 0 } p ? $" Из релиза VNDB: {string.Join(", ", p)}." : "";
        var v = Fluo.App.Dialogs.Dialogs.Input("Переводчик",
            "Укажите переводчика (команду или человека). Несколько — через запятую. Пустое поле — брать из выбранного релиза VNDB." + hint,
            Game.TranslatorManual ?? "");
        if (v == null) return;
        Game.TranslatorManual = string.IsNullOrWhiteSpace(v) ? null : v.Trim();
        AppServices.Library.Save(Game);
        RefreshAll();
    }

    public bool IsRunning => AppServices.Sessions.IsRunning(Game.Id);
    public string PlayText => IsRunning ? "Запущена" : "Играть";
    public string PlaytimeText => Format.Duration(Game.TotalSeconds);
    public string LastPlayedText => Format.RelativeDate(Game.LastPlayedUtc);
    public string LastSessionText => Game.LastSessionSeconds > 0 ? Format.Duration(Game.LastSessionSeconds) : "—";
    public bool HasCharsRead => Game.TotalCharsRead > 0;
    public string TotalCharsText => Game.TotalCharsRead.ToString("N0", Format.Ru) + " симв.";
    public bool HasReadingSpeed => Game.TotalCharsRead > 0 && Game.TotalSeconds >= 30;
    public string ReadingSpeedText => HasReadingSpeed
        ? $"{(int)Math.Round(Game.TotalCharsRead * 3600.0 / Game.TotalSeconds):N0} симв/ч".Replace(",", " ")
        : "—";
    public string VndbRatingText => Game.Meta?.Rating10 is double r ? $"{r:0.00}" : "—";
    public string VndbVotesText => Game.Meta is { VoteCount: > 0 } m ? $"{m.VoteCount} голосов" : "нет данных";
    public bool HasVndb => Game.VndbId != null;
    public bool IsSteam => Game.SteamAppId != null;
    public bool SteamAvailable => Fluo.Core.Library.SteamLibrary.IsAvailable;
    public string SteamToolTip => SteamAvailable
        ? "Открыть игру в библиотеке Steam"
        : "Игра установлена через Steam, но клиент Steam не найден — открыть библиотеку нельзя";
    public bool IsMissing => Game.IsMissing;
    public bool NeedsIdentify => Game.VndbId == null;
    public bool IsNsfwCover => Item.IsNsfw;
    public bool IsFavorite
    {
        get => Game.Favorite;
        set { Game.Favorite = value; AppServices.Library.Save(Game); OnPropertyChanged(); }
    }

    public GameStatus Status
    {
        get => Game.Status;
        set { if (Game.Status == value) return; Game.Status = value; AppServices.Library.Save(Game); OnPropertyChanged(); }
    }

    public double? UserRating
    {
        get => Game.UserRating;
        set
        {
            var v = Game.NormalizeRating(value);
            if (v == Game.UserRating) { OnPropertyChanged(); return; }
            Game.UserRating = v;
            AppServices.Library.Save(Game);
            OnPropertyChanged();
            OnPropertyChanged(nameof(UserRatingText));
        }
    }
    public string UserRatingText => Game.UserRating is double r ? $"{r.ToString("0.0", Format.Ru)} / 10" : "Нет оценки";

    [RelayCommand] private void ClearRating() => UserRating = null;

    [RelayCommand]
    private void SaveReview()
    {
        var t = string.IsNullOrWhiteSpace(ReviewText) ? null : ReviewText.Trim();
        if (t == Game.UserReview) return;
        Game.UserReview = t;
        AppServices.Library.Save(Game);
        AppServices.Toasts.Show("Отзыв сохранён", null, ToastKind.Success, seconds: 2);
    }

    // ---------------- Notes VNDB ----------------
    [ObservableProperty] private string? _vndbNotesText;

    public bool VndbNotesDirty => (VndbNotesText ?? "").Replace("\r\n", "\n") != (Game.VndbNotes ?? "");

    partial void OnVndbNotesTextChanged(string? value) => OnPropertyChanged(nameof(VndbNotesDirty));

    [RelayCommand]
    private void SaveVndbNotes()
    {
        // Многострочный текст сохраняется как есть (переносы строк, спецсимволы); пустое поле — Notes очищаются
        var t = (VndbNotesText ?? "").Replace("\r\n", "\n");
        var v = t.Trim().Length == 0 ? null : t;
        if (v == Game.VndbNotes) return;
        Game.VndbNotes = v;
        AppServices.Library.Save(Game);
        OnPropertyChanged(nameof(VndbNotesDirty));
        RefreshSync();
    }

    public string VndbNotesHint => !AppServices.Sync.IsConnected
        ? "Сохраняются локально. После подключения аккаунта VNDB (Настройки → Аккаунт VNDB) будут синхронизироваться с полем Notes вашего списка."
        : AppServices.Settings.Current.VndbSyncNotes
            ? "Автоматически отправляются в поле Notes вашего личного списка VNDB. Это отдельная запись — локальный «Мой отзыв» не отправляется."
            : "Синхронизация Notes выключена в настройках — текст хранится только локально.";

    // ---------------- Перевод описания ----------------
    [ObservableProperty] private bool _showTranslated;
    [ObservableProperty] private string? _translatedDescription;
    [ObservableProperty] private bool _isTranslating;
    [ObservableProperty] private string? _translationError;
    private CancellationTokenSource? _trCts;

    public bool TranslateAvailable => AppServices.Settings.Current.TranslateEnabled && Game.Meta?.Description is { Length: > 0 };
    public string DescriptionShown => ShowTranslated && TranslatedDescription != null ? TranslatedDescription : Description;
    public string TranslateButtonText => IsTranslating ? "Перевод…" : ShowTranslated ? "Показать оригинал" : "Перевести";
    public string TranslationCaption
    {
        get
        {
            var s = AppServices.Settings.Current;
            var lang = Fluo.Core.Translation.TranslationService.Languages.FirstOrDefault(l => l.Id == s.TranslateTarget)?.Name ?? s.TranslateTarget;
            return $"Машинный перевод: {Fluo.Core.Translation.TranslationService.ServiceName(s.TranslateService)} → {lang}. Оригинал: VNDB.org";
        }
    }

    partial void OnShowTranslatedChanged(bool value) => NotifyTranslation();
    partial void OnTranslatedDescriptionChanged(string? value) => NotifyTranslation();
    partial void OnIsTranslatingChanged(bool value) => NotifyTranslation();

    private void NotifyTranslation()
    {
        OnPropertyChanged(nameof(DescriptionShown));
        OnPropertyChanged(nameof(TranslateButtonText));
    }

    [RelayCommand]
    private async Task ToggleTranslate()
    {
        if (ShowTranslated) { ShowTranslated = false; return; }
        await TranslateAsync(interactive: true);
    }

    private async Task TranslateAsync(bool interactive)
    {
        var text = Game.Meta?.Description;
        if (string.IsNullOrWhiteSpace(text) || IsTranslating) return;
        var cached = AppServices.Translator.GetCached(text);
        if (cached != null) { TranslatedDescription = cached; ShowTranslated = true; return; }
        _trCts?.Cancel();
        _trCts = new CancellationTokenSource();
        IsTranslating = true;
        TranslationError = null;
        try
        {
            var ct = _trCts.Token;
            TranslatedDescription = await Task.Run(() => AppServices.Translator.TranslateAsync(text, ct), ct);
            ShowTranslated = true;
        }
        catch (OperationCanceledException) { }
        catch (Exception ex)
        {
            TranslationError = ex.Message;
            if (interactive) AppServices.Toasts.Show("Не удалось перевести описание", ex.Message + " Можно выбрать другой сервис в настройках.", ToastKind.Warning);
        }
        finally { IsTranslating = false; }
    }

    // ---------------- Описание / информация ----------------
    public string Description => Game.Meta?.Description ?? (Game.VndbId == null
        ? "Игра не связана с VNDB. Нажмите «Определить игру», чтобы загрузить описание, обложку, жанры и теги."
        : "Описание в VNDB отсутствует.");

    private string _diskSizeText = "подсчёт…";
    /// <summary>Размер папки игры на диске (считается в фоне при открытии страницы).</summary>
    public string DiskSizeText { get => _diskSizeText; private set { _diskSizeText = value; OnPropertyChanged(); OnPropertyChanged(nameof(InfoRows)); } }

    private async Task LoadDiskSizeAsync()
    {
        if (Game.IsMissing) { DiskSizeText = "—"; return; }
        try
        {
            var size = await Fluo.Core.Library.FolderSize.ComputeAsync(Game.FolderPath);
            DiskSizeText = size is long b ? Format.FileSize(b) : "—";
        }
        catch (Exception ex) { Log.Warn("Размер игры: " + ex.Message); DiskSizeText = "—"; }
    }

    public List<InfoRow> InfoRows
    {
        get
        {
            var m = Game.Meta;
            var rows = new List<InfoRow>();
            string Join(IEnumerable<string>? x) { var l = x?.ToList(); return l is { Count: > 0 } ? string.Join(", ", l) : "—"; }
            rows.Add(new InfoRow("Название", Game.DisplayTitle));
            if (m != null)
            {
                rows.Add(new InfoRow("Оригинальное название", m.AltTitle ?? "—"));
                var alt = m.Titles.Select(t => t.Title).Concat(m.Aliases).Where(t => t != m.Title && t != m.AltTitle).Distinct().Take(12).ToList();
                rows.Add(new InfoRow("Альтернативные названия", alt.Count > 0 ? string.Join("\n", alt) : "—"));
                rows.Add(new InfoRow("Разработчик", Join(m.Developers)));
                rows.Add(new InfoRow("Издатель", Join(m.Publishers)));
                if (Game.Release is { } rel)
                {
                    rows.Add(new InfoRow("Релиз VNDB", rel.Title + "\n" + Fluo.App.Dialogs.ReleasePickerDialog.LanguagesText(rel), rel.Url));
                    rows.Add(new InfoRow("Relation", Fluo.App.Dialogs.ReleasePickerDialog.RelationName(rel.Rtype)));
                }
                rows.Add(new InfoRow("Дата выхода", Format.Released(m.Released)));
                rows.Add(new InfoRow("Рейтинг VNDB", m.Rating10 is double r ? $"{r:0.00} / 10 ({m.VoteCount} голосов)" : "—"));
                rows.Add(new InfoRow("Продолжительность", m.LengthMinutes is int lm && lm > 0 ? $"≈ {lm / 60} ч {lm % 60} мин (по голосам VNDB)" : Format.LengthCategory(m.LengthCategory)));
                rows.Add(new InfoRow("Языки", Join(m.Languages.Select(Format.Language))));
                rows.Add(new InfoRow("Язык оригинала", Join(m.OriginalLanguages.Select(Format.Language))));
                rows.Add(new InfoRow("Платформы", Join(m.Platforms.Select(Format.Platform))));
                rows.Add(new InfoRow("Возрастной рейтинг", m.AgeRating is int a ? (a == 0 ? "Для всех" : $"{a}+") : "—"));
                rows.Add(new InfoRow("VNDB", Game.VndbUrl, Game.VndbUrl));
                rows.Add(new InfoRow("Данные VNDB обновлены", Format.Date(Game.MetaUpdatedUtc ?? m.FetchedUtc)));
            }
            if (Game.Translators.Count > 0)
                rows.Add(new InfoRow("Переводчик", string.Join(", ", Game.Translators) + (string.IsNullOrWhiteSpace(Game.TranslatorManual) ? "" : "  (указан вручную)")));
            rows.Add(new InfoRow("Движок (определён локально)", Game.Engine ?? "—"));
            rows.Add(new InfoRow("Папка игры", Game.FolderPath + (Game.IsMissing ? "  (не найдена)" : "")));
            rows.Add(new InfoRow("Размер на диске", DiskSizeText));
            rows.Add(new InfoRow("Исполняемый файл", Game.ResolveExe() ?? "не задан"));
            rows.Add(new InfoRow("Добавлена в библиотеку", Format.Date(Game.DateAddedUtc)));
            return rows;
        }
    }

    // ---------------- Жанры и теги ----------------
    public List<string> VndbGenres => Game.Meta?.Genres ?? new List<string>();
    public List<string> CustomGenres => Game.CustomGenres.ToList();
    public bool HasNoGenres => VndbGenres.Count == 0 && CustomGenres.Count == 0;

    [RelayCommand]
    private void AddGenre()
    {
        var g = NewGenre.Trim();
        if (g.Length == 0 || Game.CustomGenres.Contains(g, StringComparer.OrdinalIgnoreCase)) return;
        Game.CustomGenres.Add(g);
        AppServices.Library.Save(Game);
        NewGenre = "";
        OnPropertyChanged(nameof(CustomGenres));
        OnPropertyChanged(nameof(HasNoGenres));
    }

    [RelayCommand]
    private void RemoveGenre(string g)
    {
        Game.CustomGenres.RemoveAll(x => x == g);
        AppServices.Library.Save(Game);
        OnPropertyChanged(nameof(CustomGenres));
        OnPropertyChanged(nameof(HasNoGenres));
    }

    public List<TagGroup> TagGroups
    {
        get
        {
            var m = Game.Meta;
            if (m == null) return new();
            var s = AppServices.Settings.Current;
            var tags = m.Tags.Where(t => t.Rating > 0 && (ShowSpoilers || t.Spoiler == 0)).ToList();
            var res = new List<TagGroup>();
            void Add(string cat, string name)
            {
                var l = tags.Where(t => t.Category == cat).OrderByDescending(t => t.Rating).Select(t => new TagView { Tag = t }).ToList();
                if (l.Count > 0) res.Add(new TagGroup(name, l));
            }
            Add("cont", "Содержание");
            Add("tech", "Технические");
            if (s.ShowEroTags) Add("ero", "Откровенное содержание");
            return res;
        }
    }

    public int HiddenSpoilerCount => Game.Meta?.Tags.Count(t => t.Spoiler > 0 && t.Rating > 0) ?? 0;
    public bool HasNoTags => TagGroups.Count == 0;

    partial void OnShowSpoilersChanged(bool value)
    {
        OnPropertyChanged(nameof(TagGroups));
        OnPropertyChanged(nameof(HasNoTags));
        if (_charactersBuilt || Tab == "characters") RebuildCharacters();
        else
        {
            OnPropertyChanged(nameof(CharactersCountBadge));
            OnPropertyChanged(nameof(HiddenSpoilerCharactersCount));
        }
    }

    partial void OnTabChanged(string value)
    {
        if (value == "characters")
        {
            if (!_charactersBuilt) RebuildCharacters();
            if (HasVndb && !IsLoadingCharacters &&
                (Game.Meta?.Characters == null || Game.Meta.CharactersVersion < MetadataService.CurrentCharactersVersion))
                _ = LoadCharactersAsync(forceRefresh: false);
        }
    }

    // ---------------- Персонажи VNDB ----------------
    [ObservableProperty] private bool _isLoadingCharacters;
    [ObservableProperty] private string? _charactersError;
    private CancellationTokenSource? _charCts;
    private List<VnCharacter>? _loadedCharacters;
    private bool _charactersBuilt;

    private List<VnCharacter>? CurrentCharacters => Game.Meta?.Characters ?? _loadedCharacters;

    public ObservableCollection<CharacterGroup> CharacterGroups { get; } = new();
    public string CharactersCountBadge => CurrentCharacters is { } list
        ? " " + list.Count(c => ShowSpoilers || c.Spoiler == 0)
        : "";
    public int HiddenSpoilerCharactersCount => CurrentCharacters?.Count(c => c.Spoiler > 0) ?? 0;
    public bool HasNoCharacters => HasVndb && !IsLoadingCharacters && CharactersError == null && CurrentCharacters != null && CharacterGroups.Count == 0;

    private void RebuildCharacters()
    {
        _charactersBuilt = true;
        CharacterGroups.Clear();
        var list = CurrentCharacters;
        if (list != null)
        {
            var visible = list.Where(c => ShowSpoilers || c.Spoiler == 0).ToList();
            void AddGroup(string role, string title)
            {
                var items = visible.Where(c => c.Role == role).Select(c => new CharacterItem(c, ShowSpoilers)).ToList();
                if (items.Count > 0) CharacterGroups.Add(new CharacterGroup(title, items));
            }
            AddGroup("main", "Главный герой");
            AddGroup("primary", "Главные персонажи");
            AddGroup("side", "Второстепенные персонажи");
            AddGroup("appears", "Эпизодические");
            var other = visible.Where(c => c.Role is not ("main" or "primary" or "side" or "appears"))
                .Select(c => new CharacterItem(c, ShowSpoilers)).ToList();
            if (other.Count > 0) CharacterGroups.Add(new CharacterGroup("Прочие", other));
        }
        OnPropertyChanged(nameof(CharactersCountBadge));
        OnPropertyChanged(nameof(HiddenSpoilerCharactersCount));
        OnPropertyChanged(nameof(HasNoCharacters));
    }

    private async Task LoadCharactersAsync(bool forceRefresh)
    {
        if (!HasVndb || IsLoadingCharacters) return;
        _charCts?.Cancel();
        _charCts = new CancellationTokenSource();
        IsLoadingCharacters = true;
        CharactersError = null;
        OnPropertyChanged(nameof(HasNoCharacters));
        try
        {
            var ct = _charCts.Token;
            _loadedCharacters = await Task.Run(() => AppServices.Metadata.GetCharactersAsync(Game, forceRefresh, ct), ct);
            if (_charactersBuilt || Tab == "characters") RebuildCharacters();
        }
        catch (OperationCanceledException) { }
        catch (Exception ex)
        {
            CharactersError = ex.Message;
            Log.Warn($"Персонажи {Game.VndbId}: {ex.Message}");
        }
        finally
        {
            IsLoadingCharacters = false;
            OnPropertyChanged(nameof(HasNoCharacters));
        }
    }

    [RelayCommand] private Task RefreshCharacters() => LoadCharactersAsync(forceRefresh: true);
    [RelayCommand] private void OpenCharacter(CharacterItem ch) => Shell.OpenUrl(ch.Url);

    [RelayCommand] private void OpenTag(TagView t) => Shell.OpenUrl(t.Url);

    // ---------------- Скриншоты ----------------
    private void LoadScreenshots()
    {
        var list = AppServices.Db.GetScreenshots(Game.Id);
        var sorted = ScreenshotsNewestFirst ? list.OrderByDescending(s => s.AddedUtc) : list.OrderBy(s => s.AddedUtc);
        Screenshots.Clear();
        foreach (var s in sorted) Screenshots.Add(new ScreenshotItem(s));
        OnPropertyChanged(nameof(ScreenshotCountText));
    }

    public string ScreenshotCountText => Screenshots.Count == 0 ? "" : $"{Screenshots.Count} {Format.Plural(Screenshots.Count, "скриншот", "скриншота", "скриншотов")}";

    partial void OnScreenshotsNewestFirstChanged(bool value) => LoadScreenshots();

    [RelayCommand]
    private async Task TakeScreenshot()
    {
        var st = AppServices.Runtime.StateOf(Game.Id);
        if (st == null)
        {
            AppServices.Toasts.Show("Игра не запущена", "Скриншот можно сделать во время игры (кнопкой в оверлее или горячей клавишей). Импортировать готовые изображения можно кнопкой «Импорт».", ToastKind.Info);
            return;
        }
        await AppServices.Runtime.TakeScreenshotAsync(st, "manual");
    }

    [RelayCommand]
    private void ImportScreenshots()
    {
        var files = Dialogs.Dialogs.PickFiles("Импорт скриншотов", Dialogs.Dialogs.ImageFilter);
        if (files == null) return;
        var n = AppServices.Screenshots.Import(Game, files);
        AppServices.Toasts.Show($"Импортировано: {n}", null, n > 0 ? ToastKind.Success : ToastKind.Warning);
    }

    [RelayCommand] private void OpenScreenshotsFolder() => Shell.OpenFolder(ScreenshotService.FolderFor(Game.Id));

    [RelayCommand]
    private void ViewScreenshot(ScreenshotItem item)
    {
        var w = new Views.ImageViewerWindow(Screenshots.ToList(), Screenshots.IndexOf(item)) { Owner = Application.Current.MainWindow };
        w.ShowDialog();
    }

    [RelayCommand]
    private void DeleteScreenshot(ScreenshotItem item)
    {
        if (!Dialogs.Dialogs.Confirm("Удалить скриншот", "Файл скриншота будет удалён без возможности восстановления.", "Удалить", danger: true)) return;
        AppServices.Screenshots.Delete(item.Shot);
    }

    [RelayCommand] private void ShowScreenshotFile(ScreenshotItem item) => Shell.ShowInExplorer(item.Path);

    [RelayCommand]
    private void CopyScreenshot(ScreenshotItem item)
    {
        var b = ImageLoader.LoadSync(item.Path, 0);
        if (b != null) { Clipboard.SetImage(b); AppServices.Toasts.Show("Скопировано в буфер обмена", null, ToastKind.Success, seconds: 2); }
    }

    [RelayCommand]
    private void SetScreenshotAsBanner(ScreenshotItem item)
    {
        try
        {
            var path = AppServices.Images.ImportLocal(item.Path, AppPaths.BannersDir, Fluo.Core.Media.ImageStore.BannerBase(Game, true));
            ImageLoader.Invalidate(path);
            Game.BannerPath = AppPaths.ToStoragePath(path);
            Game.CustomBanner = true;
            AppServices.Library.Save(Game);
        }
        catch (Exception ex) { Dialogs.Dialogs.Error("Ошибка", ex.Message); }
    }

    // ---------------- Сессии ----------------
    private void LoadSessions()
    {
        var list = AppServices.Db.GetSessions(Game.Id);
        var max = list.Count > 0 ? Math.Max(1, list.Max(s => s.DurationSeconds)) : 1;
        Sessions.Clear();
        foreach (var s in list) Sessions.Add(new SessionRow { S = s, Bar = (double)s.DurationSeconds / max });
        OnPropertyChanged(nameof(SessionsSummary));
    }

    public string SessionsSummary
    {
        get
        {
            if (Sessions.Count == 0) return "";
            var avg = Sessions.Average(s => s.S.DurationSeconds);
            var baseSum = $"{Sessions.Count} {Format.Plural(Sessions.Count, "сессия", "сессии", "сессий")} · всего {Format.Duration(Game.TotalSeconds)} · в среднем {Format.Duration((long)avg)}";
            if (Game.TotalCharsRead > 0)
                baseSum += $" · прочитано {Game.TotalCharsRead.ToString("N0", Format.Ru)} симв.";
            return baseSum;
        }
    }

    [RelayCommand]
    private void DeleteSession(SessionRow row)
    {
        if (row.S.State == SessionState.Running) return;
        if (!Dialogs.Dialogs.Confirm("Удалить сессию", $"Удалить запись о сессии {row.DateText} ({row.DurationText})? Общее время игры будет пересчитано.", "Удалить", danger: true)) return;
        AppServices.Db.DeleteSession(row.S.Id);
        var (t, l, lp, tc, lc) = AppServices.Db.RecalculatePlaytime(Game.Id);
        Game.TotalSeconds = t; Game.LastSessionSeconds = l; Game.LastPlayedUtc = lp;
        Game.TotalCharsRead = tc; Game.LastSessionChars = lc;
        AppServices.Library.NotifyUpdated(Game);
        LoadSessions();
    }

    // ---------------- Действия ----------------
    [RelayCommand] private void Play() => AppServices.Runtime.Play(Game);

    [RelayCommand]
    private Task CloseGame() => RunState != null ? AppServices.Runtime.CloseGameAsync(RunState) : Task.CompletedTask;

    [RelayCommand] private void ToggleUpscale() { if (RunState != null) AppServices.Runtime.ToggleUpscale(RunState); }
    [RelayCommand] private void ShowOverlay() { if (RunState != null) AppServices.Runtime.SetOverlayHidden(RunState, false); }
    [RelayCommand] private void RestoreGame() { if (RunState != null) AppServices.Runtime.Restore(RunState); }
    [RelayCommand] private void OpenVndb() { if (HasVndb) Shell.OpenUrl(Game.VndbUrl); }
    [RelayCommand] private void OpenSteam() { if (Game.SteamAppId is int id && SteamAvailable) Fluo.Core.Library.SteamLibrary.OpenInLibrary(id); }
    [RelayCommand] private void OpenFolder() => Shell.OpenFolder(Game.FolderPath);
    [RelayCommand] private void Identify() => GameActions.Identify(Game);
    [RelayCommand] private Task RefreshMeta() => GameActions.RefreshMetaAsync(Game, true);
    [RelayCommand] private void ChangeCover() => GameActions.ChangeCover(Game);
    [RelayCommand] private void PickArt(string? kind) =>
        Fluo.App.Dialogs.ArtPickerDialog.Show(Game, kind == "banner" ? Fluo.Core.Media.ArtKind.Banner : Fluo.Core.Media.ArtKind.Cover);
    [RelayCommand] private Task ResetCover() => GameActions.ResetCoverAsync(Game);
    [RelayCommand] private void ChangeBanner() => GameActions.ChangeBanner(Game);
    [RelayCommand] private Task ResetBanner() => GameActions.ResetBannerAsync(Game);
    [RelayCommand] private void Relocate() => GameActions.Relocate(Game);
    [RelayCommand] private void Remove() => GameActions.Remove(Game);
    [RelayCommand] private void SetTab(string tab) => Tab = tab;

    [RelayCommand]
    private void Rename()
    {
        var t = Dialogs.Dialogs.Input("Название игры", "Отображаемое название:", Game.Title);
        if (t == null) return;
        Game.Title = t;
        AppServices.Library.Save(Game);
    }

    [RelayCommand]
    private void ShowMenu(FrameworkElement anchor)
    {
        var m = GameActions.BuildMenu(Game);
        m.PlacementTarget = anchor;
        m.Placement = System.Windows.Controls.Primitives.PlacementMode.Bottom;
        m.IsOpen = true;
    }
}


/// <summary>Ширина полосы = доля × ширина контейнера.</summary>
public sealed class BarWidthConverter : System.Windows.Data.IMultiValueConverter
{
    public static readonly BarWidthConverter Instance = new();
    public object Convert(object[] values, Type t, object p, System.Globalization.CultureInfo c)
    {
        if (values.Length < 2 || values[0] is not double frac || values[1] is not double w) return 0.0;
        return Math.Max(2, frac * w);
    }
    public object[] ConvertBack(object value, Type[] t, object p, System.Globalization.CultureInfo c) => throw new NotSupportedException();
}
