using System.Windows;
using CommunityToolkit.Mvvm.ComponentModel;
using CommunityToolkit.Mvvm.Input;
using Fluo.App.Controls;
using Fluo.App.Services;
using Fluo.Core;
using Fluo.Core.Models;
using Fluo.Core.Stats;

namespace Fluo.App.ViewModels;

/// <summary>Карточка сводного показателя на странице статистики.</summary>
public sealed record StatCard(string Icon, string Title, string Value, string? Sub);

/// <summary>
/// Страница «Статистика»: показатели и диаграммы по реальным данным локальной библиотеки.
/// Расчёт выполняется в фоне (Task.Run); при отсутствии данных диаграммы показывают «Нет данных».
/// </summary>
public sealed partial class StatsViewModel : ObservableObject
{
    private static readonly IReadOnlyList<ChartItem> None = Array.Empty<ChartItem>();
    private int _version;

    [ObservableProperty] private bool _isLoading;
    [ObservableProperty] private bool _hasStats;
    [ObservableProperty] private bool _isLibraryEmpty;
    [ObservableProperty] private bool _showContent;
    [ObservableProperty] private bool _isFirstLoad = true;
    [ObservableProperty] private string? _error;
    [ObservableProperty] private string _scopeText = "";
    [ObservableProperty] private string? _updatedText;

    [ObservableProperty] private IReadOnlyList<StatCard> _cards = Array.Empty<StatCard>();
    [ObservableProperty] private IReadOnlyList<ChartItem> _topGenres = None;
    [ObservableProperty] private IReadOnlyList<ChartItem> _genreHours = None;
    [ObservableProperty] private IReadOnlyList<ChartItem> _hoursByMonth = None;
    [ObservableProperty] private IReadOnlyList<ChartItem> _hoursByWeekday = None;
    [ObservableProperty] private IReadOnlyList<ChartItem> _byStatus = None;
    [ObservableProperty] private IReadOnlyList<ChartItem> _topByPlaytime = None;
    [ObservableProperty] private IReadOnlyList<ChartItem> _topDevelopers = None;
    [ObservableProperty] private IReadOnlyList<ChartItem> _topTags = None;
    [ObservableProperty] private IReadOnlyList<ChartItem> _ratingDistribution = None;
    [ObservableProperty] private IReadOnlyList<ChartItem> _byYear = None;

    [ObservableProperty] private string _statusCenter = "";
    [ObservableProperty] private string _monthsCaption = "";
    [ObservableProperty] private string _monthsUnit = "";
    [ObservableProperty] private string _weekdayUnit = "";
    [ObservableProperty] private string _genresCaption = "";
    [ObservableProperty] private string _ratingCaption = "";

    public StatsViewModel()
    {
        _ = LoadAsync();
    }

    [RelayCommand]
    private Task Refresh() => LoadAsync();

    [RelayCommand]
    private void OpenSettings()
    {
        SettingsViewModel.PendingSection = "stats";
        if (Application.Current.MainWindow is MainWindow mw) mw.ViewModel.ShowSettingsCommand.Execute(null);
    }

    [RelayCommand]
    private void AddLibraryFolder()
    {
        if (Application.Current.MainWindow is MainWindow mw) mw.ViewModel.AddLibraryFolderCommand.Execute(null);
    }

    public async Task LoadAsync()
    {
        int ver = ++_version;
        IsLoading = true;
        Error = null;
        var s = AppServices.Settings.Current;
        bool includeHidden = s.StatsIncludeHidden;
        int topN = Math.Clamp(s.StatsTopGenres, 3, 50);
        int months = Math.Clamp(s.StatsMonths, 1, 60);
        var games = AppServices.Library.Games;
        var db = AppServices.Db;
        try
        {
            var (st, exact) = await Task.Run(() =>
            {
                var stats = StatisticsService.Compute(games, db, includeHidden, topN, months);
                return (stats, ComputeExact(games, db, includeHidden, topN, months));
            });
            if (ver != _version) return;
            Apply(st, exact, includeHidden, months);
        }
        catch (Exception ex)
        {
            if (ver != _version) return;
            Log.Error("Статистика", ex);
            Error = "Не удалось подсчитать статистику: " + ex.Message;
        }
        finally
        {
            if (ver == _version) { IsLoading = false; IsFirstLoad = false; }
        }
    }

    /// <summary>Размер папок всех игр и хранилища скриншотов — в фоне, после основных показателей.</summary>
    private async Task LoadSizesAsync(int ver, bool includeHidden)
    {
        var folders = AppServices.Library.Games.Where(g => (includeHidden || !g.Hidden) && !g.IsMissing)
            .Select(g => g.FolderPath.TrimEnd('\\')).Distinct(StringComparer.OrdinalIgnoreCase).ToList();
        try
        {
            var (games, counted, shots) = await Task.Run(() =>
            {
                long sum = 0;
                // вложенные папки (игра внутри папки другой игры) не считаем дважды
                var roots = new List<string>();
                foreach (var f in folders.OrderBy(f => f.Length))
                    if (!roots.Any(r => f.StartsWith(r + "\\", StringComparison.OrdinalIgnoreCase))) roots.Add(f);
                foreach (var f in roots)
                    if (Fluo.Core.Library.FolderSize.Compute(f) is long b) sum += b;
                Fluo.Core.Library.FolderSize.Invalidate(AppPaths.ScreenshotsDir);
                var sh = Fluo.Core.Library.FolderSize.Compute(AppPaths.ScreenshotsDir) ?? 0;
                return (sum, folders.Count, sh);
            });
            if (ver != _version) return;
            var list = Cards.ToList();
            int i = list.FindIndex(c => c.Title == "Место на диске");
            if (i >= 0) list[i] = list[i] with { Value = Format.FileSize(games), Sub = $"{counted} {Format.Plural(counted, "игра", "игры", "игр")} · папки игр" };
            i = list.FindIndex(c => c.Title == "Скриншоты на диске");
            if (i >= 0) list[i] = list[i] with { Value = Format.FileSize(shots), Sub = "хранилище Fluo" };
            Cards = list;
        }
        catch (Exception ex) { Log.Warn("Размер на диске: " + ex.Message); }
    }

    /// <summary>Временные показатели в точных секундах (в StatisticsService часы округлены до 0,1 — короткие сессии там превращаются в ноль).</summary>
    private sealed class ExactTime
    {
        public long TotalSeconds;
        public int PlayedGames;
        public List<(string Label, long Seconds, string? Tip)> TopGames = new();
        public List<(string Label, long Seconds)> GenreSeconds = new();
        public List<(string Label, long Seconds)> MonthSeconds = new();
        public List<(string Label, long Seconds)> WeekdaySeconds = new();
    }

    private static ExactTime ComputeExact(IReadOnlyList<Game> all, Fluo.Core.Data.Database db, bool includeHidden, int topN, int months)
    {
        var games = all.Where(g => includeHidden || !g.Hidden).ToList();
        var ids = games.Select(g => g.Id).ToHashSet();
        var sessions = db.GetAllSessions().Where(x => ids.Contains(x.GameId) && x.DurationSeconds > 0).ToList();
        var r = new ExactTime
        {
            TotalSeconds = games.Sum(g => g.TotalSeconds),
            PlayedGames = games.Count(g => g.TotalSeconds > 0),
        };
        r.TopGames = games.Where(g => g.TotalSeconds > 0).OrderByDescending(g => g.TotalSeconds).Take(10)
            .Select(g => (g.DisplayTitle, g.TotalSeconds, (string?)$"{g.DisplayTitle}\n{Format.Duration(g.TotalSeconds)} · {StatisticsService.StatusName(g.Status)}")).ToList();

        var genre = new Dictionary<string, long>();
        foreach (var g in games.Where(g => g.TotalSeconds > 0))
            foreach (var gn in g.Genres) genre[gn] = genre.GetValueOrDefault(gn) + g.TotalSeconds;
        r.GenreSeconds = genre.OrderByDescending(kv => kv.Value).ThenBy(kv => kv.Key).Take(topN).Select(kv => (kv.Key, kv.Value)).ToList();

        var now = DateTime.Now;
        var first = new DateTime(now.Year, now.Month, 1);
        for (int i = months - 1; i >= 0; i--)
        {
            var m = first.AddMonths(-i);
            long sec = sessions.Where(x => { var l = x.StartUtc.ToLocalTime(); return l.Year == m.Year && l.Month == m.Month; }).Sum(x => x.DurationSeconds);
            var label = m.ToString("MMM", Format.Ru).TrimEnd('.') + (m.Month == 1 || i == months - 1 ? " " + m.ToString("yy") : "");
            r.MonthSeconds.Add((label, sec));
        }
        var names = new[] { "Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Вс" };
        for (int d = 0; d < 7; d++)
            r.WeekdaySeconds.Add((names[d], sessions.Where(x => ((int)x.StartUtc.ToLocalTime().DayOfWeek + 6) % 7 == d).Sum(x => x.DurationSeconds)));
        return r;
    }

    /// <summary>Перевод секунд в элементы диаграммы: единица — часы, либо минуты, если значения малы.</summary>
    private static (List<ChartItem> items, string unit) TimeItems(IEnumerable<(string Label, long Seconds)> src, Func<string, string>? tip = null)
    {
        var list = src.ToList();
        bool minutes = list.Count > 0 && list.Max(x => x.Seconds) < 2 * 3600;
        double div = minutes ? 60.0 : 3600.0;
        var items = list.Select(x => new ChartItem(x.Label, x.Seconds / div, Dur(x.Seconds),
            tip != null ? tip(x.Label) + ": " + Format.Duration(x.Seconds) : $"{x.Label}: {Format.Duration(x.Seconds)}")).ToList();
        return (items, minutes ? "в минутах" : "в часах");
    }

    private static string Dur(long seconds) => seconds <= 0 ? "0" : Format.HoursShort(seconds);

    private static string Num(double v) => v.ToString("N0", Format.Ru);
    private static string Pct(int part, int total) => total > 0 ? $"{part * 100.0 / total:0}%" : "—";
    private static string Games(double n) { int i = (int)Math.Round(n); return $"{i} {Format.Plural(i, "игра", "игры", "игр")}"; }

    private void Apply(LibraryStatistics st, ExactTime ex, bool includeHidden, int months)
    {
        IsLibraryEmpty = st.TotalGames == 0;
        ScopeText = includeHidden ? "По реальным данным вашей библиотеки, включая скрытые игры" : "По реальным данным вашей библиотеки · скрытые игры не учитываются";
        UpdatedText = "Обновлено " + DateTime.Now.ToString("HH:mm");

        int total = st.TotalGames;
        var avgSession = st.SessionsCount > 0 ? Format.Duration((long)Math.Round(st.AverageSessionMinutes * 60)) : "—";
        var perGame = ex.PlayedGames > 0 ? Dur(ex.TotalSeconds / ex.PlayedGames) : "—";
        Cards = new List<StatCard>
        {
            new("\uE8F1", "Визуальных новелл", Num(total), "в библиотеке"),
            new("\uE916", "Всего в играх", ex.TotalSeconds > 0 ? Dur(ex.TotalSeconds) : "—", ex.TotalSeconds > 0 ? Format.Duration(ex.TotalSeconds) : "время ещё не учтено"),
            new("\uE768", "Запускались", Num(st.PlayedGames), total > 0 ? $"{Pct(st.PlayedGames, total)} библиотеки" : null),
            new("\uE73E", "Пройдено", Num(st.CompletedGames), total > 0 ? $"{Pct(st.CompletedGames, total)} библиотеки" : null),
            new("\uE823", "Игровых сессий", Num(st.SessionsCount), st.SessionsCount > 0 ? "записано" : "пока нет"),
            new("\uE121", "Средняя сессия", avgSession, st.SessionsCount > 0 ? "продолжительность" : "нет сессий"),
            new("\uE8EF", "В среднем на игру", perGame, st.PlayedGames > 0 ? "среди запускавшихся" : "нет данных"),
            new("\uE734", "Средняя оценка", st.AverageUserRating is double r ? r.ToString("0.0", Format.Ru) : "—",
                st.RatedGames > 0 ? $"по {st.RatedGames} {Format.Plural(st.RatedGames, "оценке", "оценкам", "оценкам")}" : "оценок пока нет"),
            new("\uE71B", "Связано с VNDB", Num(st.LinkedToVndb), total > 0 ? $"из {total} · {Pct(st.LinkedToVndb, total)}" : null),
            new("\uE722", "Скриншотов", Num(st.ScreenshotsCount), "в галереях игр"),
            new("\uEDA2", "Место на диске", "…", "подсчёт размера игр"),
            new("\uEB9F", "Скриншоты на диске", "…", "подсчёт"),
        };
        if (st.TotalCharsRead > 0)
        {
            var list = Cards.ToList();
            list.Add(new("\uE8F2", "Прочитано символов", Num(st.TotalCharsRead),
                st.TotalLinesRead > 0 ? $"{Num(st.TotalLinesRead)} строк" : "по трекеру чтения"));
            if (st.AverageCharsPerHour > 0)
                list.Add(new("\uEC4A", "Скорость чтения", $"{Num(st.AverageCharsPerHour)} симв/ч", "средняя по сессиям с текстом"));
            Cards = list;
        }
        _ = LoadSizesAsync(_version, includeHidden);

        TopGenres = st.TopGenres.Select(c => new ChartItem(c.Label, c.Value, Num(c.Value), $"{c.Label}: {Games(c.Value)}")).ToList();
        (GenreHours, _) = TimeItems(ex.GenreSeconds);
        (HoursByMonth, MonthsUnit) = TimeItems(ex.MonthSeconds);
        (HoursByWeekday, WeekdayUnit) = TimeItems(ex.WeekdaySeconds);
        TopByPlaytime = ex.TopGames.Select(x => new ChartItem(x.Label, x.Seconds / 3600.0, Dur(x.Seconds), x.Tip)).ToList();
        TopDevelopers = st.TopDevelopers.Select(c => new ChartItem(c.Label, c.Value, Num(c.Value), $"{c.Label}: {Games(c.Value)}")).ToList();
        TopTags = st.TopTags.Select(c => new ChartItem(c.Label, c.Value, Num(c.Value), $"{c.Label}: {Games(c.Value)}")).ToList();
        RatingDistribution = st.UserRatingDistribution.Select(c => new ChartItem(c.Label, c.Value, Num(c.Value), $"Оценка {c.Label}: {Games(c.Value)}")).ToList();
        ByYear = st.ByYear.Select(c => new ChartItem(c.Label, c.Value, Num(c.Value), $"{c.Label} год: {Games(c.Value)}")).ToList();

        var statusKeys = new Dictionary<string, string>
        {
            [StatisticsService.StatusName(GameStatus.NotStarted)] = "MutedBrush",
            [StatisticsService.StatusName(GameStatus.Playing)] = "Accent2Brush",
            [StatisticsService.StatusName(GameStatus.Paused)] = "WarningBrush",
            [StatisticsService.StatusName(GameStatus.Completed)] = "AccentBrush",
            [StatisticsService.StatusName(GameStatus.Postponed)] = "DangerBrush",
            [StatisticsService.StatusName(GameStatus.Dropped)] = "SubTextBrush",
        };
        ByStatus = st.ByStatus.Select(c => new ChartItem(c.Label, c.Value, Num(c.Value),
            $"{c.Label}: {Games(c.Value)} ({Pct((int)c.Value, total)})", statusKeys.GetValueOrDefault(c.Label))).ToList();
        StatusCenter = Num(total);

        MonthsCaption = $"последние {months} {Format.Plural(months, "месяц", "месяца", "месяцев")} · по дате начала сессии · {MonthsUnit}";
        GenresCaption = $"топ-{Math.Clamp(AppServices.Settings.Current.StatsTopGenres, 3, 50)}";
        RatingCaption = st.RatedGames > 0 ? $"ваши оценки · {st.RatedGames} {Format.Plural(st.RatedGames, "игра", "игры", "игр")}" : "ваши оценки";
        HasStats = true;
        ShowContent = !IsLibraryEmpty;
    }
}
