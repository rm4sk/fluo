using System.Diagnostics;
using System.Text.RegularExpressions;
using Microsoft.Win32;

namespace Fluo.Core.Library;

/// <summary>Игра, установленная через Steam (по файлу steamapps\appmanifest_&lt;appid&gt;.acf).</summary>
public sealed class SteamApp
{
    public int AppId { get; init; }
    public string Name { get; init; } = "";
    /// <summary>Полный путь к папке игры: steamapps\common\&lt;installdir&gt;.</summary>
    public string Folder { get; init; } = "";
}

/// <summary>
/// Работа со Steam: поиск библиотек (steamapps\common), чтение манифестов установленных игр,
/// открытие игры в библиотеке Steam и запуск через Steam без показа главного окна клиента.
/// </summary>
public static class SteamLibrary
{
    private static readonly Regex AppIdRx = new("\"appid\"\\s+\"(\\d+)\"", RegexOptions.IgnoreCase | RegexOptions.Compiled);
    private static readonly Regex NameRx = new("\"name\"\\s+\"([^\"]*)\"", RegexOptions.IgnoreCase | RegexOptions.Compiled);
    private static readonly Regex InstallDirRx = new("\"installdir\"\\s+\"([^\"]+)\"", RegexOptions.IgnoreCase | RegexOptions.Compiled);

    /// <summary>
    /// Папка steamapps\common для директории сканирования: сама «…\steamapps\common», «…\steamapps»
    /// или корень библиотеки («Steam», «SteamLibrary»), внутри которого есть steamapps\common. Иначе null.
    /// </summary>
    public static string? FindCommonDir(string root)
    {
        try
        {
            var p = Path.GetFullPath(root).TrimEnd('\\');
            if (IsCommonDir(p)) return Directory.Exists(p) ? p : null;
            if (string.Equals(Path.GetFileName(p), "steamapps", StringComparison.OrdinalIgnoreCase))
            {
                var c = Path.Combine(p, "common");
                return Directory.Exists(c) ? c : null;
            }
            var c2 = Path.Combine(p, "steamapps", "common");
            return Directory.Exists(c2) ? c2 : null;
        }
        catch { return null; }
    }

    private static bool IsCommonDir(string p) =>
        string.Equals(Path.GetFileName(p), "common", StringComparison.OrdinalIgnoreCase)
        && string.Equals(Path.GetFileName(Path.GetDirectoryName(p) ?? ""), "steamapps", StringComparison.OrdinalIgnoreCase);

    /// <summary>Установленные игры библиотеки (по манифестам в папке steamapps рядом с common).</summary>
    public static List<SteamApp> ReadApps(string commonDir)
    {
        var list = new List<SteamApp>();
        var steamapps = Path.GetDirectoryName(commonDir.TrimEnd('\\'));
        if (steamapps == null || !Directory.Exists(steamapps)) return list;
        IEnumerable<string> files;
        try { files = Directory.EnumerateFiles(steamapps, "appmanifest_*.acf").ToList(); } catch { return list; }
        foreach (var f in files)
        {
            try
            {
                var text = File.ReadAllText(f);
                var id = AppIdRx.Match(text);
                var dir = InstallDirRx.Match(text);
                if (!id.Success || !dir.Success || !int.TryParse(id.Groups[1].Value, out var appId)) continue;
                var folder = Path.Combine(commonDir, dir.Groups[1].Value.Replace("\\\\", "\\"));
                if (!Directory.Exists(folder)) continue;
                var name = NameRx.Match(text);
                list.Add(new SteamApp { AppId = appId, Name = name.Success ? name.Groups[1].Value : dir.Groups[1].Value, Folder = folder.TrimEnd('\\') });
            }
            catch (Exception ex) { Log.Warn($"Steam: не удалось прочитать {f}: {ex.Message}"); }
        }
        return list;
    }

    /// <summary>AppID игры, если папка — steamapps\common\&lt;installdir&gt; с манифестом Steam.</summary>
    public static int? AppIdForFolder(string folder)
    {
        try
        {
            var full = Path.GetFullPath(folder).TrimEnd('\\');
            var parent = Path.GetDirectoryName(full);
            if (parent == null || !IsCommonDir(parent)) return null;
            return ReadApps(parent).FirstOrDefault(a => string.Equals(a.Folder, full, StringComparison.OrdinalIgnoreCase))?.AppId;
        }
        catch { return null; }
    }

    // ---------- Клиент Steam ----------

    /// <summary>Путь к steam.exe из реестра (null — Steam не установлен).</summary>
    public static string? SteamExe
    {
        get
        {
            try
            {
                using var k = Registry.CurrentUser.OpenSubKey(@"Software\Valve\Steam");
                var exe = (k?.GetValue("SteamExe") as string)?.Replace('/', '\\');
                if (!string.IsNullOrWhiteSpace(exe) && File.Exists(exe)) return exe;
                var dir = (k?.GetValue("SteamPath") as string)?.Replace('/', '\\');
                if (!string.IsNullOrWhiteSpace(dir) && File.Exists(Path.Combine(dir, "steam.exe"))) return Path.Combine(dir, "steam.exe");
                using var lm = Registry.LocalMachine.OpenSubKey(@"SOFTWARE\WOW6432Node\Valve\Steam");
                var inst = lm?.GetValue("InstallPath") as string;
                if (!string.IsNullOrWhiteSpace(inst) && File.Exists(Path.Combine(inst, "steam.exe"))) return Path.Combine(inst, "steam.exe");
            }
            catch { }
            return null;
        }
    }

    private static bool ProtocolRegistered()
    {
        try
        {
            using var k = Registry.ClassesRoot.OpenSubKey(@"steam\shell\open\command");
            return k?.GetValue(null) is string s && s.Length > 0;
        }
        catch { return false; }
    }

    private static bool? _available;
    private static DateTime _availableChecked;

    /// <summary>Установлен ли клиент Steam (можно открыть библиотеку / запустить игру). Кэшируется на минуту.</summary>
    public static bool IsAvailable
    {
        get
        {
            if (_available == null || DateTime.UtcNow - _availableChecked > TimeSpan.FromMinutes(1))
            {
                _available = SteamExe != null || ProtocolRegistered();
                _availableChecked = DateTime.UtcNow;
            }
            return _available.Value;
        }
    }

    public static bool IsRunning
    {
        get
        {
            try
            {
                var ps = Process.GetProcessesByName("steam");
                foreach (var p in ps) p.Dispose();
                return ps.Length > 0;
            }
            catch { return false; }
        }
    }

    public static string StoreUrl(int appId) => $"https://store.steampowered.com/app/{appId}/";

    /// <summary>Открыть страницу игры в библиотеке клиента Steam.</summary>
    public static bool OpenInLibrary(int appId)
    {
        try
        {
            Process.Start(new ProcessStartInfo($"steam://nav/games/details/{appId}") { UseShellExecute = true })?.Dispose();
            return true;
        }
        catch (Exception ex)
        {
            Log.Warn("Steam: не удалось открыть библиотеку: " + ex.Message);
            return false;
        }
    }

    /// <summary>
    /// Запуск игры через Steam (для статуса «в игре» и учёта времени на аккаунте).
    /// Если клиент ещё не запущен, он стартует с ключом -silent — свёрнутым в трей, без главного окна;
    /// Steam покажет только своё уведомление о запуске игры.
    /// </summary>
    public static void LaunchGame(int appId, string? args)
    {
        var exe = SteamExe;
        var extra = string.IsNullOrWhiteSpace(args) ? "" : " " + args!.Trim();
        if (exe != null)
        {
            var psi = new ProcessStartInfo(exe, $"-silent -applaunch {appId}{extra}")
            {
                UseShellExecute = false,
                WorkingDirectory = Path.GetDirectoryName(exe)!,
            };
            Process.Start(psi)?.Dispose();
            Log.Info($"Steam: запуск app {appId} через {exe} -silent -applaunch");
            return;
        }
        // steam.exe не найден, но протокол зарегистрирован
        Process.Start(new ProcessStartInfo($"steam://rungameid/{appId}") { UseShellExecute = true })?.Dispose();
        Log.Info($"Steam: запуск app {appId} через steam://rungameid");
    }
}
