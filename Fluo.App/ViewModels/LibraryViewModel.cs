using System.Collections.ObjectModel;
using System.Windows;
using System.Windows.Threading;
using CommunityToolkit.Mvvm.ComponentModel;
using CommunityToolkit.Mvvm.Input;
using Fluo.App.Services;
using Fluo.Core.Library;
using Fluo.Core.Models;

namespace Fluo.App.ViewModels;

public sealed partial class SidebarItem : ObservableObject
{
    public string Key { get; init; } = "";
    public string Name { get; set; } = "";
    public string Icon { get; init; } = "";
    public Collection? Collection { get; init; }
    public bool IsCollection => Collection != null;
    [ObservableProperty] private int _count;
    [ObservableProperty] private bool _isSelected;
    /// <summary>Показывать ли пункт в боковой панели (см. LibraryViewModel.UpdateCategoryVisibility).</summary>
    [ObservableProperty] private bool _isVisible = true;
    /// <summary>Ручная настройка: null — автоматически, true — всегда показывать, false — скрыть.</summary>
    public bool? Pinned => AppServices.Settings.Current.SidebarCategoryVisibility.TryGetValue(Key, out var v) ? v : null;
}

public sealed partial class FilterChip : ObservableObject
{
    public string Name { get; init; } = "";
    public int Count { get; init; }
    public string Label => $"{Name}  {Count}";
    [ObservableProperty] private bool _isChecked;
}

public sealed record SortOption(string Key, string Name);

/// <summary>Библиотека: категории, коллекции, поиск, фильтры, сортировка, сетка/список.</summary>
public sealed partial class LibraryViewModel : ObservableObject
{
    private readonly Dictionary<long, GameItem> _items = new();
    private readonly DispatcherTimer _refilterTimer;
    private double _availableWidth = 1000;

    public ObservableCollection<SidebarItem> Categories { get; } = new();
    public ObservableCollection<SidebarItem> CollectionItems { get; } = new();
    public ObservableCollection<FilterChip> GenreChips { get; } = new();
    public ObservableCollection<FilterChip> TagChips { get; } = new();
    public List<string> Developers { get; private set; } = new();
    /// <summary>Переводчики: из выбранных релизов VNDB и указанные вручную.</summary>
    public List<string> Translators { get; private set; } = new();

    public static IReadOnlyList<SortOption> SortOptions { get; } = new[]
    {
        new SortOption("Title", "По алфавиту"),
        new SortOption("Playtime", "По времени игры"),
        new SortOption("Added", "По дате добавления"),
        new SortOption("LastPlayed", "По последнему запуску"),
        new SortOption("VndbRating", "По рейтингу VNDB"),
        new SortOption("UserRating", "По моей оценке"),
        new SortOption("Year", "По году выпуска"),
    };

    [ObservableProperty] private List<GameItem> _filtered = new();
    [ObservableProperty] private List<GameRow> _rows = new();
    [ObservableProperty] private SidebarItem? _selectedCategory;
    [ObservableProperty] private string _searchText = "";
    [ObservableProperty] private SortOption _sort;
    [ObservableProperty] private bool _sortDescending;
    [ObservableProperty] private bool _isGrid;
    [ObservableProperty] private double _coverWidth;
    [ObservableProperty] private bool _filtersOpen;
    [ObservableProperty] private string _genreSearch = "";
    [ObservableProperty] private string _tagSearch = "";
    [ObservableProperty] private bool _genresExpanded = true;
    [ObservableProperty] private bool _tagsExpanded = true;
    [ObservableProperty] private bool _splitFilterPanels;
    [ObservableProperty] private int _selectedGenreCount;
    [ObservableProperty] private int _selectedTagCount;
    [ObservableProperty] private string? _developerFilter;
    [ObservableProperty] private string? _translatorFilter;
    [ObservableProperty] private string _yearFrom = "";
    [ObservableProperty] private string _yearTo = "";
    [ObservableProperty] private double _minVndbRating;
    [ObservableProperty] private double _minUserRating;
    [ObservableProperty] private string _minHours = "";
    [ObservableProperty] private string _maxHours = "";
    [ObservableProperty] private bool _favoritesOnly;
    [ObservableProperty] private int _activeFilterCount;
    [ObservableProperty] private string _headerTitle = "Все игры";
    [ObservableProperty] private bool _isEmptyLibrary;

    public double CoverHeight => Math.Round(CoverWidth * 1.42);
    public IEnumerable<FilterChip> VisibleGenres =>
        string.IsNullOrWhiteSpace(GenreSearch) ? GenreChips : GenreChips.Where(g => g.Name.Contains(GenreSearch, StringComparison.OrdinalIgnoreCase));
    public IEnumerable<FilterChip> VisibleTags =>
        string.IsNullOrWhiteSpace(TagSearch) ? TagChips.Take(120) : TagChips.Where(t => t.Name.Contains(TagSearch, StringComparison.OrdinalIgnoreCase)).Take(120);

    public event Action<GameItem>? OpenRequested;

    public LibraryViewModel()
    {
        var s = AppServices.Settings.Current;
        _sort = SortOptions.FirstOrDefault(o => o.Key == s.SortBy) ?? SortOptions[0];
        _sortDescending = s.SortDescending;
        _isGrid = s.ViewMode != "List";
        _coverWidth = Math.Clamp(s.CoverWidth, 120, 320);
        _splitFilterPanels = s.SplitFilterPanels;
        _refilterTimer = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(180) };
        _refilterTimer.Tick += (_, _) => { _refilterTimer.Stop(); ApplyFilter(); };

        BuildCategories();
        var lib = AppServices.Library;
        lib.GamesChanged += () => Application.Current.Dispatcher.BeginInvoke(Reload);
        lib.GameUpdated += g => Application.Current.Dispatcher.BeginInvoke(() => OnGameUpdated(g));
        lib.CollectionsChanged += () => Application.Current.Dispatcher.BeginInvoke(() => { BuildCollections(); UpdateCounts(); });
        AppServices.Runtime.Running.CollectionChanged += (_, _) => { foreach (var i in _items.Values) i.Refresh(); };
        Reload();
        SelectedCategory = Categories[0];
    }

    private void BuildCategories()
    {
        Categories.Clear();
        void Add(string key, string name, string icon) => Categories.Add(new SidebarItem { Key = key, Name = name, Icon = icon });
        Add("all", "Все игры", "\uE8F1");
        Add("fav", "Избранное", "\uE734");
        Add("recent", "Недавно запущенные", "\uE823");
        Add("added", "Недавно добавленные", "\uE710");
        Add("s0", "Не начатые", "\uE8B5");
        Add("s1", "Прохожу", "\uE768");
        Add("s2", "Приостановленные", "\uE769");
        Add("s3", "Пройденные", "\uE73E");
        Add("s4", "Отложенные", "\uE81C");
        Add("s5", "Брошенные", ((char)0xE711).ToString());
        Add("steam", "Steam VN", "\uE7FC");
        Add("review", "Требуют проверки VNDB", "\uE9CE");
        Add("missing", "Папка не найдена", "\uE7BA");
    }

    private void BuildCollections()
    {
        var selKey = SelectedCategory?.Key;
        CollectionItems.Clear();
        foreach (var c in AppServices.Library.Collections.OrderBy(c => c.SortOrder).ThenBy(c => c.Name))
            CollectionItems.Add(new SidebarItem { Key = "c" + c.Id, Name = c.Name, Icon = "\uE8B7", Collection = c });
        if (selKey != null && selKey.StartsWith('c'))
        {
            var again = CollectionItems.FirstOrDefault(x => x.Key == selKey);
            SelectedCategory = again ?? Categories[0];
        }
    }

    public void Reload()
    {
        var games = AppServices.Library.Games;
        var ids = games.Select(g => g.Id).ToHashSet();
        foreach (var k in _items.Keys.Where(k => !ids.Contains(k)).ToList()) _items.Remove(k);
        foreach (var g in games)
        {
            if (!_items.TryGetValue(g.Id, out var it) || !ReferenceEquals(it.Game, g)) _items[g.Id] = new GameItem(g);
            else it.Refresh();
        }
        IsEmptyLibrary = games.Count == 0;
        BuildCollections();
        BuildFacets();
        UpdateCounts();
        ApplyFilter();
    }

    private void OnGameUpdated(Game g)
    {
        if (_items.TryGetValue(g.Id, out var it)) it.Refresh(reloadCover: true);
        BuildFacets();
        UpdateCounts();
        ScheduleFilter();
    }

    public GameItem? ItemFor(long id) => _items.TryGetValue(id, out var it) ? it : null;

    private void BuildFacets()
    {
        var games = _items.Values.Select(i => i.Game).Where(VisibleByHidden).ToList();
        var checkedGenres = GenreChips.Where(c => c.IsChecked).Select(c => c.Name).ToHashSet();
        var checkedTags = TagChips.Where(c => c.IsChecked).Select(c => c.Name).ToHashSet();

        GenreChips.Clear();
        foreach (var grp in games.SelectMany(g => g.Genres).GroupBy(x => x).OrderByDescending(x => x.Count()).ThenBy(x => x.Key))
        {
            var chip = new FilterChip { Name = grp.Key, Count = grp.Count(), IsChecked = checkedGenres.Contains(grp.Key) };
            chip.PropertyChanged += (_, _) => ScheduleFilter();
            GenreChips.Add(chip);
        }
        TagChips.Clear();
        foreach (var grp in games.Where(g => g.Meta != null)
                     .SelectMany(g => g.Meta!.Tags.Where(t => t.Spoiler == 0 && t.Rating >= 1 && (t.Category != "ero" || AppServices.Settings.Current.ShowEroTags)).Select(t => t.Name))
                     .GroupBy(x => x).OrderByDescending(x => x.Count()).ThenBy(x => x.Key))
        {
            var chip = new FilterChip { Name = grp.Key, Count = grp.Count(), IsChecked = checkedTags.Contains(grp.Key) };
            chip.PropertyChanged += (_, _) => ScheduleFilter();
            TagChips.Add(chip);
        }
        Developers = games.Where(g => g.Meta != null).SelectMany(g => g.Meta!.Developers).Distinct().OrderBy(x => x).ToList();
        OnPropertyChanged(nameof(Developers));
        Translators = games.SelectMany(g => g.Translators).Distinct(StringComparer.OrdinalIgnoreCase).OrderBy(x => x, StringComparer.CurrentCultureIgnoreCase).ToList();
        OnPropertyChanged(nameof(Translators));
        if (TranslatorFilter != null && !Translators.Contains(TranslatorFilter, StringComparer.OrdinalIgnoreCase)) TranslatorFilter = null;
        OnPropertyChanged(nameof(VisibleGenres));
        OnPropertyChanged(nameof(VisibleTags));
    }

    private static bool VisibleByHidden(Game g) => !g.Hidden || AppServices.Settings.Current.ShowHiddenGames;

    private bool MatchesCategory(Game g, string key)
    {
        switch (key)
        {
            case "all": return true;
            case "fav": return g.Favorite;
            case "recent": return g.LastPlayedUtc != null;
            case "added": return (DateTime.UtcNow - g.DateAddedUtc).TotalDays <= 30;
            case "review": return g.VndbId == null && g.IdentifyState is IdentifyState.Pending or IdentifyState.NotFound;
            case "missing": return g.IsMissing;
            case "steam": return g.SteamAppId != null;
            default:
                if (key.StartsWith('s') && int.TryParse(key[1..], out var st)) return (int)g.Status == st;
                if (key.StartsWith('c') && long.TryParse(key[1..], out var cid))
                    return AppServices.Library.Collections.FirstOrDefault(c => c.Id == cid)?.GameIds.Contains(g.Id) == true;
                return true;
        }
    }

    private void UpdateCounts()
    {
        var games = _items.Values.Select(i => i.Game).Where(VisibleByHidden).ToList();
        foreach (var c in Categories) c.Count = games.Count(g => MatchesCategory(g, c.Key));
        foreach (var c in CollectionItems) c.Count = games.Count(g => MatchesCategory(g, c.Key));
        UpdateCategoryVisibility();
    }

    /// <summary>Пустые категории скрываются автоматически и появляются, как только в них есть игры. «Все игры» видны всегда.</summary>
    public void UpdateCategoryVisibility()
    {
        foreach (var c in Categories)
            c.IsVisible = c.Key == "all" || (c.Pinned ?? (c.Count > 0 || c.IsSelected));
        if (SelectedCategory is { IsCollection: false, IsVisible: false }) SelectedCategory = Categories[0];
    }

    /// <summary>Ручная видимость категории: null — автоматически.</summary>
    public void SetCategoryVisibility(string key, bool? visible)
    {
        AppServices.Settings.Update(s =>
        {
            if (visible == null) s.SidebarCategoryVisibility.Remove(key);
            else s.SidebarCategoryVisibility[key] = visible.Value;
        });
        UpdateCategoryVisibility();
    }

    public void ResetCategoryVisibility()
    {
        AppServices.Settings.Update(s => s.SidebarCategoryVisibility.Clear());
        UpdateCategoryVisibility();
    }

    private void ScheduleFilter()
    {
        _refilterTimer.Stop();
        _refilterTimer.Start();
    }

    partial void OnSearchTextChanged(string value) => ScheduleFilter();
    partial void OnDeveloperFilterChanged(string? value) => ScheduleFilter();
    partial void OnTranslatorFilterChanged(string? value) => ScheduleFilter();
    partial void OnYearFromChanged(string value) => ScheduleFilter();
    partial void OnYearToChanged(string value) => ScheduleFilter();
    partial void OnMinVndbRatingChanged(double value) => ScheduleFilter();
    partial void OnMinUserRatingChanged(double value) => ScheduleFilter();
    partial void OnMinHoursChanged(string value) => ScheduleFilter();
    partial void OnMaxHoursChanged(string value) => ScheduleFilter();
    partial void OnFavoritesOnlyChanged(bool value) => ScheduleFilter();
    partial void OnGenreSearchChanged(string value)
    {
        if (!string.IsNullOrWhiteSpace(value) && !GenresExpanded) GenresExpanded = true;
        OnPropertyChanged(nameof(VisibleGenres));
    }
    partial void OnTagSearchChanged(string value)
    {
        if (!string.IsNullOrWhiteSpace(value) && !TagsExpanded) TagsExpanded = true;
        OnPropertyChanged(nameof(VisibleTags));
    }

    partial void OnSelectedCategoryChanged(SidebarItem? oldValue, SidebarItem? newValue)
    {
        if (oldValue != null) oldValue.IsSelected = false;
        if (newValue != null) newValue.IsSelected = true;
        HeaderTitle = newValue?.Name ?? "Все игры";
        ApplyFilter();
        // ушли с пустой категории — она может скрыться
        if (oldValue is { IsCollection: false }) UpdateCategoryVisibility();
    }

    partial void OnSortChanged(SortOption value)
    {
        AppServices.Settings.Update(s => s.SortBy = value.Key);
        ApplyFilter();
    }

    partial void OnSortDescendingChanged(bool value)
    {
        AppServices.Settings.Update(s => s.SortDescending = value);
        ApplyFilter();
    }

    partial void OnIsGridChanged(bool value) => AppServices.Settings.Update(s => s.ViewMode = value ? "Grid" : "List");

    partial void OnCoverWidthChanged(double value)
    {
        OnPropertyChanged(nameof(CoverHeight));
        BuildRows();
        _saveCoverTimer ??= new DispatcherTimer { Interval = TimeSpan.FromSeconds(1) };
        _saveCoverTimer.Stop();
        _saveCoverTimer.Tick -= SaveCover;
        _saveCoverTimer.Tick += SaveCover;
        _saveCoverTimer.Start();
    }

    private DispatcherTimer? _saveCoverTimer;
    private void SaveCover(object? sender, EventArgs e)
    {
        _saveCoverTimer?.Stop();
        AppServices.Settings.Update(s => s.CoverWidth = CoverWidth);
    }

    private static double? ParseD(string s) => double.TryParse(s.Replace(',', '.'), System.Globalization.NumberStyles.Any, System.Globalization.CultureInfo.InvariantCulture, out var d) ? d : null;

    public void ApplyFilter()
    {
        var key = SelectedCategory?.Key ?? "all";
        var q = SearchText.Trim();
        var genres = GenreChips.Where(c => c.IsChecked).Select(c => c.Name).ToList();
        var tags = TagChips.Where(c => c.IsChecked).Select(c => c.Name).ToList();
        SelectedGenreCount = genres.Count;
        SelectedTagCount = tags.Count;
        var yFrom = ParseD(YearFrom); var yTo = ParseD(YearTo);
        var hMin = ParseD(MinHours); var hMax = ParseD(MaxHours);

        int active = genres.Count + tags.Count + (DeveloperFilter != null ? 1 : 0) + (TranslatorFilter != null ? 1 : 0) + (yFrom != null ? 1 : 0) + (yTo != null ? 1 : 0)
                     + (MinVndbRating > 0 ? 1 : 0) + (MinUserRating > 0 ? 1 : 0) + (hMin != null ? 1 : 0) + (hMax != null ? 1 : 0) + (FavoritesOnly ? 1 : 0);
        ActiveFilterCount = active;

        IEnumerable<GameItem> src = _items.Values.Where(i => VisibleByHidden(i.Game) && MatchesCategory(i.Game, key));
        if (q.Length > 0)
        {
            src = src.Where(i =>
                i.Title.Contains(q, StringComparison.OrdinalIgnoreCase) ||
                i.Game.FolderPath.Contains(q, StringComparison.OrdinalIgnoreCase) ||
                (i.Game.Meta != null && (i.Game.Meta.AllNames().Any(n => n.Contains(q, StringComparison.OrdinalIgnoreCase)) ||
                                         i.Game.Meta.Developers.Any(d => d.Contains(q, StringComparison.OrdinalIgnoreCase)))) ||
                i.Game.Translators.Any(t => t.Contains(q, StringComparison.OrdinalIgnoreCase)));
        }
        if (genres.Count > 0) src = src.Where(i => genres.All(gn => i.Game.Genres.Contains(gn)));
        if (tags.Count > 0) src = src.Where(i => i.Game.Meta != null && tags.All(t => i.Game.Meta.Tags.Any(x => x.Name == t)));
        if (DeveloperFilter != null) src = src.Where(i => i.Game.Meta?.Developers.Contains(DeveloperFilter) == true);
        if (TranslatorFilter != null) src = src.Where(i => i.Game.Translators.Contains(TranslatorFilter, StringComparer.OrdinalIgnoreCase));
        if (yFrom != null) src = src.Where(i => i.Game.Year >= yFrom);
        if (yTo != null) src = src.Where(i => i.Game.Year <= yTo);
        if (MinVndbRating > 0) src = src.Where(i => i.Game.Meta?.Rating10 >= MinVndbRating);
        if (MinUserRating > 0) src = src.Where(i => i.Game.UserRating >= MinUserRating);
        if (hMin != null) src = src.Where(i => i.Game.TotalSeconds / 3600.0 >= hMin);
        if (hMax != null) src = src.Where(i => i.Game.TotalSeconds / 3600.0 <= hMax);
        if (FavoritesOnly) src = src.Where(i => i.Game.Favorite);

        // Сортировка (у «Недавно…» — фиксированная)
        var sortKey = key == "recent" ? "LastPlayed" : key == "added" ? "Added" : Sort.Key;
        bool desc = key is "recent" or "added" ? true : SortDescending;
        IOrderedEnumerable<GameItem> sorted = sortKey switch
        {
            "Playtime" => desc ? src.OrderByDescending(i => i.Game.TotalSeconds) : src.OrderBy(i => i.Game.TotalSeconds),
            "Added" => desc ? src.OrderByDescending(i => i.Game.DateAddedUtc) : src.OrderBy(i => i.Game.DateAddedUtc),
            "LastPlayed" => desc ? src.OrderByDescending(i => i.Game.LastPlayedUtc ?? DateTime.MinValue) : src.OrderBy(i => i.Game.LastPlayedUtc ?? DateTime.MaxValue),
            "VndbRating" => desc ? src.OrderByDescending(i => i.Game.Meta?.Rating ?? -1) : src.OrderBy(i => i.Game.Meta?.Rating ?? 1000),
            "UserRating" => desc ? src.OrderByDescending(i => i.Game.UserRating ?? -1) : src.OrderBy(i => i.Game.UserRating ?? 1000),
            "Year" => desc ? src.OrderByDescending(i => i.Game.Meta?.Released ?? "") : src.OrderBy(i => string.IsNullOrEmpty(i.Game.Meta?.Released) ? "9999" : i.Game.Meta!.Released),
            _ => desc ? src.OrderByDescending(i => i.Title, StringComparer.CurrentCultureIgnoreCase) : src.OrderBy(i => i.Title, StringComparer.CurrentCultureIgnoreCase),
        };
        // Тот же запрос (категория, поиск, фильтры, сортировка) — значит, это фоновое обновление
        // (метаданные, размер, синхронизация): позиция прокрутки должна остаться на месте.
        var signature = string.Join("\u001f", key, q, string.Join(",", genres), string.Join(",", tags), DeveloperFilter, TranslatorFilter,
            YearFrom, YearTo, MinHours, MaxHours, MinVndbRating, MinUserRating, FavoritesOnly, sortKey, desc, AppServices.Settings.Current.ShowHiddenGames);
        KeepScroll = signature == _lastSignature;
        _lastSignature = signature;

        var list = sorted.ThenBy(i => i.Title, StringComparer.CurrentCultureIgnoreCase).ToList();
        if (!list.SequenceEqual(Filtered)) Filtered = list;
        BuildRows();
    }

    private string? _lastSignature;

    /// <summary>Последнее обновление списка — фоновое (тот же запрос): представление сохраняет позицию прокрутки.</summary>
    public bool KeepScroll { get; private set; } = true;

    /// <summary>Позиция прокрутки библиотеки — восстанавливается при возврате со страницы игры и после фоновых обновлений.</summary>
    public double SavedGridOffset { get; set; }
    public double SavedListOffset { get; set; }

    public void SetAvailableWidth(double w)
    {
        if (Math.Abs(w - _availableWidth) < 4) return;
        _availableWidth = w;
        BuildRows();
    }

    private int _lastColumns;
    private void BuildRows()
    {
        const double gap = 18;
        int cols = Math.Max(1, (int)((_availableWidth + gap) / (CoverWidth + gap)));
        _lastColumns = cols;
        var rows = new List<GameRow>();
        for (int i = 0; i < Filtered.Count; i += cols)
            rows.Add(new GameRow { Items = Filtered.Skip(i).Take(cols).ToList() });
        // Те же игры в том же порядке — не пересоздаём строки (иначе список сбрасывает прокрутку)
        if (rows.Count == Rows.Count && rows.Zip(Rows).All(p => p.First.Items.SequenceEqual(p.Second.Items))) return;
        Rows = rows;
    }

    [RelayCommand]
    private void ResetFilters()
    {
        foreach (var c in GenreChips) c.IsChecked = false;
        foreach (var c in TagChips) c.IsChecked = false;
        DeveloperFilter = null;
        TranslatorFilter = null;
        YearFrom = YearTo = MinHours = MaxHours = "";
        MinVndbRating = MinUserRating = 0;
        FavoritesOnly = false;
        GenreSearch = "";
        TagSearch = "";
        ApplyFilter();
    }

    [RelayCommand] private void ToggleFilters() => FiltersOpen = !FiltersOpen;
    [RelayCommand] private void ToggleGenresExpanded() => GenresExpanded = !GenresExpanded;
    [RelayCommand] private void ToggleTagsExpanded() => TagsExpanded = !TagsExpanded;
    [RelayCommand] private void SelectCategory(SidebarItem item) => SelectedCategory = item;
    [RelayCommand] private void Open(GameItem item) => OpenRequested?.Invoke(item);
    [RelayCommand] private void Play(GameItem item) => AppServices.Runtime.Play(item.Game);
    [RelayCommand] private void ToggleSortDirection() => SortDescending = !SortDescending;

    [RelayCommand]
    private void OpenVndb(GameItem item)
    {
        if (item.HasVndb) Shell.OpenUrl(item.VndbUrl);
    }

    [RelayCommand]
    private void OpenSteam(GameItem item)
    {
        if (item.Game.SteamAppId is int id && item.SteamAvailable) Fluo.Core.Library.SteamLibrary.OpenInLibrary(id);
    }

    [RelayCommand]
    private void ToggleFavorite(GameItem item)
    {
        item.Game.Favorite = !item.Game.Favorite;
        AppServices.Library.Save(item.Game);
    }

    [RelayCommand]
    private void NewCollection()
    {
        var name = Dialogs.Dialogs.Input("Новая коллекция", "Название коллекции:");
        if (name != null) AppServices.Library.CreateCollection(name);
    }

    [RelayCommand]
    private void RenameCollection(SidebarItem item)
    {
        if (item.Collection == null) return;
        var name = Dialogs.Dialogs.Input("Переименовать коллекцию", "Новое название:", item.Collection.Name);
        if (name != null) AppServices.Library.RenameCollection(item.Collection, name);
    }

    [RelayCommand]
    private void DeleteCollection(SidebarItem item)
    {
        if (item.Collection == null) return;
        if (Dialogs.Dialogs.Confirm("Удалить коллекцию", $"Удалить коллекцию «{item.Collection.Name}»? Игры останутся в библиотеке.", "Удалить", danger: true))
            AppServices.Library.DeleteCollection(item.Collection);
    }
}
