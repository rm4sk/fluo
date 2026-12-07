using Fluo.Core.Data;
using Fluo.Core.Models;

namespace Fluo.Core.Library;

public sealed class ScanCandidate
{
    public string Folder { get; init; } = "";
    public DetectionResult Detection { get; init; } = new();
}

public sealed class ScanResult
{
    public List<ScanCandidate> NewFolders { get; } = new();
    public List<(Game game, string newFolder)> Moved { get; } = new();
    public List<Game> Missing { get; } = new();
    public List<Game> Reappeared { get; } = new();
    public List<string> Errors { get; } = new();
    /// <summary>Новые игры из библиотек Steam (ещё не проверены на «визуальную новеллу»).</summary>
    public List<SteamApp> SteamCandidates { get; } = new();
    /// <summary>Игры библиотеки, найденные в папке Steam, у которых ещё не записан AppID.</summary>
    public List<(Game game, int appId)> SteamKnown { get; } = new();
    public int FoldersChecked { get; set; }
}

/// <summary>Сканирование директорий библиотеки. Только чтение файловой системы — ничего не изменяет в игровых папках.</summary>
public static class LibraryScanner
{
    public static bool IsExcluded(string path, IEnumerable<string> excluded)
    {
        var key = Database.FolderKey(path);
        foreach (var e in excluded)
        {
            var ek = Database.FolderKey(e);
            if (key == ek || key.StartsWith(ek + "\\")) return true;
        }
        return false;
    }

    private static bool HasExeShallow(string dir, int depth)
    {
        try
        {
            if (Directory.EnumerateFiles(dir, "*.exe").Any()) return true;
            if (depth <= 0) return false;
            foreach (var d in Directory.EnumerateDirectories(dir))
                if (HasExeShallow(d, depth - 1)) return true;
        }
        catch { }
        return false;
    }

    /// <summary>
    /// Папка-группа (например «D:\VN\Key\» с несколькими играми внутри): в ней самой и на первом уровне нет exe,
    /// но есть ≥2 подпапки, содержащие exe.
    /// </summary>
    private static bool IsGroupFolder(string dir)
    {
        try
        {
            if (Directory.EnumerateFiles(dir, "*.exe").Any()) return false;
            int gamesInside = 0;
            foreach (var sub in Directory.EnumerateDirectories(dir))
            {
                if (Directory.EnumerateFiles(sub, "*.exe").Any()) gamesInside++;
                else if (HasExeShallow(sub, 1)) return false; // exe глубже — это одна игра со вложенной структурой
            }
            return gamesInside >= 2;
        }
        catch { return false; }
    }

    public static List<string> FindGameFolders(string root, IReadOnlyCollection<string> excluded, int depth, CancellationToken ct, int groupLevels = 2)
    {
        var result = new List<string>();
        if (!Directory.Exists(root)) return result;
        IEnumerable<string> subs;
        try { subs = Directory.GetDirectories(root); } catch { return result; }
        foreach (var sub in subs)
        {
            ct.ThrowIfCancellationRequested();
            try
            {
                var attr = File.GetAttributes(sub);
                if ((attr & (FileAttributes.Hidden | FileAttributes.System)) != 0) continue;
            }
            catch { continue; }
            if (IsExcluded(sub, excluded)) continue;
            var name = Path.GetFileName(sub);
            if (name.StartsWith('$') || name.Equals("System Volume Information", StringComparison.OrdinalIgnoreCase)) continue;

            if (groupLevels > 0 && IsGroupFolder(sub))
                result.AddRange(FindGameFolders(sub, excluded, depth, ct, groupLevels - 1));
            else if (HasExeShallow(sub, depth))
                result.Add(sub);
        }
        return result;
    }

    public static ScanResult Scan(IReadOnlyCollection<string> roots, IReadOnlyCollection<string> excluded, IReadOnlyList<Game> existing, int depth, CancellationToken ct, IProgress<string>? progress = null, bool steamMode = false)
    {
        var res = new ScanResult();
        var known = existing.ToDictionary(g => Database.FolderKey(g.FolderPath));

        // 1. Существующие записи: пропали / вернулись
        foreach (var g in existing)
        {
            bool exists = Directory.Exists(g.FolderPath);
            if (!exists && !g.IsMissing) res.Missing.Add(g);
            else if (exists && g.IsMissing) res.Reappeared.Add(g);
        }
        var missingPool = existing.Where(g => !Directory.Exists(g.FolderPath)).ToList();

        // 2. Новые папки
        foreach (var root in roots)
        {
            ct.ThrowIfCancellationRequested();
            if (!Directory.Exists(root)) { res.Errors.Add($"Директория недоступна: {root}"); continue; }
            progress?.Report($"Сканирование {root}…");
            // Библиотека Steam: игры берутся из манифестов appmanifest_*.acf, а не по поиску exe
            if (steamMode && SteamLibrary.FindCommonDir(root) is { } common)
            {
                var queued = new HashSet<int>(res.SteamCandidates.Select(a => a.AppId));
                foreach (var app in SteamLibrary.ReadApps(common))
                {
                    ct.ThrowIfCancellationRequested();
                    res.FoldersChecked++;
                    if (IsExcluded(app.Folder, excluded)) continue;
                    if (known.TryGetValue(Database.FolderKey(app.Folder), out var g))
                    {
                        if (g.SteamAppId != app.AppId) res.SteamKnown.Add((g, app.AppId));
                    }
                    else if (queued.Add(app.AppId)) res.SteamCandidates.Add(app);
                }
                continue;
            }
            foreach (var folder in FindGameFolders(root, excluded, depth, ct))
            {
                ct.ThrowIfCancellationRequested();
                res.FoldersChecked++;
                if (known.ContainsKey(Database.FolderKey(folder))) continue;
                progress?.Report($"Анализ {Path.GetFileName(folder)}…");
                var det = ExecutableDetector.Detect(folder, depth);
                if (det.Best == null) continue;

                // 3. Перемещение: та же игра (отпечаток / имя папки + exe) среди пропавших
                var fp = ExecutableDetector.Fingerprint(folder, det.Best.RelativePath, det.Best.Size);
                var moved = missingPool.FirstOrDefault(m => m.Fingerprint == fp)
                            ?? missingPool.FirstOrDefault(m =>
                                string.Equals(Path.GetFileName(m.FolderPath.TrimEnd('\\')), Path.GetFileName(folder), StringComparison.OrdinalIgnoreCase)
                                && m.ExePath != null && !Path.IsPathRooted(m.ExePath)
                                && File.Exists(Path.Combine(folder, m.ExePath)));
                if (moved != null)
                {
                    missingPool.Remove(moved);
                    res.Missing.Remove(moved);
                    res.Moved.Add((moved, folder));
                    continue;
                }
                res.NewFolders.Add(new ScanCandidate { Folder = folder, Detection = det });
            }
        }
        return res;
    }
}
