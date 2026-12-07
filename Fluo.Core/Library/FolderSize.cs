using System.Collections.Concurrent;

namespace Fluo.Core.Library;

/// <summary>Размер папки на диске (сумма размеров файлов, без перехода по ссылкам/junction). Результаты кэшируются на 30 минут.</summary>
public static class FolderSize
{
    private static readonly ConcurrentDictionary<string, (long Size, DateTime At)> Cache = new(StringComparer.OrdinalIgnoreCase);
    private static readonly TimeSpan Ttl = TimeSpan.FromMinutes(30);

    public static long? TryGetCached(string dir) =>
        Cache.TryGetValue(dir, out var c) && DateTime.UtcNow - c.At < Ttl ? c.Size : null;

    public static void Invalidate(string dir) => Cache.TryRemove(dir, out _);

    /// <summary>Считает размер (блокирующе — вызывать в фоне). Недоступная папка — null.</summary>
    public static long? Compute(string dir, CancellationToken ct = default)
    {
        if (TryGetCached(dir) is { } cached) return cached;
        if (!Directory.Exists(dir)) return null;
        long total = 0;
        var opts = new EnumerationOptions
        {
            RecurseSubdirectories = true,
            IgnoreInaccessible = true,
            AttributesToSkip = FileAttributes.ReparsePoint,
            ReturnSpecialDirectories = false,
        };
        try
        {
            foreach (var f in new DirectoryInfo(dir).EnumerateFiles("*", opts))
            {
                ct.ThrowIfCancellationRequested();
                try { total += f.Length; } catch { }
            }
        }
        catch (OperationCanceledException) { throw; }
        catch (Exception ex) { Log.Warn($"Размер папки {dir}: {ex.Message}"); }
        Cache[dir] = (total, DateTime.UtcNow);
        return total;
    }

    public static Task<long?> ComputeAsync(string dir, CancellationToken ct = default) => Task.Run(() => Compute(dir, ct), ct);
}
