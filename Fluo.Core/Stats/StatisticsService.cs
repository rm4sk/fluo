using Fluo.Core.Data;
using Fluo.Core.Models;

namespace Fluo.Core.Stats;

public sealed record CountItem(string Label, double Value, string? Extra = null);

public sealed class LibraryStatistics
{
    public int TotalGames { get; init; }
    public double TotalHours { get; init; }
    public int PlayedGames { get; init; }
    public int CompletedGames { get; init; }
    public int SessionsCount { get; init; }
    public double AverageSessionMinutes { get; init; }
    public double? AverageUserRating { get; init; }
    public int RatedGames { get; init; }
    public int LinkedToVndb { get; init; }
    public int ScreenshotsCount { get; init; }
    public long TotalCharsRead { get; init; }
    public long TotalLinesRead { get; init; }
    public int AverageCharsPerHour { get; init; }
    public List<CountItem> ByStatus { get; init; } = new();
    public List<CountItem> TopGenres { get; init; } = new();
    public List<CountItem> GenreHours { get; init; } = new();
    public List<CountItem> TopTags { get; init; } = new();
    public List<CountItem> TopDevelopers { get; init; } = new();
    public List<CountItem> HoursByMonth { get; init; } = new();
    public List<CountItem> HoursByWeekday { get; init; } = new();
    public List<CountItem> TopByPlaytime { get; init; } = new();
    public List<CountItem> ByYear { get; init; } = new();
    public List<CountItem> UserRatingDistribution { get; init; } = new();
    public bool HasAnyPlaytime => TotalHours > 0;
}

/// <summary>Статистика считается только по реальным данным локальной БД (игры + сессии).</summary>
public static class StatisticsService
{
    public static string StatusName(GameStatus s) => s switch
    {
        GameStatus.NotStarted => "Не начата",
        GameStatus.Playing => "Прохожу",
        GameStatus.Paused => "Приостановлена",
        GameStatus.Completed => "Пройдена",
        GameStatus.Postponed => "Отложена",
        GameStatus.Dropped => "Брошена",
        _ => s.ToString(),
    };

    public static LibraryStatistics Compute(IReadOnlyList<Game> allGames, Database db, bool includeHidden, int topGenres, int months)
    {
        var games = allGames.Where(g => includeHidden || !g.Hidden).ToList();
        var ids = games.Select(g => g.Id).ToHashSet();
        var sessions = db.GetAllSessions().Where(s => ids.Contains(s.GameId)).ToList();
        var shots = db.GetScreenshotCounts().Where(kv => ids.Contains(kv.Key)).Sum(kv => kv.Value);

        var genreCount = new Dictionary<string, int>();
        var genreHours = new Dictionary<string, double>();
        var tagCount = new Dictionary<string, int>();
        var devCount = new Dictionary<string, int>();
        foreach (var g in games)
        {
            foreach (var genre in g.Genres)
            {
                genreCount[genre] = genreCount.GetValueOrDefault(genre) + 1;
                genreHours[genre] = genreHours.GetValueOrDefault(genre) + g.TotalSeconds / 3600.0;
            }
            if (g.Meta != null)
            {
                foreach (var t in g.Meta.Tags.Where(t => t.Spoiler == 0 && t.Category == "cont" && t.Rating >= 1.5))
                    tagCount[t.Name] = tagCount.GetValueOrDefault(t.Name) + 1;
                foreach (var d in g.Meta.Developers)
                    devCount[d] = devCount.GetValueOrDefault(d) + 1;
            }
        }

        // Часы по месяцам: сессия относится к месяцу начала (локальное время)
        var now = DateTime.Now;
        var monthsList = new List<CountItem>();
        for (int i = months - 1; i >= 0; i--)
        {
            var m = new DateTime(now.Year, now.Month, 1).AddMonths(-i);
            var sec = sessions.Where(s => { var l = s.StartUtc.ToLocalTime(); return l.Year == m.Year && l.Month == m.Month; }).Sum(s => s.DurationSeconds);
            monthsList.Add(new CountItem(m.ToString("MMM yy", new System.Globalization.CultureInfo("ru-RU")), Math.Round(sec / 3600.0, 1)));
        }

        var weekdays = new[] { "Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Вс" };
        var byWeekday = weekdays.Select((name, idx) => new CountItem(name, Math.Round(
            sessions.Where(s => ((int)s.StartUtc.ToLocalTime().DayOfWeek + 6) % 7 == idx).Sum(s => s.DurationSeconds) / 3600.0, 1))).ToList();

        var rated = games.Where(g => g.UserRating.HasValue).ToList();
        long totalChars = sessions.Sum(s => s.CharsRead);
        long totalLines = sessions.Sum(s => s.LinesRead);
        long charsSecs = sessions.Where(s => s.CharsRead > 0 && s.DurationSeconds > 0).Sum(s => s.DurationSeconds);
        int avgCph = charsSecs >= 30 ? (int)Math.Round(totalChars * 3600.0 / charsSecs) : 0;
        return new LibraryStatistics
        {
            TotalGames = games.Count,
            TotalHours = Math.Round(games.Sum(g => g.TotalSeconds) / 3600.0, 1),
            PlayedGames = games.Count(g => g.TotalSeconds > 0),
            CompletedGames = games.Count(g => g.Status == GameStatus.Completed),
            SessionsCount = sessions.Count,
            AverageSessionMinutes = sessions.Count > 0 ? Math.Round(sessions.Average(s => s.DurationSeconds) / 60.0, 0) : 0,
            AverageUserRating = rated.Count > 0 ? Math.Round(rated.Average(g => g.UserRating!.Value), 1) : null,
            RatedGames = rated.Count,
            LinkedToVndb = games.Count(g => g.VndbId != null),
            ScreenshotsCount = shots,
            TotalCharsRead = totalChars,
            TotalLinesRead = totalLines,
            AverageCharsPerHour = avgCph,
            ByStatus = Enum.GetValues<GameStatus>().Select(s => new CountItem(StatusName(s), games.Count(g => g.Status == s))).ToList(),
            TopGenres = genreCount.OrderByDescending(kv => kv.Value).ThenBy(kv => kv.Key).Take(topGenres).Select(kv => new CountItem(kv.Key, kv.Value)).ToList(),
            GenreHours = genreHours.Where(kv => kv.Value > 0).OrderByDescending(kv => kv.Value).Take(topGenres).Select(kv => new CountItem(kv.Key, Math.Round(kv.Value, 1))).ToList(),
            TopTags = tagCount.OrderByDescending(kv => kv.Value).Take(15).Select(kv => new CountItem(kv.Key, kv.Value)).ToList(),
            TopDevelopers = devCount.OrderByDescending(kv => kv.Value).Take(10).Select(kv => new CountItem(kv.Key, kv.Value)).ToList(),
            HoursByMonth = monthsList,
            HoursByWeekday = byWeekday,
            TopByPlaytime = games.Where(g => g.TotalSeconds > 0).OrderByDescending(g => g.TotalSeconds).Take(10)
                .Select(g => new CountItem(g.DisplayTitle, Math.Round(g.TotalSeconds / 3600.0, 1))).ToList(),
            ByYear = games.Where(g => g.Year.HasValue).GroupBy(g => g.Year!.Value).OrderBy(x => x.Key)
                .Select(x => new CountItem(x.Key.ToString(), x.Count())).ToList(),
            UserRatingDistribution = Enumerable.Range(1, 10).Select(r => new CountItem(r.ToString(), rated.Count(g => (int)Math.Floor(g.UserRating!.Value) == r))).ToList(),
        };
    }
}
