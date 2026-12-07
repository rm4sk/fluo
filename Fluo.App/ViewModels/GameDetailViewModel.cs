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
    }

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
            return $"{Sessions.Count} {Format.Plural(Sessions.Count, "сессия", "сессии", "сессий")} · всего {Format.Duration(Game.TotalSeconds)} · в среднем {Format.Duration((long)avg)}";
        }
    }

    [RelayCommand]
    private void DeleteSession(SessionRow row)
    {
        if (row.S.State == SessionState.Running) return;
        if (!Dialogs.Dialogs.Confirm("Удалить сессию", $"Удалить запись о сессии {row.DateText} ({row.DurationText})? Общее время игры будет пересчитано.", "Удалить", danger: true)) return;
        AppServices.Db.DeleteSession(row.S.Id);
        var (t, l, lp) = AppServices.Db.RecalculatePlaytime(Game.Id);
        Game.TotalSeconds = t; Game.LastSessionSeconds = l; Game.LastPlayedUtc = lp;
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
