using System.IO;
using System.Windows;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using Fluo.Core;
using Fluo.Core.Data;
using Fluo.Core.Models;
using Fluo.Core.Native;

namespace Fluo.App.Services;

/// <summary>Скриншоты: захват окна игры, импорт, удаление. Файлы — Screenshots\&lt;id игры&gt;\, метаданные — в SQLite.</summary>
public sealed class ScreenshotService
{
    private readonly Database _db;
    public event Action<long>? Changed; // gameId

    public ScreenshotService(Database db) => _db = db;

    public static string RootFolder
    {
        get
        {
            var custom = AppServices.Settings.Current.ScreenshotsFolder?.Trim();
            return string.IsNullOrWhiteSpace(custom) ? AppPaths.ScreenshotsDir : custom;
        }
    }

    public static string FolderFor(long gameId)
    {
        var dir = Path.Combine(RootFolder, gameId.ToString());
        Directory.CreateDirectory(dir);
        return dir;
    }

    private static string SanitizeFilePart(string s)
    {
        var invalid = Path.GetInvalidFileNameChars();
        var sb = new System.Text.StringBuilder(s.Length);
        foreach (var ch in s)
        {
            if (Array.IndexOf(invalid, ch) >= 0) sb.Append('_');
            else sb.Append(ch);
        }
        return sb.ToString().Trim().TrimEnd('.');
    }

    public static string BuildBaseName(string? prefix, string? gameTitle, DateTime now)
    {
        var stamp = now.ToString("yyyy-MM-dd_HH-mm-ss");
        if (string.IsNullOrWhiteSpace(prefix)) return stamp;
        var expanded = System.Text.RegularExpressions.Regex.Replace(
            prefix, @"\{game\}", gameTitle ?? "", System.Text.RegularExpressions.RegexOptions.IgnoreCase);
        var clean = SanitizeFilePart(expanded);
        if (clean.Length > 80) clean = clean[..80].TrimEnd(' ', '.');
        if (clean.Length == 0) return stamp;
        var sep = clean.EndsWith('_') || clean.EndsWith('-') || clean.EndsWith(' ') ? "" : "_";
        return $"{clean}{sep}{stamp}";
    }

    private static string NewPath(Game game, string ext)
    {
        var dir = FolderFor(game.Id);
        var baseName = BuildBaseName(AppServices.Settings.Current.ScreenshotPrefix, game.DisplayTitle, DateTime.Now);
        var path = Path.Combine(dir, baseName + ext);
        for (int i = 2; File.Exists(path); i++) path = Path.Combine(dir, $"{baseName}_{i}{ext}");
        return path;
    }

    private string Ext => AppServices.Settings.Current.ScreenshotFormat == "jpg" ? ".jpg" : ".png";

    private void Save(BitmapSource bmp, string path)
    {
        BitmapEncoder enc = Ext == ".jpg"
            ? new JpegBitmapEncoder { QualityLevel = Math.Clamp(AppServices.Settings.Current.JpegQuality, 50, 100) }
            : new PngBitmapEncoder();
        enc.Frames.Add(BitmapFrame.Create(bmp));
        var tmp = path + ".tmp";
        using (var fs = File.Create(tmp)) enc.Save(fs);
        File.Move(tmp, path, true);
    }

    private Screenshot Register(long gameId, string path, string source, DateTime? created = null)
    {
        var (w, h) = ImageLoader.ProbeSize(path);
        var s = new Screenshot
        {
            GameId = gameId,
            FilePath = AppPaths.ToStoragePath(path),
            CreatedUtc = created ?? DateTime.UtcNow,
            AddedUtc = DateTime.UtcNow,
            Width = w, Height = h,
            FileSize = new FileInfo(path).Length,
            Source = source,
        };
        _db.AddScreenshot(s);
        Changed?.Invoke(gameId);
        return s;
    }

    /// <summary>
    /// Снимок окна игры. Если активно масштабирование — сохраняется масштабированный кадр (то, что видит пользователь),
    /// иначе — клиентская область игрового окна (PrintWindow, при чёрном результате — копия с экрана).
    /// </summary>
    public async Task<Screenshot?> CaptureAsync(Game game, IntPtr hwnd, bool upscaling, string source)
    {
        if (upscaling && AppServices.Upscaler.IsAlive)
        {
            var png = NewPath(game, ".png");
            var (ok, err) = await AppServices.Upscaler.ScreenshotAsync(png, TimeSpan.FromSeconds(5));
            if (ok && File.Exists(png))
            {
                if (Ext == ".jpg")
                {
                    var jpg = Path.ChangeExtension(png, ".jpg");
                    var bmp = ImageLoader.LoadSync(png, 0);
                    if (bmp != null) { Save(bmp, jpg); File.Delete(png); png = jpg; }
                }
                return Register(game.Id, png, "upscaled");
            }
            Log.Warn("Скриншот через апскейлер не удался: " + err + " — снимок исходного окна");
        }
        if (hwnd == IntPtr.Zero || !Win32.IsWindow(hwnd)) throw new InvalidOperationException("Окно игры не найдено.");
        if (Win32.IsIconic(hwnd)) throw new InvalidOperationException("Окно игры свёрнуто.");
        var shot = await Task.Run(() => CaptureWindow(hwnd)) ?? throw new InvalidOperationException("Не удалось получить изображение окна.");
        var path = NewPath(game, Ext);
        await Task.Run(() => Save(shot, path));
        return Register(game.Id, path, source);
    }

    private static BitmapSource? CaptureWindow(IntPtr hwnd)
    {
        var client = Win32.ClientRectOnScreen(hwnd);
        if (client == null || client.Value.Width <= 0 || client.Value.Height <= 0) return null;
        var c = client.Value;
        Win32.GetWindowRect(hwnd, out var wr);

        var viaPrint = Grab(wr.Width, wr.Height, (mem) => Win32.PrintWindow(hwnd, mem, 2 /* PW_RENDERFULLCONTENT */));
        if (viaPrint != null)
        {
            var crop = new Int32Rect(c.Left - wr.Left, c.Top - wr.Top, c.Width, c.Height);
            if (crop.X >= 0 && crop.Y >= 0 && crop.X + crop.Width <= viaPrint.PixelWidth && crop.Y + crop.Height <= viaPrint.PixelHeight)
            {
                var cropped = new CroppedBitmap(viaPrint, crop);
                cropped.Freeze();
                if (!IsBlack(cropped)) return cropped;
            }
        }
        // Запасной путь: копия области экрана (окно должно быть видимым)
        var screen = Win32.GetDC(IntPtr.Zero);
        try
        {
            return Grab(c.Width, c.Height, mem => Win32.BitBlt(mem, 0, 0, c.Width, c.Height, screen, c.Left, c.Top, Win32.SRCCOPY | Win32.CAPTUREBLT));
        }
        finally { Win32.ReleaseDC(IntPtr.Zero, screen); }
    }

    private static BitmapSource? Grab(int w, int h, Func<IntPtr, bool> draw)
    {
        if (w <= 0 || h <= 0) return null;
        var screen = Win32.GetDC(IntPtr.Zero);
        var mem = Win32.CreateCompatibleDC(screen);
        var bmp = Win32.CreateCompatibleBitmap(screen, w, h);
        var old = Win32.SelectObject(mem, bmp);
        try
        {
            if (!draw(mem)) return null;
            Win32.SelectObject(mem, old);
            var src = Imaging.CreateBitmapSourceFromHBitmap(bmp, IntPtr.Zero, Int32Rect.Empty, BitmapSizeOptions.FromEmptyOptions());
            // Убираем альфа-канал (у GDI он не определён)
            var conv = new FormatConvertedBitmap(src, PixelFormats.Bgr24, null, 0);
            conv.Freeze();
            return conv;
        }
        finally
        {
            Win32.DeleteObject(bmp);
            Win32.DeleteDC(mem);
            Win32.ReleaseDC(IntPtr.Zero, screen);
        }
    }

    private static bool IsBlack(BitmapSource b)
    {
        try
        {
            var conv = new FormatConvertedBitmap(b, PixelFormats.Bgr24, null, 0);
            int stride = conv.PixelWidth * 3;
            var buf = new byte[stride * conv.PixelHeight];
            conv.CopyPixels(buf, stride, 0);
            int step = Math.Max(3, buf.Length / 20000 / 3 * 3);
            for (int i = 0; i < buf.Length; i += step)
                if (buf[i] > 10) return false;
            return true;
        }
        catch { return false; }
    }

    public int Import(Game game, IEnumerable<string> files)
    {
        int n = 0;
        foreach (var f in files)
        {
            try
            {
                var data = File.ReadAllBytes(f);
                if (!Fluo.Core.Media.ImageStore.LooksLikeImage(data)) continue;
                var dir = FolderFor(game.Id);
                var dest = Path.Combine(dir, Path.GetFileName(f));
                for (int i = 2; File.Exists(dest); i++) dest = Path.Combine(dir, $"{Path.GetFileNameWithoutExtension(f)}_{i}{Path.GetExtension(f)}");
                File.Copy(f, dest);
                var created = ImageLoader.ProbeDateTaken(f) ?? File.GetLastWriteTimeUtc(f);
                Register(game.Id, dest, "import", created);
                n++;
            }
            catch (Exception ex) { Log.Warn($"Импорт скриншота {f}: {ex.Message}"); }
        }
        return n;
    }

    public void Delete(Screenshot s)
    {
        try { if (File.Exists(s.FullPath)) File.Delete(s.FullPath); } catch (Exception ex) { Log.Warn("Удаление скриншота: " + ex.Message); }
        _db.DeleteScreenshot(s.Id);
        ImageLoader.Invalidate(s.FullPath);
        Changed?.Invoke(s.GameId);
    }
}
