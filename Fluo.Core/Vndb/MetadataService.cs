using Fluo.Core.Data;
using Fluo.Core.Library;
using Fluo.Core.Media;
using Fluo.Core.Models;
using Fluo.Core.Settings;

namespace Fluo.Core.Vndb;

/// <summary>Автоопределение игр, привязка к VNDB, кэширование метаданных и изображений.</summary>
public sealed class MetadataService
{
    private readonly VndbClient _client;
    private readonly Database _db;
    private readonly SettingsService _settings;
    private readonly ImageStore _images;

    public MetadataService(VndbClient client, Database db, SettingsService settings, ImageStore images)
    {
        _client = client; _db = db; _settings = settings; _images = images;
    }

    public VndbClient Client => _client;

    /// <summary>Поиск кандидатов по строке с оценкой совпадения.</summary>
    public async Task<List<VnCandidate>> SearchAsync(string query, string? compareWith, CancellationToken ct)
    {
        var id = query.TrimStart().StartsWith("v", StringComparison.OrdinalIgnoreCase) || query.Contains("vndb.org") ? VndbClient.NormalizeId(query) : null;
        if (id != null && (query.Contains("vndb.org") || System.Text.RegularExpressions.Regex.IsMatch(query.Trim(), @"^v\d+$", System.Text.RegularExpressions.RegexOptions.IgnoreCase)))
        {
            var one = await _client.GetCandidateAsync(id, ct);
            if (one != null) { one.Score = 1; return new List<VnCandidate> { one }; }
        }
        var list = await _client.SearchAsync(query, 15, ct);
        var cmp = compareWith ?? query;
        foreach (var c in list) c.Score = ScoreCandidate(cmp, c);
        return list.OrderByDescending(c => c.Score).ToList();
    }

    /// <summary>
    /// Автоопределение по имени папки. Пробует очищенное имя, затем укороченные варианты
    /// (без подзаголовка), чтобы найти игру даже по неточному названию папки.
    /// </summary>
    public async Task<List<VnCandidate>> FindCandidatesForFolderAsync(Game g, CancellationToken ct)
    {
        var folderName = Path.GetFileName(g.FolderPath.TrimEnd('\\'));
        var clean = TitleMatcher.CleanFolderName(folderName);
        var queries = new List<string> { clean };
        foreach (var sep in new[] { " - ", ":", "~", "：" })
        {
            var i = clean.IndexOf(sep, StringComparison.Ordinal);
            if (i > 2) queries.Add(clean[..i].Trim());
        }
        var words = clean.Split(' ', StringSplitOptions.RemoveEmptyEntries);
        if (words.Length > 3) queries.Add(string.Join(' ', words.Take(3)));

        var all = new Dictionary<string, VnCandidate>();
        foreach (var q in queries.Distinct())
        {
            if (q.Length < 2) continue;
            var found = await _client.SearchAsync(q, 10, ct);
            foreach (var c in found)
            {
                c.Score = Math.Max(ScoreCandidate(clean, c), ScoreCandidate(folderName, c));
                if (!all.TryGetValue(c.Id, out var ex) || ex.Score < c.Score) all[c.Id] = c;
            }
            if (all.Values.Any(c => c.Score >= 0.97)) break;
        }
        return all.Values.OrderByDescending(c => c.Score).ToList();
    }

    /// <summary>Балл совпадения: основные названия — полный вес, псевдонимы (aliases) — 94%.</summary>
    public static double ScoreCandidate(string query, VnCandidate c) =>
        Math.Max(TitleMatcher.BestSimilarity(query, c.AllNames), 0.94 * TitleMatcher.BestSimilarity(query, c.Aliases));

    public enum AutoResult { Linked, NeedsChoice, NotFound, Offline }

    public async Task<(AutoResult result, List<VnCandidate> candidates)> AutoIdentifyAsync(Game g, CancellationToken ct)
    {
        // Игра из Steam: VN определяется точно — по AppID в ссылках релизов VNDB
        if (g.SteamAppId is int appId)
        {
            try
            {
                var map = await _client.FindVnBySteamAsync(new[] { appId }, ct);
                if (map.TryGetValue(appId, out var vnId))
                {
                    await LinkAsync(g, vnId, ct);
                    return (AutoResult.Linked, new());
                }
            }
            catch (VndbException ex) when (ex.IsNetworkError) { return (AutoResult.Offline, new()); }
        }

        List<VnCandidate> cands;
        try { cands = await FindCandidatesForFolderAsync(g, ct); }
        catch (VndbException ex) when (ex.IsNetworkError) { return (AutoResult.Offline, new()); }

        if (cands.Count == 0)
        {
            g.IdentifyState = IdentifyState.NotFound;
            _db.UpdateGame(g);
            return (AutoResult.NotFound, cands);
        }
        var s = _settings.Current;
        var top = cands[0];
        var secondC = cands.Count > 1 ? cands[1] : null;
        var second = secondC?.Score ?? 0;
        // Уверенное совпадение: высокий балл и заметный отрыв; либо почти точное совпадение у явно более известной VN
        bool confident = top.Score >= s.VndbAutoLinkThreshold &&
                         (top.Score - second >= 0.08 ||
                          (top.Score >= 0.97 && secondC != null && top.VoteCount >= 5 * Math.Max(1, secondC.VoteCount)));
        if (s.VndbAutoLink && confident)
        {
            await LinkAsync(g, top.Id, ct);
            return (AutoResult.Linked, cands);
        }
        g.IdentifyState = IdentifyState.Pending;
        _db.UpdateGame(g);
        return (AutoResult.NeedsChoice, cands);
    }

    public string PickTitle(VnMetadata m)
    {
        switch (_settings.Current.VndbTitleLanguage)
        {
            case "original":
                return m.AltTitle ?? m.Title;
            case "en":
                return m.Titles.FirstOrDefault(t => t.Lang == "en")?.Title ?? m.Title;
            case "ru":
                return m.Titles.FirstOrDefault(t => t.Lang == "ru")?.Title ?? m.Titles.FirstOrDefault(t => t.Lang == "en")?.Title ?? m.Title;
            default:
                return m.Title;
        }
    }

    /// <summary>Привязка игры к VNDB ID: загрузка метаданных, обложки и баннера.</summary>
    /// <summary>Все релизы VN в VNDB (включая машинные переводы и неофициальные).</summary>
    public Task<List<ReleaseInfo>> GetReleasesAsync(string vndbId, CancellationToken ct) => _client.GetReleasesAsync(vndbId, ct);

    public const int CurrentCharactersVersion = 2;

    /// <summary>Персонажи VN из кэша или VNDB (с сохранением в кэш метаданных).</summary>
    public async Task<List<VnCharacter>> GetCharactersAsync(Game g, bool forceRefresh, CancellationToken ct)
    {
        if (g.VndbId == null) return new();
        if (!forceRefresh && g.Meta?.Characters != null && g.Meta.CharactersVersion >= CurrentCharactersVersion)
            return g.Meta.Characters;
        var list = await _client.GetCharactersAsync(g.VndbId, ct);
        if (g.Meta != null)
        {
            g.Meta.Characters = list;
            g.Meta.CharactersVersion = CurrentCharactersVersion;
            _db.SaveMeta(g.Meta);
        }
        return list;
    }

    public async Task LinkAsync(Game g, string vndbId, CancellationToken ct, bool keepTitle = false)
    {
        var meta = await _client.GetVnAsync(vndbId, ct) ?? throw new VndbException($"VN {vndbId} не найдена в VNDB", false);
        _db.SaveMeta(meta);
        var changedVn = g.VndbId != meta.VndbId;
        if (changedVn) g.Release = null;   // релиз относится к прежней VN
        g.VndbId = meta.VndbId;
        g.Meta = meta;
        if (!keepTitle) g.Title = PickTitle(meta);
        g.IdentifyState = IdentifyState.Linked;
        g.MetaUpdatedUtc = DateTime.UtcNow;
        _db.UpdateGame(g);
        await UpdateImagesAsync(g, meta, force: changedVn, ct);
    }

    /// <summary>Обновление метаданных уже привязанной игры. Изображения перекачиваются только при необходимости.</summary>
    public async Task RefreshAsync(Game g, bool forceImages, CancellationToken ct)
    {
        if (g.VndbId == null) return;
        var meta = await _client.GetVnAsync(g.VndbId, ct);
        if (meta == null) throw new VndbException($"VN {g.VndbId} не найдена в VNDB (возможно, удалена или объединена).", false);
        var oldImage = g.Meta?.ImageUrl;
        var oldChars = g.Meta?.Characters;
        var oldCharsVer = g.Meta?.CharactersVersion ?? 0;
        if (oldChars != null)
        {
            try
            {
                meta.Characters = await _client.GetCharactersAsync(g.VndbId, ct);
                meta.CharactersVersion = CurrentCharactersVersion;
            }
            catch (Exception ex) when (ex is not OperationCanceledException)
            {
                Log.Warn($"Персонажи {g.VndbId}: {ex.Message}");
                meta.Characters = oldChars;
                meta.CharactersVersion = oldCharsVer;
            }
        }
        _db.SaveMeta(meta);
        g.Meta = meta;
        g.MetaUpdatedUtc = DateTime.UtcNow;
        _db.UpdateGame(g);
        await UpdateImagesAsync(g, meta, forceImages || oldImage != meta.ImageUrl, ct);
    }

    private async Task UpdateImagesAsync(Game g, VnMetadata meta, bool force, CancellationToken ct)
    {
        // Обложка
        if (!g.CustomCover && meta.ImageUrl != null)
        {
            var existing = AppPaths.FromStoragePath(g.CoverPath);
            if (force || existing == null || !File.Exists(existing))
            {
                try
                {
                    var path = await _images.DownloadAsync(meta.ImageUrl, AppPaths.CoversDir, ImageStore.CoverBase(g, false), ct);
                    g.CoverPath = AppPaths.ToStoragePath(path);
                    _db.UpdateGame(g);
                }
                catch (Exception ex) when (ex is not OperationCanceledException)
                {
                    Log.Warn($"Обложка {g.Title}: {ex.Message} (старая сохранена)");
                }
            }
        }
        // Баннер: первый «безопасный» скриншот VNDB
        if (!g.CustomBanner && _settings.Current.VndbUseScreenshotAsBanner)
        {
            var shot = meta.Screenshots.FirstOrDefault(s => s.Sexual < 0.5 && s.Violence < 1) ?? null;
            var existing = AppPaths.FromStoragePath(g.BannerPath);
            if (shot != null && (force || existing == null || !File.Exists(existing)))
            {
                try
                {
                    var path = await _images.DownloadAsync(shot.Url, AppPaths.BannersDir, ImageStore.BannerBase(g, false), ct);
                    g.BannerPath = AppPaths.ToStoragePath(path);
                    _db.UpdateGame(g);
                }
                catch (Exception ex) when (ex is not OperationCanceledException)
                {
                    Log.Warn($"Баннер {g.Title}: {ex.Message}");
                }
            }
        }
    }

    public bool IsStale(Game g)
    {
        var s = _settings.Current;
        if (!s.VndbAutoRefresh || g.VndbId == null) return false;
        var last = g.MetaUpdatedUtc ?? g.Meta?.FetchedUtc ?? DateTime.MinValue;
        return DateTime.UtcNow - last > TimeSpan.FromDays(Math.Max(1, s.VndbRefreshDays));
    }

    public void Unlink(Game g)
    {
        g.VndbId = null;
        g.Release = null;
        g.Meta = null;
        g.IdentifyState = IdentifyState.Manual;
        g.MetaUpdatedUtc = null;
        _db.UpdateGame(g);
    }
}
