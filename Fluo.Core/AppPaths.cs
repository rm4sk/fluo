namespace Fluo.Core;

/// <summary>
/// Структура папок приложения. Внутреннее хранилище лаунчера полностью отделено от игровых папок.
/// Portable-режим: если рядом с exe лежит файл "portable.txt", данные хранятся в .\Data.
/// Иначе — %LOCALAPPDATA%\Fluo.
/// </summary>
public static class AppPaths
{
    public static string AppDir { get; } = AppContext.BaseDirectory;
    public static string DataRoot { get; private set; } = "";
    public static bool IsPortable { get; private set; }

    public static string DatabaseFile => Path.Combine(DataRoot, "library.db");
    public static string SettingsFile => Path.Combine(DataRoot, "settings.json");
    public static string CoversDir => Path.Combine(DataRoot, "Covers");
    public static string BannersDir => Path.Combine(DataRoot, "Banners");
    public static string ScreenshotsDir => Path.Combine(DataRoot, "Screenshots");
    public static string LogsDir => Path.Combine(DataRoot, "Logs");
    public static string CacheDir => Path.Combine(DataRoot, "Cache");
    public static string TempDir => Path.Combine(DataRoot, "Temp");
    public static string BackupsDir => Path.Combine(DataRoot, "Backups");
    /// <summary>Процесс масштабирования лежит в подпапке Upscaler (изолированный набор зависимостей), либо рядом (сборка разработчика).</summary>
    public static string UpscalerExe
    {
        get
        {
            var sub = Path.Combine(AppDir, "Upscaler", "Fluo.Upscaler.exe");
            return File.Exists(sub) ? sub : Path.Combine(AppDir, "Fluo.Upscaler.exe");
        }
    }

    public static void Initialize(string? overrideRoot = null)
    {
        if (!string.IsNullOrWhiteSpace(overrideRoot))
        {
            DataRoot = overrideRoot!;
        }
        else if (File.Exists(Path.Combine(AppDir, "portable.txt")))
        {
            IsPortable = true;
            DataRoot = Path.Combine(AppDir, "Data");
        }
        else
        {
            DataRoot = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Fluo");
        }
        foreach (var d in new[] { DataRoot, CoversDir, BannersDir, ScreenshotsDir, LogsDir, CacheDir, TempDir })
            Directory.CreateDirectory(d);
    }

    /// <summary>Относительный путь внутри хранилища (для переносимости резервных копий).</summary>
    public static string ToStoragePath(string fullPath)
    {
        var root = Path.GetFullPath(DataRoot).TrimEnd('\\') + "\\";
        var full = Path.GetFullPath(fullPath);
        return full.StartsWith(root, StringComparison.OrdinalIgnoreCase) ? "@" + full[root.Length..] : full;
    }

    /// <summary>Обратное преобразование: "@Covers\1.jpg" → абсолютный путь в текущем хранилище.</summary>
    public static string? FromStoragePath(string? stored)
    {
        if (string.IsNullOrEmpty(stored)) return null;
        return stored.StartsWith('@') ? Path.Combine(DataRoot, stored[1..]) : stored;
    }
}
