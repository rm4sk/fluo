using Fluo.Core.Models;

namespace Fluo.Core.Media;

/// <summary>Файловое хранилище обложек и баннеров (в БД хранятся только пути).</summary>
public sealed class ImageStore
{
    private readonly HttpClient _http;

    public ImageStore(HttpClient http) => _http = http;

    public static bool LooksLikeImage(byte[] data)
    {
        if (data.Length < 12) return false;
        if (data[0] == 0xFF && data[1] == 0xD8) return true;                                   // JPEG
        if (data[0] == 0x89 && data[1] == 0x50 && data[2] == 0x4E && data[3] == 0x47) return true; // PNG
        if (data[0] == 'R' && data[1] == 'I' && data[2] == 'F' && data[3] == 'F' && data[8] == 'W' && data[9] == 'E') return true; // WEBP
        if (data[0] == 'G' && data[1] == 'I' && data[2] == 'F') return true;
        if (data[0] == 'B' && data[1] == 'M') return true;
        return false;
    }

    private static string ExtFromData(byte[] d) =>
        d[0] == 0x89 ? ".png" : d[0] == 'R' ? ".webp" : d[0] == 'G' ? ".gif" : d[0] == 'B' ? ".bmp" : ".jpg";

    /// <summary>
    /// Скачивает изображение во временный файл и только при успехе заменяет старое.
    /// При ошибке сети существующая обложка остаётся нетронутой.
    /// </summary>
    public async Task<string> DownloadAsync(string url, string dir, string baseName, CancellationToken ct)
    {
        var data = await _http.GetByteArrayAsync(url, ct);
        if (!LooksLikeImage(data)) throw new InvalidDataException("Сервер вернул не изображение");
        Directory.CreateDirectory(dir);
        var dest = Path.Combine(dir, baseName + ExtFromData(data));
        var tmp = Path.Combine(AppPaths.TempDir, Guid.NewGuid().ToString("N") + ".tmp");
        await File.WriteAllBytesAsync(tmp, data, ct);
        RemoveVariants(dir, baseName, except: dest);
        File.Move(tmp, dest, true);
        return dest;
    }

    public string ImportLocal(string sourceFile, string dir, string baseName)
    {
        var data = File.ReadAllBytes(sourceFile);
        if (!LooksLikeImage(data)) throw new InvalidDataException("Файл не является поддерживаемым изображением (JPG, PNG, WEBP, GIF, BMP).");
        Directory.CreateDirectory(dir);
        var dest = Path.Combine(dir, baseName + ExtFromData(data));
        RemoveVariants(dir, baseName, except: dest);
        File.Copy(sourceFile, dest, true);
        return dest;
    }

    private static void RemoveVariants(string dir, string baseName, string except)
    {
        foreach (var f in Directory.EnumerateFiles(dir, baseName + ".*"))
            if (!string.Equals(f, except, StringComparison.OrdinalIgnoreCase))
                try { File.Delete(f); } catch { }
    }

    public static string CoverBase(Game g, bool custom) => custom ? $"{g.Id}_custom" : $"{g.Id}";
    public static string BannerBase(Game g, bool custom) => custom ? $"{g.Id}_custom" : $"{g.Id}";

    public static void DeleteGameImages(long gameId)
    {
        foreach (var dir in new[] { AppPaths.CoversDir, AppPaths.BannersDir })
            foreach (var f in Directory.EnumerateFiles(dir, $"{gameId}.*").Concat(Directory.EnumerateFiles(dir, $"{gameId}_custom.*")))
                try { File.Delete(f); } catch { }
    }
}
