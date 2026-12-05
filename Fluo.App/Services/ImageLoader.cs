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
