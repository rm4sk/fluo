using Fluo.Core.Data;
using Fluo.Core.Media;
using Fluo.Core.Models;
using Fluo.Core.Settings;

namespace Fluo.Core.Library;

/// <summary>Библиотека игр: кэш в памяти + операции добавления/сканирования/удаления.</summary>
public sealed class LibraryService
{
    private readonly Database _db;
    private readonly SettingsService _settings;
    private readonly object _sync = new();
    private List<Game> _games = new();
    private List<Collection> _collections = new();

    public event Action? GamesChanged;
    public event Action<Game>? GameUpdated;
    public event Action? CollectionsChanged;

    public LibraryService(Database db, SettingsService settings)
    {
        _db = db; _settings = settings;
    }

    public Database Db => _db;

    /// <summary>
    /// Определение визуальных новелл среди игр Steam: AppID → id VN в VNDB (не-VN в результат не попадают).
    /// Исключение VndbException с IsNetworkError — VNDB недоступен.
    /// </summary>
    public Func<IReadOnlyCollection<int>, CancellationToken, Task<Dictionary<int, string>>>? SteamVnResolver { get; set; }

    public IReadOnlyList<Game> Games { get { lock (_sync) return _games.ToList(); } }
    public IReadOnlyList<Collection> Collections { get { lock (_sync) return _collections.ToList(); } }

    public Game? Find(long id) { lock (_sync) return _games.FirstOrDefault(g => g.Id == id); }

    public void Load()
    {
        var games = _db.GetAllGames();
        var cols = _db.GetCollections();
        lock (_sync) { _games = games; _collections = cols; }
        GamesChanged?.Invoke();
        CollectionsChanged?.Invoke();
    }

    public void Save(Game g)
    {
        _db.UpdateGame(g);
        GameUpdated?.Invoke(g);
    }

    public void NotifyUpdated(Game g) => GameUpdated?.Invoke(g);

    /// <summary>Добавление одной папки. Исключение, если папка уже в библиотеке (дубликаты не создаются).</summary>
    public Game AddFolder(string folder, DetectionResult? detection = null)
    {
        folder = Path.GetFullPath(folder).TrimEnd('\\');
        if (!Directory.Exists(folder)) throw new DirectoryNotFoundException("Папка не найдена: " + folder);
        lock (_sync)
        {
            var key = Database.FolderKey(folder);
            if (_games.Any(g => Database.FolderKey(g.FolderPath) == key))
                throw new InvalidOperationException("Эта папка уже есть в библиотеке.");
        }
        var det = detection ?? ExecutableDetector.Detect(folder, _settings.Current.ScanDepth);
        var name = Path.GetFileName(folder);
        var g = new Game
        {
            Title = TitleMatcher.CleanFolderName(name),
            FolderPath = folder,
            Engine = det.Engine,
            ExePath = det.Best?.RelativePath,
            ExeSize = det.Best?.Size ?? 0,
            DateAddedUtc = DateTime.UtcNow,
        };
        g.Fingerprint = ExecutableDetector.Fingerprint(folder, g.ExePath, g.ExeSize);
        if (_settings.Current.SteamDetectVn) g.SteamAppId = SteamLibrary.AppIdForFolder(folder);
        _db.InsertGame(g);
        lock (_sync) _games.Add(g);
        GamesChanged?.Invoke();
        Log.Info($"Добавлена игра «{g.Title}» ({folder}), движок {g.Engine}, exe {g.ExePath ?? "—"}" + (g.SteamAppId != null ? $", Steam {g.SteamAppId}" : ""));
        return g;
    }

    /// <summary>Сканирование директорий; возвращает новые добавленные игры (для очереди автоопределения VNDB).</summary>
    public async Task<(List<Game> added, ScanResult result)> ScanAsync(CancellationToken ct, IProgress<string>? progress = null)
    {
        var s = _settings.Current;
        var roots = s.ScanRoots.ToList();
        var excluded = s.ExcludedPaths.ToList();
        var existing = Games;
        var result = await Task.Run(() => LibraryScanner.Scan(roots, excluded, existing, s.ScanDepth, ct, progress, s.SteamDetectVn), ct);

        var added = new List<Game>();
        if (result.SteamCandidates.Count > 0 || result.SteamKnown.Count > 0)
            await ProcessSteamAsync(result, added, progress, ct);
        foreach (var c in result.NewFolders)
        {
            try { added.Add(AddFolder(c.Folder, c.Detection)); }
            catch (Exception ex) { result.Errors.Add($"{c.Folder}: {ex.Message}"); }
        }
        foreach (var (game, newFolder) in result.Moved)
        {
            Log.Info($"Игра «{game.Title}» перемещена: {game.FolderPath} → {newFolder}");
            game.FolderPath = newFolder;
            game.IsMissing = false;
            try { _db.UpdateGame(game); } catch (Exception ex) { result.Errors.Add(ex.Message); }
        }
        foreach (var g in result.Missing) { g.IsMissing = true; _db.UpdateGame(g); }
        foreach (var g in result.Reappeared) { g.IsMissing = false; _db.UpdateGame(g); }
        GamesChanged?.Invoke();
        return (added, result);
    }

    /// <summary>
    /// Какие из Steam AppID — визуальные новеллы (appid → id VN). Ответы кэшируются: «VN» — навсегда, «не VN» — на 30 дней.
    /// null — VNDB недоступен (проверка повторится при следующем сканировании).
    /// </summary>
    private async Task<Dictionary<int, string>?> ResolveSteamAsync(IReadOnlyCollection<int> appIds, ScanResult result, CancellationToken ct)
    {
        var s = _settings.Current;
        var now = DateTime.UtcNow;
        var map = new Dictionary<int, string>();
        var unknown = new List<int>();
        foreach (var id in appIds.Distinct())
        {
            if (s.SteamVnCache.TryGetValue(id, out var vn)) map[id] = vn;
            else if (!(s.SteamNonVnChecked.TryGetValue(id, out var t) && now - t < TimeSpan.FromDays(30))) unknown.Add(id);
        }
        if (unknown.Count == 0) return map;
        if (SteamVnResolver == null) return null;
        Dictionary<int, string> found;
        try { found = await SteamVnResolver(unknown, ct); }
        catch (OperationCanceledException) { throw; }
        catch (Exception ex)
        {
            Log.Warn("Steam: не удалось проверить игры по VNDB — " + ex.Message);
            result.Errors.Add("Steam: VNDB недоступен, игры из Steam будут проверены при следующем сканировании.");
            return null;
        }
        _settings.Update(x =>
        {
            foreach (var id in unknown)
            {
                if (found.TryGetValue(id, out var vn)) { x.SteamVnCache[id] = vn; x.SteamNonVnChecked.Remove(id); }
                else x.SteamNonVnChecked[id] = now;
            }
        });
        foreach (var kv in found) map[kv.Key] = kv.Value;
        return map;
    }

    /// <summary>
    /// Игры из библиотек Steam. Новые: добавляются только визуальные новеллы (AppID есть у релизов VNDB).
    /// Уже добавленные (в т.ч. старыми версиями Fluo): новеллам ставится AppID и они заново определяются в VNDB по AppID,
    /// не-новеллы теряют значок Steam и попадают в список «убрать из библиотеки?» (решает пользователь).
    /// </summary>
    private async Task ProcessSteamAsync(ScanResult result, List<Game> added, IProgress<string>? progress, CancellationToken ct)
    {
        var s = _settings.Current;
        var ids = result.SteamCandidates.Select(a => a.AppId).Concat(result.SteamKnown.Select(k => k.appId)).ToList();
        progress?.Report($"Steam: поиск визуальных новелл среди {ids.Distinct().Count()} игр…");
        var vns = await ResolveSteamAsync(ids, result, ct);

        // Ложные записи старых версий (папка Steam целиком как «игра») предлагаем убрать в любом случае
        foreach (var bg in result.SteamBogus)
            if (!s.SteamNonVnKept.Contains(bg.Id)) result.SteamNonVnInLibrary.Add(bg);
        if (vns == null) return;

        foreach (var app in result.SteamCandidates)
        {
            if (!vns.TryGetValue(app.AppId, out var vnId)) continue;
            try
            {
                var det = await Task.Run(() => ExecutableDetector.Detect(app.Folder, s.ScanDepth), ct);
                var g = AddFolder(app.Folder, det);
                g.SteamAppId = app.AppId;
                if (!string.IsNullOrWhiteSpace(app.Name)) g.Title = app.Name;
                _db.UpdateGame(g);
                added.Add(g);
                Log.Info($"Steam: визуальная новелла «{app.Name}» (app {app.AppId}, VNDB {vnId})");
            }
            catch (Exception ex) { result.Errors.Add($"{app.Folder}: {ex.Message}"); }
        }
        var skipped = result.SteamCandidates.Where(a => !vns.ContainsKey(a.AppId)).ToList();
        if (skipped.Count > 0)
            Log.Info("Steam: пропущены (нет в VNDB): " + string.Join(", ", skipped.Select(a => $"{a.Name} ({a.AppId})")));

        foreach (var (g, appId) in result.SteamKnown)
        {
            bool changed = false;
            if (vns.ContainsKey(appId))
            {
                if (g.SteamAppId != appId) { g.SteamAppId = appId; changed = true; }
                if (g.VndbId == null && g.IdentifyState != IdentifyState.Manual)
                {
                    g.IdentifyState = IdentifyState.None;
                    changed = true;
                    result.ToIdentify.Add(g);
                }
            }
            else
            {
                if (g.SteamAppId != null) { g.SteamAppId = null; changed = true; }
                if (!s.SteamNonVnKept.Contains(g.Id)) result.SteamNonVnInLibrary.Add(g);
            }
            if (changed)
                try { _db.UpdateGame(g); GameUpdated?.Invoke(g); } catch (Exception ex) { result.Errors.Add(ex.Message); }
        }
    }

    /// <summary>Пользователь решил оставить эти игры Steam (не VN) в библиотеке — больше не предлагать убрать.</summary>
    public void KeepSteamNonVn(IEnumerable<Game> games) =>
        _settings.Update(x => { foreach (var g in games) if (!x.SteamNonVnKept.Contains(g.Id)) x.SteamNonVnKept.Add(g.Id); });

    /// <summary>Удаление записи из библиотеки. Игровые файлы НЕ удаляются никогда.</summary>
    public void Remove(Game g, bool deleteLauncherFiles, bool excludeFromScan)
    {
        if (deleteLauncherFiles)
        {
            foreach (var sh in _db.GetScreenshots(g.Id))
                try { if (sh.FilePath.StartsWith('@')) File.Delete(sh.FullPath); } catch { }
            try
            {
                var dir = Path.Combine(AppPaths.ScreenshotsDir, g.Id.ToString());
                if (Directory.Exists(dir) && !Directory.EnumerateFileSystemEntries(dir).Any()) Directory.Delete(dir);
            }
            catch { }
            ImageStore.DeleteGameImages(g.Id);
        }
        _db.DeleteGame(g.Id);
        if (excludeFromScan)
            _settings.Update(s => { if (!s.ExcludedPaths.Contains(g.FolderPath, StringComparer.OrdinalIgnoreCase)) s.ExcludedPaths.Add(g.FolderPath); });
        lock (_sync)
        {
            _games.RemoveAll(x => x.Id == g.Id);
            foreach (var c in _collections) c.GameIds.Remove(g.Id);
        }
        GamesChanged?.Invoke();
    }

    /// <summary>Указать новое расположение папки игры (если она перемещена вручную).</summary>
    public void Relocate(Game g, string newFolder)
    {
        newFolder = Path.GetFullPath(newFolder).TrimEnd('\\');
        lock (_sync)
        {
            var key = Database.FolderKey(newFolder);
            if (_games.Any(x => x.Id != g.Id && Database.FolderKey(x.FolderPath) == key))
                throw new InvalidOperationException("Эта папка уже принадлежит другой игре в библиотеке.");
        }
        g.FolderPath = newFolder;
        g.IsMissing = !Directory.Exists(newFolder);
        if (g.ExePath != null && !Path.IsPathRooted(g.ExePath) && !File.Exists(Path.Combine(newFolder, g.ExePath)))
        {
            var det = ExecutableDetector.Detect(newFolder, _settings.Current.ScanDepth);
            if (det.Best != null) { g.ExePath = det.Best.RelativePath; g.ExeSize = det.Best.Size; g.Engine = det.Engine; }
        }
        _db.UpdateGame(g);
        GameUpdated?.Invoke(g);
    }

    // ---------- Коллекции ----------
    public Collection CreateCollection(string name)
    {
        var id = _db.CreateCollection(name);
        var c = new Collection { Id = id, Name = name };
        lock (_sync) _collections.Add(c);
        CollectionsChanged?.Invoke();
        return c;
    }

    public void RenameCollection(Collection c, string name)
    {
        _db.RenameCollection(c.Id, name);
        c.Name = name;
        CollectionsChanged?.Invoke();
    }

    public void DeleteCollection(Collection c)
    {
        _db.DeleteCollection(c.Id);
        lock (_sync) _collections.RemoveAll(x => x.Id == c.Id);
        CollectionsChanged?.Invoke();
    }

    public void SetInCollection(Collection c, Game g, bool value)
    {
        _db.SetInCollection(c.Id, g.Id, value);
        if (value) c.GameIds.Add(g.Id); else c.GameIds.Remove(g.Id);
        CollectionsChanged?.Invoke();
    }
}
