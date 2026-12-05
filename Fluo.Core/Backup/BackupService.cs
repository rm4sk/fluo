using System.IO.Compression;
using System.Security.Cryptography;
using System.Text.Json;
using Fluo.Core.Data;
using Fluo.Core.Settings;
using Microsoft.Data.Sqlite;

namespace Fluo.Core.Backup;

public sealed class BackupManifest
{
    public string App { get; set; } = "Fluo";
    public int FormatVersion { get; set; } = 1;
    public string AppVersion { get; set; } = "";
    public int SchemaVersion { get; set; }
    public DateTime CreatedUtc { get; set; }
    public string Machine { get; set; } = "";
    public int Games { get; set; }
    public List<BackupFile> Files { get; set; } = new();
}

public sealed class BackupFile
{
    public string Path { get; set; } = "";
    public long Size { get; set; }
    public string Sha256 { get; set; } = "";
}

public sealed class VerifyReport
{
    public bool Ok => Errors.Count == 0;
    public List<string> Errors { get; } = new();
    public BackupManifest? Manifest { get; set; }
    public int FilesChecked { get; set; }
}

/// <summary>
/// Резервное копирование: один zip-архив (*.fluobackup) с БД (согласованная копия через Online Backup API),
/// настройками, обложками, баннерами, скриншотами и manifest.json с SHA-256 каждого файла.
/// Игровые файлы в архив не входят и при восстановлении не затрагиваются.
/// </summary>
public sealed class BackupService
{
    public const string Extension = ".fluobackup";
    private readonly Database _db;
    private readonly SettingsService _settings;

    public BackupService(Database db, SettingsService settings) { _db = db; _settings = settings; }

    public static string AppVersion => typeof(BackupService).Assembly.GetName().Version?.ToString(3) ?? "1.0.0";

    public async Task CreateAsync(string destZip, bool includeScreenshots, IProgress<string>? progress, CancellationToken ct)
    {
        await Task.Run(() =>
        {
            var tmpDir = Path.Combine(AppPaths.TempDir, "backup_" + Guid.NewGuid().ToString("N"));
            Directory.CreateDirectory(tmpDir);
            var tmpZip = destZip + ".partial";
            try
            {
                progress?.Report("Копирование базы данных…");
                var dbCopy = Path.Combine(tmpDir, "library.db");
                _db.BackupTo(dbCopy);
                SqliteConnection.ClearAllPools();
                var settingsCopy = Path.Combine(tmpDir, "settings.json");
                File.WriteAllText(settingsCopy, JsonSerializer.Serialize(_settings.Current, SettingsService.Json));

                var entries = new List<(string zipPath, string file)>
                {
                    ("library.db", dbCopy),
                    ("settings.json", settingsCopy),
                };
                void AddDir(string dir, string prefix)
                {
                    if (!Directory.Exists(dir)) return;
                    foreach (var f in Directory.EnumerateFiles(dir, "*", SearchOption.AllDirectories))
                        entries.Add((prefix + "/" + Path.GetRelativePath(dir, f).Replace('\\', '/'), f));
                }
                AddDir(AppPaths.CoversDir, "Covers");
                AddDir(AppPaths.BannersDir, "Banners");
                if (includeScreenshots) AddDir(AppPaths.ScreenshotsDir, "Screenshots");

                var manifest = new BackupManifest
                {
                    AppVersion = AppVersion,
                    SchemaVersion = Database.SchemaVersion,
                    CreatedUtc = DateTime.UtcNow,
                    Machine = Environment.MachineName,
                };
                using (var c = _db.Open()) manifest.Games = Convert.ToInt32(new SqliteCommand("SELECT COUNT(*) FROM games", c).ExecuteScalar());

                if (File.Exists(tmpZip)) File.Delete(tmpZip);
                using (var fs = new FileStream(tmpZip, FileMode.CreateNew))
                using (var zip = new ZipArchive(fs, ZipArchiveMode.Create))
                {
                    int i = 0;
                    foreach (var (zipPath, file) in entries)
                    {
                        ct.ThrowIfCancellationRequested();
                        if (++i % 20 == 0) progress?.Report($"Архивация файлов: {i}/{entries.Count}");
                        var level = zipPath.EndsWith(".jpg") || zipPath.EndsWith(".png") || zipPath.EndsWith(".webp")
                            ? CompressionLevel.NoCompression : CompressionLevel.Optimal;
                        var entry = zip.CreateEntry(zipPath, level);
                        using var src = new FileStream(file, FileMode.Open, FileAccess.Read, FileShare.ReadWrite);
                        using var sha = SHA256.Create();
                        using var dst = entry.Open();
                        using (var cs = new CryptoStream(dst, sha, CryptoStreamMode.Write, leaveOpen: true))
                        {
                            src.CopyTo(cs);
                            cs.FlushFinalBlock();
                        }
                        manifest.Files.Add(new BackupFile { Path = zipPath, Size = src.Length, Sha256 = Convert.ToHexString(sha.Hash!) });
                    }
                    var me = zip.CreateEntry("manifest.json", CompressionLevel.Optimal);
                    using var ms = me.Open();
                    JsonSerializer.Serialize(ms, manifest, SettingsService.Json);
                }
                progress?.Report("Проверка архива…");
                var report = VerifyInternal(tmpZip, ct);
                if (!report.Ok) throw new InvalidDataException("Созданный архив не прошёл проверку: " + string.Join("; ", report.Errors.Take(3)));
                File.Move(tmpZip, destZip, true);
                Log.Info($"Резервная копия создана: {destZip} ({manifest.Files.Count} файлов)");
            }
            finally
            {
                try { Directory.Delete(tmpDir, true); } catch { }
                try { if (File.Exists(tmpZip)) File.Delete(tmpZip); } catch { }
            }
        }, ct);
    }

    public Task<VerifyReport> VerifyAsync(string zipPath, CancellationToken ct) => Task.Run(() => VerifyInternal(zipPath, ct), ct);

    private static VerifyReport VerifyInternal(string zipPath, CancellationToken ct)
    {
        var rep = new VerifyReport();
        try
        {
            using var zip = ZipFile.OpenRead(zipPath);
            var me = zip.GetEntry("manifest.json");
            if (me == null) { rep.Errors.Add("В архиве нет manifest.json — это не резервная копия Fluo."); return rep; }
            using (var ms = me.Open()) rep.Manifest = JsonSerializer.Deserialize<BackupManifest>(ms, SettingsService.Json);
            var m = rep.Manifest;
            if (m == null || m.App != "Fluo") { rep.Errors.Add("Некорректный manifest.json."); return rep; }
            if (m.FormatVersion > 1) rep.Errors.Add("Архив создан более новой версией Fluo (формат " + m.FormatVersion + ").");
            if (m.SchemaVersion > Database.SchemaVersion) rep.Errors.Add($"База в архиве новее (схема {m.SchemaVersion}), чем поддерживает эта версия ({Database.SchemaVersion}).");
            if (!m.Files.Any(f => f.Path == "library.db")) rep.Errors.Add("В архиве отсутствует база данных.");

            foreach (var f in m.Files)
            {
                ct.ThrowIfCancellationRequested();
                if (f.Path.Contains("..") || Path.IsPathRooted(f.Path)) { rep.Errors.Add("Недопустимый путь в архиве: " + f.Path); continue; }
                var e = zip.GetEntry(f.Path);
                if (e == null) { rep.Errors.Add("Отсутствует файл: " + f.Path); continue; }
                using var s = e.Open();
                using var sha = SHA256.Create();
                var hash = Convert.ToHexString(sha.ComputeHash(s));
                if (!hash.Equals(f.Sha256, StringComparison.OrdinalIgnoreCase)) rep.Errors.Add("Повреждён файл (контрольная сумма): " + f.Path);
                rep.FilesChecked++;
            }

            // Проверка целостности самой БД
            var dbEntry = zip.GetEntry("library.db");
            if (dbEntry != null)
            {
                var tmp = Path.Combine(AppPaths.TempDir, "verify_" + Guid.NewGuid().ToString("N") + ".db");
                try
                {
                    dbEntry.ExtractToFile(tmp, true);
                    var res = Database.IntegrityCheck(tmp);
                    if (!res.Equals("ok", StringComparison.OrdinalIgnoreCase)) rep.Errors.Add("База данных в архиве повреждена: " + res);
                }
                catch (Exception ex) { rep.Errors.Add("Не удалось проверить базу данных: " + ex.Message); }
                finally { SqliteConnection.ClearAllPools(); try { File.Delete(tmp); } catch { } }
            }
        }
        catch (InvalidDataException ex) { rep.Errors.Add("Архив повреждён: " + ex.Message); }
        catch (OperationCanceledException) { throw; }
        catch (Exception ex) { rep.Errors.Add("Ошибка чтения архива: " + ex.Message); }
        return rep;
    }

    /// <summary>
    /// Восстановление. Текущие данные лаунчера переносятся в папку _before_restore_*, затем распаковывается архив.
    /// Вызывать только после успешной проверки и когда соединения с БД закрыты (приложение затем перезапускается).
    /// </summary>
    public string Restore(string zipPath)
    {
        var report = VerifyInternal(zipPath, CancellationToken.None);
        if (!report.Ok) throw new InvalidDataException(string.Join("\n", report.Errors.Take(5)));
        SqliteConnection.ClearAllPools();

        var root = AppPaths.DataRoot;
        var safety = Path.Combine(root, "_before_restore_" + DateTime.Now.ToString("yyyyMMdd_HHmmss"));
        Directory.CreateDirectory(safety);
        foreach (var name in new[] { "library.db", "library.db-wal", "library.db-shm", "settings.json" })
        {
            var p = Path.Combine(root, name);
            if (File.Exists(p)) File.Move(p, Path.Combine(safety, name));
        }
        foreach (var dir in new[] { "Covers", "Banners", "Screenshots" })
        {
            var p = Path.Combine(root, dir);
            if (Directory.Exists(p)) Directory.Move(p, Path.Combine(safety, dir));
        }
        try
        {
            using var zip = ZipFile.OpenRead(zipPath);
            foreach (var f in report.Manifest!.Files)
            {
                var dest = Path.GetFullPath(Path.Combine(root, f.Path.Replace('/', '\\')));
                if (!dest.StartsWith(Path.GetFullPath(root), StringComparison.OrdinalIgnoreCase)) continue;
                Directory.CreateDirectory(Path.GetDirectoryName(dest)!);
                zip.GetEntry(f.Path)!.ExtractToFile(dest, true);
            }
            foreach (var d in new[] { AppPaths.CoversDir, AppPaths.BannersDir, AppPaths.ScreenshotsDir }) Directory.CreateDirectory(d);
        }
        catch
        {
            // Откат: возвращаем прежние данные
            Log.Error("Ошибка распаковки — откат восстановления");
            foreach (var name in new[] { "library.db", "settings.json" })
                try { var p = Path.Combine(root, name); if (File.Exists(p)) File.Delete(p); } catch { }
            foreach (var dir in new[] { "Covers", "Banners", "Screenshots" })
                try { var p = Path.Combine(root, dir); if (Directory.Exists(p)) Directory.Delete(p, true); } catch { }
            foreach (var e in Directory.EnumerateFileSystemEntries(safety))
            {
                var dest = Path.Combine(root, Path.GetFileName(e));
                if (File.Exists(e)) File.Move(e, dest, true); else Directory.Move(e, dest);
            }
            throw;
        }
        Log.Info($"Восстановлено из {zipPath}; прежние данные сохранены в {safety}");
        return safety;
    }

    /// <summary>Автоматическое резервное копирование по расписанию. Возвращает путь созданного архива или null.</summary>
    public async Task<string?> RunAutoBackupIfDueAsync(CancellationToken ct)
    {
        var s = _settings.Current;
        if (!s.AutoBackupEnabled) return null;
        if (s.LastAutoBackupUtc.HasValue && DateTime.UtcNow - s.LastAutoBackupUtc.Value < TimeSpan.FromDays(Math.Max(1, s.AutoBackupIntervalDays)))
            return null;
        var folder = string.IsNullOrWhiteSpace(s.AutoBackupFolder) ? AppPaths.BackupsDir : s.AutoBackupFolder!;
        Directory.CreateDirectory(folder);
        var file = Path.Combine(folder, $"Fluo-auto-{DateTime.Now:yyyyMMdd-HHmm}{Extension}");
        await CreateAsync(file, s.BackupIncludeScreenshots, null, ct);
        _settings.Update(x => x.LastAutoBackupUtc = DateTime.UtcNow);
        // Храним только N последних автокопий
        var old = Directory.GetFiles(folder, "Fluo-auto-*" + Extension).OrderByDescending(f => f).Skip(Math.Max(1, s.AutoBackupKeep));
        foreach (var f in old) try { File.Delete(f); } catch { }
        return file;
    }
}
