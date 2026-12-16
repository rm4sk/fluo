using System.Collections.Concurrent;
using System.IO;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using Fluo.Core;

namespace Fluo.App.Services;

/// <summary>
/// Асинхронная загрузка изображений с уменьшением при декодировании (DecodePixelWidth) и кэшем.
/// Файл открывается целиком в память и сразу закрывается — изображения можно заменять/удалять во время работы.
/// </summary>
public static class ImageLoader
{
    private static readonly ConcurrentDictionary<string, WeakReference<BitmapSource>> Cache = new();
    private static readonly SemaphoreSlim Throttle = new(4);
    private static readonly SemaphoreSlim RemoteThrottle = new(4);

    private static string Key(string path, int w) => $"{path}|{w}";

    public static BitmapSource? TryGetCached(string path, int decodeWidth) =>
        Cache.TryGetValue(Key(path, decodeWidth), out var wr) && wr.TryGetTarget(out var bmp) ? bmp : null;

    public static void Invalidate(string? path)
    {
        if (path == null) return;
        foreach (var k in Cache.Keys.Where(k => k.StartsWith(path + "|", StringComparison.OrdinalIgnoreCase)).ToList())
            Cache.TryRemove(k, out _);
    }

    public static BitmapSource? LoadSync(string path, int decodeWidth)
    {
        try
        {
            if (!File.Exists(path)) return null;
            var bytes = File.ReadAllBytes(path);
            using var ms = new MemoryStream(bytes);
            var bi = new BitmapImage();
            bi.BeginInit();
            bi.CacheOption = BitmapCacheOption.OnLoad;
            bi.CreateOptions = BitmapCreateOptions.IgnoreColorProfile;
            if (decodeWidth > 0) bi.DecodePixelWidth = decodeWidth;
            bi.StreamSource = ms;
            bi.EndInit();
            bi.Freeze();
            Cache[Key(path, decodeWidth)] = new WeakReference<BitmapSource>(bi);
            return bi;
        }
        catch (Exception ex)
        {
            Log.Warn($"Не удалось загрузить изображение {path}: {ex.Message}");
            return null;
        }
    }

    public static async Task<BitmapSource?> LoadAsync(string? path, int decodeWidth)
    {
        if (string.IsNullOrEmpty(path)) return null;
        var cached = TryGetCached(path, decodeWidth);
        if (cached != null) return cached;
        await Throttle.WaitAsync();
        try { return await Task.Run(() => LoadSync(path, decodeWidth)); }
        finally { Throttle.Release(); }
    }

    /// <summary>Загрузка удалённого изображения с дисковым кэшем (для портретов персонажей VNDB).</summary>
    public static async Task<BitmapSource?> LoadCachedRemoteAsync(string? url, string cacheDir, string fileBase, int decodeWidth, CancellationToken ct = default)
    {
        if (string.IsNullOrWhiteSpace(url)) return null;
        string? FindCached()
        {
            if (!Directory.Exists(cacheDir)) return null;
            foreach (var f in Directory.EnumerateFiles(cacheDir, fileBase + ".*"))
                if (!f.EndsWith(".tmp", StringComparison.OrdinalIgnoreCase)) return f;
            return null;
        }
        var existing = FindCached();
        if (existing != null) return await LoadAsync(existing, decodeWidth);

        await RemoteThrottle.WaitAsync(ct);
        try
        {
            existing = FindCached();
            if (existing != null) return await LoadAsync(existing, decodeWidth);
            var data = await AppServices.Metadata.Client.Http.GetByteArrayAsync(url, ct);
            if (!Fluo.Core.Media.ImageStore.LooksLikeImage(data)) return null;
            Directory.CreateDirectory(cacheDir);
            var ext = data[0] == 0x89 ? ".png" : data[0] == 'R' ? ".webp" : data[0] == 'G' ? ".gif" : data[0] == 'B' ? ".bmp" : ".jpg";
            var dest = Path.Combine(cacheDir, fileBase + ext);
            var tmp = dest + "." + Guid.NewGuid().ToString("N")[..8] + ".tmp";
            await File.WriteAllBytesAsync(tmp, data, ct);
            try { File.Move(tmp, dest, true); }
            catch { try { File.Delete(tmp); } catch { } }
            return await LoadAsync(dest, decodeWidth);
        }
        catch (OperationCanceledException) { return null; }
        catch (Exception ex)
        {
            Log.Warn($"Загрузка портрета {fileBase}: {ex.Message}");
            return null;
        }
        finally { RemoteThrottle.Release(); }
    }

    /// <summary>Размеры изображения без полного декодирования.</summary>
    public static (int w, int h) ProbeSize(string path)
    {
        try
        {
            using var fs = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite);
            var dec = BitmapDecoder.Create(fs, BitmapCreateOptions.DelayCreation | BitmapCreateOptions.IgnoreColorProfile, BitmapCacheOption.None);
            var f = dec.Frames[0];
            return (f.PixelWidth, f.PixelHeight);
        }
        catch { return (0, 0); }
    }

    public static DateTime? ProbeDateTaken(string path)
    {
        try
        {
            using var fs = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite);
            var dec = BitmapDecoder.Create(fs, BitmapCreateOptions.DelayCreation, BitmapCacheOption.None);
            if (dec.Frames[0].Metadata is BitmapMetadata md && DateTime.TryParse(md.DateTaken, out var d)) return d.ToUniversalTime();
        }
        catch { }
        return null;
    }
}
