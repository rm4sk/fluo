using System.Collections.ObjectModel;
using System.Windows;
using CommunityToolkit.Mvvm.Input;
using Fluo.App.Services;
using Fluo.Core.Translation;
using Fluo.Core.Vndb;

namespace Fluo.App.ViewModels;

public sealed record SyncQueueRow(string Game, string Field, string Value, string State, string? Error, string BrushKey)
{
    public System.Windows.Media.Brush StateBrush => (System.Windows.Media.Brush)Application.Current.FindResource(BrushKey);
    public bool HasError => !string.IsNullOrEmpty(Error);
}

public sealed record SyncLogRow(string Time, string Operation, string Result, string Message, string BrushKey)
{
    public System.Windows.Media.Brush ResultBrush => (System.Windows.Media.Brush)Application.Current.FindResource(BrushKey);
}

/// <summary>Разделы настроек «Аккаунт VNDB» и «Перевод описаний».</summary>
public sealed partial class SettingsViewModel
{
    private static VndbSyncService Sync => AppServices.Sync;
    private bool _syncHooked;

    public void OnHidden()
    {
        if (_syncHooked) { Sync.Changed -= OnSyncChanged; _syncHooked = false; }
    }

    private void HookSync()
    {
        if (!_syncHooked) { Sync.Changed += OnSyncChanged; _syncHooked = true; }
        RefreshVndbAccount();
    }

    private void OnSyncChanged() => Application.Current?.Dispatcher.BeginInvoke(RefreshVndbAccount);

    // ======================= Аккаунт VNDB =======================
    public bool VndbHasAccount => S.VndbUserId != null;
    public bool VndbConnected => Sync.IsConnected;
    public bool VndbNotConnected => !Sync.IsConnected;
    public bool VndbNeedsInitialSync => Sync.IsConnected && !S.VndbInitialSyncDone;
    public bool VndbReady => Sync.IsConnected && S.VndbInitialSyncDone;
    public string VndbUsername => S.VndbUsername ?? "—";
    public string VndbUserIdText => S.VndbUserId ?? "—";
    public string VndbPermissionsText => S.VndbPermissions.Count > 0 ? string.Join(", ", S.VndbPermissions) : "—";

    public string VndbConnectionText
    {
        get
        {
            if (S.VndbUserId == null) return "Не подключён";
            if (!Sync.HasStoredToken) return "Отключён (токен удалён)";
            if (S.VndbTokenInvalid) return "Токен недействителен — подключите аккаунт заново";
            if (!Sync.CanWrite) return "Нет разрешения listwrite";
            if (Sync.IsOffline) return "Подключён · нет соединения с VNDB";
            return "Подключён" + (S.VndbTokenCheckedUtc is DateTime t ? $" · токен проверен {Format.RelativeDate(t)}" : "");
        }
    }

    public System.Windows.Media.Brush VndbConnectionBrush => (System.Windows.Media.Brush)Application.Current.FindResource(
        S.VndbUserId == null || !Sync.HasStoredToken ? "MutedBrush" : S.VndbTokenInvalid || !Sync.CanWrite ? "DangerBrush" : Sync.IsOffline ? "WarningBrush" : "SuccessBrush");

    public string VndbLastSyncText => S.VndbLastSyncUtc == null ? "ещё не выполнялась" : Format.Date(S.VndbLastSyncUtc);
    public string VndbLastCheckText => S.VndbLastCheckUtc == null ? "ещё не выполнялась" : Format.Date(S.VndbLastCheckUtc);
    public string VndbAutoSyncText => !Sync.IsConnected ? "неактивна (аккаунт не подключён)"
        : !S.VndbInitialSyncDone ? "ожидает первичной синхронизации"
        : S.VndbSyncEnabled ? (S.VndbCheckIntervalMinutes > 0 ? $"включена · проверка изменений на VNDB каждые {S.VndbCheckIntervalMinutes} мин" : "включена · без периодической проверки")
        : "выключена — изменения отправляются только по кнопке «Синхронизировать»";
    public string VndbQueueSummary
    {
        get
        {
            int p = Sync.PendingCount, r = Sync.ReviewCount, e = Sync.ErrorCount;
            if (p == 0 && r == 0) return "Очередь пуста — все изменения синхронизированы.";
            var parts = new List<string>();
            if (p > 0) parts.Add($"ожидают отправки: {p}");
            if (e > 0) parts.Add($"с ошибкой: {e}");
            if (r > 0) parts.Add($"требуют решения: {r}");
            return string.Join(" · ", parts) + (Sync.IsBusy ? " · синхронизация выполняется…" : "");
        }
    }
    public int VndbReviewCount => Sync.ReviewCount;
    public bool VndbHasReview => Sync.ReviewCount > 0;
    public bool VndbBusy => Sync.IsBusy;

    public bool VndbSyncEnabled { get => S.VndbSyncEnabled; set { if (Set(S.VndbSyncEnabled, value, s => s.VndbSyncEnabled = value)) { RefreshVndbAccount(); if (value) Sync.Schedule(TimeSpan.FromSeconds(1)); } } }
    public bool VndbSyncStatus { get => S.VndbSyncStatus; set { if (Set(S.VndbSyncStatus, value, s => s.VndbSyncStatus = value)) AfterFieldToggle(value); } }
    public bool VndbSyncVote { get => S.VndbSyncVote; set { if (Set(S.VndbSyncVote, value, s => s.VndbSyncVote = value)) AfterFieldToggle(value); } }
    public bool VndbSyncNotes { get => S.VndbSyncNotes; set { if (Set(S.VndbSyncNotes, value, s => s.VndbSyncNotes = value)) AfterFieldToggle(value); } }
    public bool VndbSyncOnStartup { get => S.VndbSyncOnStartup; set => Set(S.VndbSyncOnStartup, value, s => s.VndbSyncOnStartup = value); }
    public bool VndbSyncOnExit { get => S.VndbSyncOnExit; set => Set(S.VndbSyncOnExit, value, s => s.VndbSyncOnExit = value); }
    public int VndbCheckIntervalMinutes
    {
        get => S.VndbCheckIntervalMinutes;
        set { var v = Math.Clamp(value, 0, 1440); if (Set(S.VndbCheckIntervalMinutes, v, s => s.VndbCheckIntervalMinutes = v)) OnPropertyChanged(nameof(VndbAutoSyncText)); }
    }

    private void AfterFieldToggle(bool enabled)
    {
        SaveNow();
        RefreshVndbAccount();
        if (enabled && S.VndbSyncEnabled) Sync.Schedule(TimeSpan.FromSeconds(1));
    }

    /// <summary>«Добавлять игровое время в Notes VNDB» — выключено по умолчанию, включается только после отдельного согласия.</summary>
    public bool VndbPlaytimeInNotes
    {
        get => S.VndbPlaytimeInNotes && S.VndbPlaytimeConsent;
        set
        {
            if (value == VndbPlaytimeInNotes) return;
            if (value)
            {
                var ok = Dialogs.Dialogs.Confirm("Игровое время в Notes VNDB",
                    "В VNDB API нет поля для игрового времени. Если включить эту функцию, Fluo будет добавлять в конец Notes каждой синхронизируемой игры отдельную строку:\n\n" +
                    "«[Fluo] Игровое время в лаунчере: 12 ч 30 мин»\n\n" +
                    "Ваш текст Notes сохраняется полностью — меняется только эта строка. При выключении функции Fluo удалит из Notes только добавленную им строку.\n\nВключить?",
                    "Согласен, включить", "Отмена");
                if (!ok) { OnPropertyChanged(); return; }
                S.VndbPlaytimeConsent = true;
                S.VndbPlaytimeInNotes = true;
            }
            else
            {
                S.VndbPlaytimeInNotes = false;
                AppServices.Toasts.Show("Игровое время в Notes выключено", "Добавленная Fluo строка будет удалена из Notes VNDB при следующей синхронизации; остальной текст не изменится.", ToastKind.Info);
            }
            SaveNow();
            OnPropertyChanged();
            if (S.VndbSyncEnabled) Sync.Schedule(TimeSpan.FromSeconds(2));
        }
    }

    public ObservableCollection<SyncQueueRow> SyncQueue { get; } = new();
    public ObservableCollection<SyncLogRow> SyncLog { get; } = new();

    private void RefreshVndbAccount()
    {
        foreach (var p in new[]
                 {
                     nameof(VndbHasAccount), nameof(VndbConnected), nameof(VndbNotConnected), nameof(VndbNeedsInitialSync), nameof(VndbReady),
                     nameof(VndbUsername), nameof(VndbUserIdText), nameof(VndbPermissionsText), nameof(VndbConnectionText), nameof(VndbConnectionBrush),
                     nameof(VndbLastSyncText), nameof(VndbLastCheckText), nameof(VndbAutoSyncText), nameof(VndbQueueSummary), nameof(VndbReviewCount),
                     nameof(VndbHasReview), nameof(VndbBusy), nameof(VndbPlaytimeInNotes),
                 })
            OnPropertyChanged(p);

        SyncQueue.Clear();
        foreach (var (g, st) in Sync.GetQueue().Take(200))
        {
            var info = Sync.GetGameInfo(g).FirstOrDefault(i => i.Field == st.Field);
            var state = info?.State ?? FieldSyncState.Pending;
            var value = st.ConflictKind != null
                ? $"лаунчер: {VndbSyncService.Display(st.Field, st.LocalValue)} · VNDB: {VndbSyncService.Display(st.Field, st.ConflictValue)}"
                : VndbSyncService.Display(st.Field, st.LocalValue);
            SyncQueue.Add(new SyncQueueRow(g.DisplayTitle, SyncFields.Name(st.Field), value, VndbSyncService.StateName(state), st.LastError, VndbUi.StateBrush(state)));
        }

        SyncLog.Clear();
        if (S.VndbUserId != null)
            foreach (var l in Sync.GetLog(60))
                SyncLog.Add(new SyncLogRow(l.TimeUtc.ToLocalTime().ToString("dd.MM HH:mm:ss"), OperationName(l.Operation), l.Result, l.Message ?? "",
                    l.Result switch { "ok" => "SuccessBrush", "offline" or "ratelimit" => "WarningBrush", _ => "DangerBrush" }));
    }

    private static string OperationName(string op) => op switch
    {
        "connect" => "подключение", "disconnect" => "отключение", "authinfo" => "проверка токена", "patch" => "отправка", "add+patch" => "добавление в список",
        "check" => "проверка VNDB", "sync" => "синхронизация", "initial" => "первичная синхр.", "import" => "импорт из VNDB", "resolve" => "решение конфликта",
        "delete" => "удаление записи", "backup" => "резервная копия", _ => op,
    };

    [RelayCommand]
    private async Task ConnectVndb()
    {
        await VndbUi.ConnectInteractiveAsync();
        RefreshVndbAccount();
    }

    [RelayCommand]
    private void DisconnectVndb()
    {
        var (ok, forget) = Dialogs.Dialogs.ConfirmWithCheck("Отключить аккаунт VNDB",
            "Токен будет удалён с этого компьютера, автоматическая синхронизация прекратится. Локальная библиотека, статусы, оценки, Notes и статистика НЕ изменятся.\n\n" +
            (Sync.PendingCount > 0 ? $"Внимание: {Sync.PendingCount} изменений ещё не отправлены в VNDB — они останутся в очереди и будут отправлены после повторного подключения того же аккаунта.\n\n" : "") +
            "Для повторного подключения понадобится токен VNDB.",
            "Также забыть аккаунт и состояние синхронизации (при следующем подключении потребуется первичная синхронизация)", false, "Отключить", danger: true);
        if (!ok) return;
        if (forget) Sync.Forget(); else Sync.Disconnect();
        RefreshVndbAccount();
    }

    [RelayCommand] private Task InitialVndbSync() => VndbUi.RunInitialSyncAsync();

    [RelayCommand]
    private async Task VndbSyncNow()
    {
        if (!VndbReady) return;
        Sync.RetryFailed();
        RefreshVndbAccount();
        await Sync.ProcessAsync(full: true, CancellationToken.None, manual: true);
        RefreshVndbAccount();
        AppServices.Toasts.Show("Синхронизация VNDB завершена", Sync.StatusText.Length > 0 ? Sync.StatusText : "Все изменения синхронизированы.", ToastKind.Success, seconds: 4);
    }

    [RelayCommand]
    private async Task VndbRetryFailed()
    {
        Sync.RetryFailed();
        await Sync.ProcessAsync(full: false, CancellationToken.None, manual: true);
        RefreshVndbAccount();
    }

    [RelayCommand] private void VndbShowReview() { VndbUi.ShowReview(); RefreshVndbAccount(); }

    [RelayCommand]
    private void VndbClearLog()
    {
        if (!Dialogs.Dialogs.Confirm("Очистить журнал", "Удалить записи журнала синхронизации VNDB? Очередь и данные не затрагиваются.", "Очистить")) return;
        AppServices.Db.ClearSyncLog();
        RefreshVndbAccount();
    }

    [RelayCommand] private void OpenVndbSite() => Shell.OpenUrl(S.VndbUserId != null ? $"https://vndb.org/{S.VndbUserId}/ulist" : "https://vndb.org/");

    // ======================= Перевод описаний =======================
    public IReadOnlyList<TranslationServiceInfo> TranslationServices => TranslationService.Services;
    public IReadOnlyList<TranslationLanguage> TranslationLanguages => TranslationService.Languages;

    public bool TranslateEnabled { get => S.TranslateEnabled; set => Set(S.TranslateEnabled, value, s => s.TranslateEnabled = value); }
    public bool TranslateAuto { get => S.TranslateAuto; set => Set(S.TranslateAuto, value, s => s.TranslateAuto = value); }
    public string TranslateService
    {
        get => S.TranslateService;
        set
        {
            if (Set(S.TranslateService, value, s => s.TranslateService = value))
            {
                OnPropertyChanged(nameof(TranslateServiceNote));
                OnPropertyChanged(nameof(IsLingva));
                TranslateTestResult = null;
            }
        }
    }
    public string TranslateTarget { get => S.TranslateTarget; set => Set(S.TranslateTarget, value, s => s.TranslateTarget = value); }
    public string LingvaInstance { get => S.LingvaInstance; set => Set(S.LingvaInstance, value.Trim(), s => s.LingvaInstance = value.Trim()); }
    public bool IsLingva => S.TranslateService == "lingva";
    public string TranslateServiceNote => TranslationService.Services.FirstOrDefault(x => x.Id == S.TranslateService)?.Note ?? "";

    private string? _translateTestResult;
    public string? TranslateTestResult { get => _translateTestResult; set => SetProperty(ref _translateTestResult, value); }

    private bool _translateTesting;
    public bool TranslateTesting { get => _translateTesting; set => SetProperty(ref _translateTesting, value); }

    public string TranslationCacheText
    {
        get
        {
            try { var n = AppServices.Db.CountTranslations(); return n == 0 ? "Кэш пуст" : $"В кэше переводов: {n}"; }
            catch { return ""; }
        }
    }

    [RelayCommand]
    private async Task TestTranslate()
    {
        TranslateTesting = true;
        TranslateTestResult = "Проверка…";
        try
        {
            var r = await Task.Run(() => AppServices.Translator.TranslateAsync(
                "A trial period as lovers under the same roof. Are they just childhood friends, or something else?", CancellationToken.None));
            TranslateTestResult = "✓ " + r;
        }
        catch (Exception ex) { TranslateTestResult = "✗ " + ex.Message; }
        finally { TranslateTesting = false; OnPropertyChanged(nameof(TranslationCacheText)); }
    }

    [RelayCommand]
    private void ClearTranslationCache()
    {
        AppServices.Db.ClearTranslations();
        OnPropertyChanged(nameof(TranslationCacheText));
        AppServices.Toasts.Show("Кэш переводов очищен", null, ToastKind.Success, seconds: 2);
    }
}
