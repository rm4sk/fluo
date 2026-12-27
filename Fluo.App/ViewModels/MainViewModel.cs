using System.Windows;
using CommunityToolkit.Mvvm.ComponentModel;
using CommunityToolkit.Mvvm.Input;
using Fluo.App.Services;
using Fluo.Core;
using Fluo.Core.Models;

namespace Fluo.App.ViewModels;

public sealed partial class MainViewModel : ObservableObject
{
    public LibraryViewModel Library { get; }
    public ToastService Toasts => AppServices.Toasts;
    public MetadataQueue MetaQueue => AppServices.MetaQueue;
    public GameRuntime Runtime => AppServices.Runtime;

    [ObservableProperty] private object _currentPage;
    [ObservableProperty] private bool _isScanning;
    [ObservableProperty] private string? _scanStatus;
    [ObservableProperty] private string _activeTab = "library";
    [ObservableProperty] private string? _vndbSyncStatus;
    [ObservableProperty] private bool _compactTopNav;

    private readonly Stack<object> _back = new();
    private readonly Stack<object> _forward = new();
    public bool CanGoBack => _back.Count > 0;
    public bool CanGoForward => _forward.Count > 0;

    public MainViewModel()
    {
        Library = new LibraryViewModel();
        _currentPage = Library;
        _compactTopNav = AppServices.Settings.Current.CompactTopNav;
        Library.OpenRequested += item => OpenGame(item.Game);
        GameActions.OpenPageRequested += g => OpenGame(g);
        GameActions.OpenTabRequested += (g, tab) => OpenGame(g, tab);
        AppServices.Runtime.OpenGameRequested += g => OpenGame(g, "upscaler");
        _vndbSyncStatus = AppServices.Sync.StatusText;
        AppServices.Sync.Changed += () => Application.Current?.Dispatcher.BeginInvoke(() => VndbSyncStatus = AppServices.Sync.StatusText);
        AppServices.Library.GamesChanged += () => Application.Current.Dispatcher.BeginInvoke(() =>
        {
            // Игра удалена — уходим со страницы
            if (CurrentPage is GameDetailViewModel d && AppServices.Library.Find(d.Game.Id) == null) GoHome();
        });
    }

    private SettingsViewModel? _settings;
    public SettingsViewModel Settings => _settings ??= new SettingsViewModel();

    private void Navigate(object page)
    {
        if (ReferenceEquals(CurrentPage, page)) return;
        if (CurrentPage is GameDetailViewModel old) old.Detach();
        _back.Push(CurrentPage);
        _forward.Clear();
        TrimStack(_back);
        SetCurrentPage(page);
    }

    private void SetCurrentPage(object page)
    {
        CurrentPage = page;
        ActiveTab = page switch { StatsViewModel => "stats", SettingsViewModel => "settings", _ => "library" };
        OnPropertyChanged(nameof(CanGoBack));
        OnPropertyChanged(nameof(CanGoForward));
    }

    private static void TrimStack(Stack<object> stack)
    {
        if (stack.Count <= 20) return;
        var arr = stack.ToArray();
        stack.Clear();
        foreach (var x in arr.Take(20).Reverse()) stack.Push(x);
    }

    public void OpenGame(Game g, string? tab = null)
    {
        var vm = new GameDetailViewModel(g);
        if (tab != null) vm.Tab = tab;
        Navigate(vm);
    }

    [RelayCommand]
    public void GoHome()
    {
        if (ReferenceEquals(CurrentPage, Library)) return;
        Navigate(Library);
    }

    [RelayCommand]
    private void GoBack()
    {
        if (_back.Count == 0) return;
        if (CurrentPage is GameDetailViewModel old) old.Detach();
        var prev = CurrentPage;
        var p = _back.Pop();
        if (p is GameDetailViewModel d)
        {
            if (AppServices.Library.Find(d.Game.Id) == null) { GoBack(); return; }
            p = new GameDetailViewModel(d.Game) { Tab = d.Tab };
        }
        _forward.Push(prev);
        TrimStack(_forward);
        SetCurrentPage(p);
    }

    [RelayCommand]
    private void GoForward()
    {
        if (_forward.Count == 0) return;
        if (CurrentPage is GameDetailViewModel old) old.Detach();
        var prev = CurrentPage;
        var p = _forward.Pop();
        if (p is GameDetailViewModel d)
        {
            if (AppServices.Library.Find(d.Game.Id) == null) { GoForward(); return; }
            p = new GameDetailViewModel(d.Game) { Tab = d.Tab };
        }
        _back.Push(prev);
        TrimStack(_back);
        SetCurrentPage(p);
    }

    [RelayCommand]
    private void PickRandomGame()
    {
        // Если открыта библиотека с выбранной категорией/фильтром — выбираем из текущего списка; иначе из всех видимых игр
        List<Game> pool;
        if (ReferenceEquals(CurrentPage, Library) && Library.Filtered.Count > 0)
            pool = Library.Filtered.Select(i => i.Game).ToList();
        else
            pool = AppServices.Library.Games.Where(g => !g.Hidden || AppServices.Settings.Current.ShowHiddenGames).ToList();

        if (pool.Count == 0)
        {
            AppServices.Toasts.Show("Лотерея", "В библиотеке пока нет игр для выбора.", ToastKind.Info);
            return;
        }

        long? currentId = CurrentPage is GameDetailViewModel cur ? cur.Game.Id : null;
        if (currentId != null && pool.Count > 1)
            pool = pool.Where(g => g.Id != currentId.Value).ToList();

        var picked = pool[Random.Shared.Next(pool.Count)];
        OpenGame(picked);
        AppServices.Toasts.Show("Лотерея", $"Выпала новелла: {picked.DisplayTitle}", ToastKind.Success, seconds: 3);
    }

    [RelayCommand] private void ShowStats() => Navigate(new StatsViewModel());
    [RelayCommand]
    private void ShowSettings()
    {
        if (ReferenceEquals(CurrentPage, Settings)) { Settings.RequestPendingScroll(); return; }
        Navigate(Settings);
    }

    [RelayCommand]
    private void AddFolder()
    {
        var folders = Dialogs.Dialogs.PickFolders("Выберите папку (или несколько) с визуальной новеллой");
        if (folders == null) return;
        int added = 0;
        Game? last = null;
        foreach (var f in folders)
        {
            if (AppServices.Library.Games.Any(g => string.Equals(g.FolderPath.TrimEnd('\\'), f.TrimEnd('\\'), StringComparison.OrdinalIgnoreCase)))
            {
                AppServices.Toasts.Show("Уже в библиотеке", f, ToastKind.Info);
                continue;
            }
            var g = GameActions.AddFolderInteractive(f);
            if (g != null) { added++; last = g; }
        }
        if (added == 1 && last != null)
            AppServices.Toasts.Show("Игра добавлена", last.DisplayTitle + (AppServices.Settings.Current.VndbAutoIdentify ? " — поиск в VNDB…" : ""), ToastKind.Success, "Открыть", () => OpenGame(last));
        else if (added > 1)
            AppServices.Toasts.Show($"Добавлено игр: {added}", null, ToastKind.Success);
    }

    [RelayCommand]
    private void AddLibraryFolder()
    {
        var f = Dialogs.Dialogs.PickFolder("Выберите директорию, в которой лежат папки с играми");
        if (f == null) return;
        AppServices.Settings.Update(s => { if (!s.ScanRoots.Contains(f, StringComparer.OrdinalIgnoreCase)) s.ScanRoots.Add(f); });
        _ = ScanAsync(false);
    }

    [RelayCommand]
    private Task Scan() => ScanAsync(false);

    public async Task ScanAsync(bool silent)
    {
        if (IsScanning) return;
        if (AppServices.Settings.Current.ScanRoots.Count == 0)
        {
            if (!silent)
            {
                if (Dialogs.Dialogs.Confirm("Нет директорий для сканирования",
                        "Укажите директории, в которых лежат ваши визуальные новеллы (например, D:\\Visual Novels). Каждая подпапка будет распознана как игра.",
                        "Добавить директорию"))
                    AddLibraryFolder();
            }
            return;
        }
        IsScanning = true;
        ScanStatus = "Сканирование…";
        try
        {
            var progress = new Progress<string>(s => ScanStatus = s);
            var (added, result) = await AppServices.Library.ScanAsync(CancellationToken.None, progress);
            if (AppServices.Settings.Current.VndbAutoIdentify)
                foreach (var g in added.Concat(result.ToIdentify)) AppServices.MetaQueue.EnqueueIdentify(g);
            var parts = new List<string>();
            if (added.Count > 0) parts.Add($"новых игр: {added.Count}");
            if (result.Moved.Count > 0) parts.Add($"перемещено: {result.Moved.Count}");
            if (result.Missing.Count > 0) parts.Add($"не найдено: {result.Missing.Count}");
            if (result.Reappeared.Count > 0) parts.Add($"снова доступны: {result.Reappeared.Count}");
            if (!silent || parts.Count > 0)
                AppServices.Toasts.Show("Сканирование завершено", parts.Count > 0 ? string.Join(", ", parts) : "Изменений не найдено", ToastKind.Success);
            foreach (var err in result.Errors.Take(3)) AppServices.Toasts.Show("Сканирование", err, ToastKind.Warning);
            if (result.SteamNonVnInLibrary.Count > 0) AskRemoveSteamNonVn(result.SteamNonVnInLibrary);
        }
        catch (Exception ex)
        {
            Log.Error("Сканирование", ex);
            AppServices.Toasts.Show("Ошибка сканирования", ex.Message, ToastKind.Error);
        }
        finally
        {
            IsScanning = false;
            ScanStatus = null;
        }
    }

    /// <summary>
    /// В библиотеке остались игры Steam, которые не являются визуальными новеллами (добавлены старыми версиями Fluo
    /// или папка Steam целиком как одна «игра»). Убираем только с согласия пользователя; файлы игр не трогаются.
    /// </summary>
    private static void AskRemoveSteamNonVn(List<Fluo.Core.Models.Game> games)
    {
        const int show = 12;
        var names = string.Join("\n", games.Take(show).Select(g => "• " + g.DisplayTitle + (g.TotalSeconds > 0 ? $" ({Format.HoursShort(g.TotalSeconds)} в игре)" : "")));
        if (games.Count > show) names += $"\n… и ещё {games.Count - show}";
        var withTime = games.Any(g => g.TotalSeconds > 0);
        var msg = $"В библиотеке есть игры из Steam, которые не являются визуальными новеллами (их нет в VNDB):\n\n{names}\n\n" +
                  "Убрать их из библиотеки? Удаляются только записи в Fluo — файлы игр и Steam не затрагиваются, " +
                  "при следующих сканированиях эти игры добавляться не будут." +
                  (withTime ? "\n\nИстория игрового времени этих игр в Fluo будет удалена." : "");
        int choice = Dialogs.Dialogs.Choose("Игры Steam — не визуальные новеллы", msg, "Убрать из библиотеки", "Оставить");
        if (choice == 0)
        {
            int n = 0;
            foreach (var g in games)
            {
                try
                {
                    // Ложную запись «папка Steam целиком» не исключаем из сканирования — иначе пропадут и новеллы внутри неё
                    bool bogus = Fluo.Core.Library.LibraryScanner.FindSteamLibraries(g.FolderPath).Count > 0
                                 || string.Equals(System.IO.Path.GetFileName(g.FolderPath), "steamapps", StringComparison.OrdinalIgnoreCase);
                    AppServices.Library.Remove(g, deleteLauncherFiles: true, excludeFromScan: !bogus);
                    n++;
                }
                catch (Exception ex) { Log.Warn($"Удаление «{g.Title}»: {ex.Message}"); }
            }
            AppServices.Toasts.Show("Библиотека очищена", $"Убрано игр Steam: {n}", ToastKind.Success);
        }
        else
        {
            AppServices.Library.KeepSteamNonVn(games);
        }
    }

    [RelayCommand]
    private void OpenRunning(GameRunState st) => OpenGame(st.Game);
}
