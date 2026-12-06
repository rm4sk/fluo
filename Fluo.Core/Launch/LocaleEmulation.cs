using System.Xml.Linq;
using Microsoft.Win32;

namespace Fluo.Core.Launch;

/// <summary>Через какую программу запускать игру с эмулируемой локалью.</summary>
public enum LocaleMethod
{
    Off = 0,             // системная локаль
    Auto = 1,            // x86 → Locale Emulator, x64 → Locale Remulator; при отсутствии — следующий доступный
    LocaleEmulator = 2,  // LEProc.exe, только 32-битные игры
    LocaleRemulator = 3, // LRProc.exe
    Ntleas = 4,          // ntleas.exe (x86/x64)
}

/// <summary>Эмулируемая локаль: язык, кодовая страница, часовой пояс и фиксированные GUID профилей Fluo в LE/LR.</summary>
public sealed record LocaleSpec(
    string Culture, string Name, string NameGenitive, int CodePage, int Lcid, string TimeZone, int BiasMinutes,
    Guid LeProfileGuid, Guid LrProfileGuid, string DefaultNtleasArgs)
{
    public string ProfileName => $"Fluo — {Name.ToLowerInvariant()}";
}

/// <summary>Пути к внешним программам эмуляции локали (из настроек; пусто — автопоиск).</summary>
public sealed class LocaleToolPaths
{
    public string? LocaleEmulator { get; init; }
    public string? LocaleRemulator { get; init; }
    public string? Ntleas { get; init; }
    /// <summary>Параметры Ntleas по коду локали ("ja-JP" → "\"C932\" ..."); нет значения — параметры по умолчанию.</summary>
    public IReadOnlyDictionary<string, string?> NtleasArgs { get; init; } = new Dictionary<string, string?>();
}

public enum ExeBitness { Unknown, X86, X64, Arm64 }

/// <summary>Найденная программа эмуляции и откуда она взята.</summary>
public sealed record LocaleTool(string ExePath, string Source);

/// <summary>Команда запуска игры через эмулятор локали.</summary>
public sealed record LocaleLaunch(string FileName, string Arguments, string ToolName);

/// <summary>
/// Запуск игр с японской или русской локалью через внешние программы, которые пользователь устанавливает сам
/// (тот же набор, что и в LunaTranslator): Locale Emulator — для 32-битных игр, Locale Remulator — для 64-битных,
/// Ntleas — запасной вариант для обеих разрядностей. Fluo добавляет в LEConfig.xml / LRConfig.xml собственные
/// профили («Fluo — японский», «Fluo — русский») с фиксированными GUID и не трогает профили пользователя.
/// </summary>
public static class LocaleEmulation
{
    // Фиксированные GUID профилей Fluo — не менять: по ним Fluo находит свои профили в конфигах LE/LR
    public static readonly LocaleSpec Japanese = new("ja-JP", "Японский", "японской", 932, 0x0411, "Tokyo Standard Time", 540,
        new Guid("996a7a79-56da-4413-b6bf-1b8aa52fb492"), new Guid("faea7520-4608-4256-b9e8-73d3f82f6d41"),
        "\"C932\" \"L1041\" \"FMS PGothic\" \"P4\"");

    public static readonly LocaleSpec Russian = new("ru-RU", "Русский", "русской", 1251, 0x0419, "Russian Standard Time", 180,
        new Guid("85252675-0fc9-4972-9a1a-d0982cb17d7e"), new Guid("63ace5a7-0e1c-49f0-b91a-07f92c170b87"),
        "\"C1251\" \"L1049\"");

    public static readonly IReadOnlyList<LocaleSpec> All = new[] { Japanese, Russian };

    /// <summary>Локаль по коду ("ja-JP" / "ru-RU"); неизвестный или пустой код — японская.</summary>
    public static LocaleSpec Get(string? culture) =>
        All.FirstOrDefault(l => string.Equals(l.Culture, culture, StringComparison.OrdinalIgnoreCase)) ?? Japanese;

    // CLSID расширений оболочки, через которые установленные LE/LR регистрируются в системе
    private const string LeClsid = "{C52B9871-E5E9-41FD-B84D-C5ACADBEC7AE}";
    private const string LrClsid = "{D5D46CFE-9467-3646-BAD1-3534DAA31492}";
    private const string SettingsHint = "Настройки → «Запуск игр» → «Эмуляция локали»";

    // ---------- Поиск программ ----------

    public static LocaleTool? FindLocaleEmulator(string? configured) =>
        FindTool(configured, "LEProc.exe", LeClsid) ?? (string.IsNullOrWhiteSpace(configured) ? FromLuna(Path.Combine("Locale.Emulator", "LEProc.exe")) : null);
    public static LocaleTool? FindLocaleRemulator(string? configured) =>
        FindTool(configured, "LRProc.exe", LrClsid) ?? (string.IsNullOrWhiteSpace(configured) ? FromLuna(Path.Combine("Locale_Remulator", "LRProc.exe")) : null);

    /// <summary>Ntleas: путь к ntleas.exe или к папке дистрибутива (с подпапками x86 / x64); пусто — копия из LunaTranslator.</summary>
    public static LocaleTool? FindNtleas(string? configured, bool x64)
    {
        if (string.IsNullOrWhiteSpace(configured))
            return FromLuna(Path.Combine("ntleas046_x64", x64 ? "x64" : "x86", "ntleas.exe"));
        var p = configured.Trim().Trim('"');
        if (File.Exists(p)) return new LocaleTool(p, "настройки");
        if (!Directory.Exists(p)) return null;
        foreach (var rel in new[] { Path.Combine(x64 ? "x64" : "x86", "ntleas.exe"), "ntleas.exe" })
        {
            var f = Path.Combine(p, rel);
            if (File.Exists(f)) return new LocaleTool(f, "настройки");
        }
        return null;
    }

    // ---------- Копии программ из LunaTranslator ----------
    // LunaTranslator носит с собой LE, LR и Ntleas в папке files\Locale. Если у пользователя установлена LunaTranslator,
    // Fluo использует эти копии — отдельно устанавливать программы эмуляции не нужно.

    private static readonly object LunaLock = new();
    private static string? _lunaLocaleDir;
    private static DateTime _lunaCheckedUtc;

    /// <summary>Папка files\Locale установленной LunaTranslator (null — не найдена). Результат кэшируется на минуту.</summary>
    public static string? LunaLocaleDir
    {
        get
        {
            lock (LunaLock)
            {
                if (DateTime.UtcNow - _lunaCheckedUtc > TimeSpan.FromMinutes(1))
                {
                    _lunaLocaleDir = FindLunaLocaleDir();
                    _lunaCheckedUtc = DateTime.UtcNow;
                }
                return _lunaLocaleDir;
            }
        }
    }

    private static LocaleTool? FromLuna(string rel)
    {
        var dir = LunaLocaleDir;
        if (dir == null) return null;
        var f = Path.Combine(dir, rel);
        return File.Exists(f) ? new LocaleTool(f, "из LunaTranslator") : null;
    }

    /// <summary>Программа лежит внутри LunaTranslator: её конфиги — чужие, поэтому сначала берём готовый подходящий профиль.</summary>
    private static bool IsInsideLuna(string exe)
    {
        var d = new DirectoryInfo(Path.GetDirectoryName(exe)!);
        for (int i = 0; i < 3 && d != null; i++, d = d.Parent)
            if (string.Equals(d.Name, "Locale", StringComparison.OrdinalIgnoreCase) &&
                d.Parent is { } files && string.Equals(files.Name, "files", StringComparison.OrdinalIgnoreCase) &&
                files.Parent is { } root && File.Exists(Path.Combine(root.FullName, "LunaTranslator.exe")))
                return true;
        return false;
    }

    private static string? FindLunaLocaleDir()
    {
        var roots = new List<string>();
        // Ярлыки в меню «Пуск» и на рабочем столе
        foreach (var folder in new[]
                 {
                     Environment.GetFolderPath(Environment.SpecialFolder.Programs),
                     Environment.GetFolderPath(Environment.SpecialFolder.CommonPrograms),
                     Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory),
                     Environment.GetFolderPath(Environment.SpecialFolder.CommonDesktopDirectory),
                 })
        {
            try
            {
                if (string.IsNullOrEmpty(folder) || !Directory.Exists(folder)) continue;
                foreach (var lnk in Directory.EnumerateFiles(folder, "*Luna*.lnk", SearchOption.AllDirectories))
                    if (ResolveShortcut(lnk) is { } target && Path.GetDirectoryName(target) is { } d) roots.Add(d);
            }
            catch (Exception ex) { Log.Warn($"Поиск LunaTranslator в {folder}: {ex.Message}"); }
        }
        // Типичные места portable-установки
        foreach (var drive in DriveInfo.GetDrives().Where(d => d.DriveType == DriveType.Fixed && d.IsReady).Select(d => d.RootDirectory.FullName))
            foreach (var rel in new[] { "LunaTranslator", @"Programs\LunaTranslator", @"Program Files\LunaTranslator", @"Tools\LunaTranslator", @"Games\LunaTranslator" })
                roots.Add(Path.Combine(drive, rel));
        roots.Add(Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "LunaTranslator"));

        foreach (var r in roots.Distinct(StringComparer.OrdinalIgnoreCase))
        {
            var loc = Path.Combine(r, "files", "Locale");
            if (File.Exists(Path.Combine(r, "LunaTranslator.exe")) && Directory.Exists(loc)) return loc;
        }
        return null;
    }

    /// <summary>Путь назначения .lnk через WScript.Shell (без лишних зависимостей).</summary>
    private static string? ResolveShortcut(string lnk)
    {
        try
        {
            var t = Type.GetTypeFromProgID("WScript.Shell");
            if (t == null) return null;
            dynamic sh = Activator.CreateInstance(t)!;
            try
            {
                dynamic sc = sh.CreateShortcut(lnk);
                string target = sc.TargetPath;
                return string.IsNullOrWhiteSpace(target) ? null : target;
            }
            finally { System.Runtime.InteropServices.Marshal.FinalReleaseComObject(sh); }
        }
        catch { return null; }
    }

    private static LocaleTool? FindTool(string? configured, string exeName, string clsid)
    {
        if (!string.IsNullOrWhiteSpace(configured))
        {
            var p = configured.Trim().Trim('"');
            if (Directory.Exists(p)) p = Path.Combine(p, exeName);
            return File.Exists(p) ? new LocaleTool(p, "настройки") : null;
        }
        foreach (var hive in new[] { Registry.CurrentUser, Registry.LocalMachine })
        {
            try
            {
                using var k = hive.OpenSubKey($@"Software\Classes\CLSID\{clsid}\InprocServer32");
                if (k?.GetValue("CodeBase") is not string codeBase || string.IsNullOrWhiteSpace(codeBase)) continue;
                var dll = Uri.TryCreate(codeBase, UriKind.Absolute, out var u) && u.IsFile ? u.LocalPath : codeBase;
                var dir = Path.GetDirectoryName(dll);
                if (dir == null) continue;
                var exe = Path.Combine(dir, exeName);
                if (File.Exists(exe)) return new LocaleTool(exe, "найден в системе");
            }
            catch (Exception ex) { Log.Warn($"Поиск {exeName} в реестре: {ex.Message}"); }
        }
        return null;
    }

    // ---------- Разрядность exe ----------

    public static ExeBitness GetBitness(string exe)
    {
        try
        {
            using var fs = File.OpenRead(exe);
            using var br = new BinaryReader(fs);
            if (fs.Length < 0x40 || br.ReadUInt16() != 0x5A4D) return ExeBitness.Unknown; // MZ
            fs.Position = 0x3C;
            var pe = br.ReadInt32();
            if (pe <= 0 || pe + 6 > fs.Length) return ExeBitness.Unknown;
            fs.Position = pe;
            if (br.ReadUInt32() != 0x00004550) return ExeBitness.Unknown; // PE\0\0
            return br.ReadUInt16() switch
            {
                0x014C => ExeBitness.X86,
                0x8664 => ExeBitness.X64,
                0xAA64 => ExeBitness.Arm64,
                _ => ExeBitness.Unknown,
            };
        }
        catch { return ExeBitness.Unknown; }
    }

    public static string BitnessName(ExeBitness b) => b switch
    {
        ExeBitness.X86 => "32-битная",
        ExeBitness.X64 => "64-битная",
        ExeBitness.Arm64 => "ARM64",
        _ => "разрядность не определена",
    };

    // ---------- Команда запуска ----------

    /// <summary>
    /// Строит команду запуска игры с локалью <paramref name="locale"/> через выбранную программу эмуляции.
    /// Бросает GameLaunchException с понятным текстом. dryRun — только выбрать программу (для подсказки в интерфейсе),
    /// профили LE/LR не записываются.
    /// </summary>
    public static LocaleLaunch Build(LocaleMethod method, LocaleSpec locale, string exe, string? gameArgs, LocaleToolPaths paths, bool dryRun = false)
    {
        if (!string.Equals(Path.GetExtension(exe), ".exe", StringComparison.OrdinalIgnoreCase))
            throw new GameLaunchException("Эмуляция локали работает только при запуске .exe-файла игры. Укажите exe в «Исполняемый файл» или выключите эмуляцию локали.");

        var bits = GetBitness(exe);
        bool x64 = bits is ExeBitness.X64 or ExeBitness.Arm64;
        var args = (gameArgs ?? "").Trim();
        paths.NtleasArgs.TryGetValue(locale.Culture, out var ntArgs);

        switch (method)
        {
            case LocaleMethod.LocaleEmulator:
                if (x64) throw new GameLaunchException("Locale Emulator не поддерживает 64-битные игры. Выберите «Автоматически» или Locale Remulator.");
                return BuildLe(Require(FindLocaleEmulator(paths.LocaleEmulator), "Locale Emulator (LEProc.exe)"), locale, exe, args, dryRun);
            case LocaleMethod.LocaleRemulator:
                return BuildLr(Require(FindLocaleRemulator(paths.LocaleRemulator), "Locale Remulator (LRProc.exe)"), locale, exe, args, dryRun);
            case LocaleMethod.Ntleas:
                return BuildNtleas(Require(FindNtleas(paths.Ntleas, x64), "Ntleas (ntleas.exe)"), locale, exe, args, ntArgs);
            case LocaleMethod.Auto:
                if (!x64 && FindLocaleEmulator(paths.LocaleEmulator) is { } le) return BuildLe(le, locale, exe, args, dryRun);
                if (FindLocaleRemulator(paths.LocaleRemulator) is { } lr) return BuildLr(lr, locale, exe, args, dryRun);
                if (FindNtleas(paths.Ntleas, x64) is { } nt) return BuildNtleas(nt, locale, exe, args, ntArgs);
                throw new GameLaunchException(
                    $"Для запуска с {locale.NameGenitive} локалью нужна программа эмуляции (игра {BitnessName(bits)}):\n" +
                    (x64 ? "• Locale Remulator — для 64-битных игр;\n" : "• Locale Emulator — для 32-битных игр;\n• или Locale Remulator;\n") +
                    $"• или Ntleas.\n\nУстановите её и, если Fluo не нашёл её сам, укажите путь в {SettingsHint}.");
            default:
                throw new ArgumentOutOfRangeException(nameof(method));
        }
    }

    private static LocaleTool Require(LocaleTool? t, string name) => t ?? throw new GameLaunchException(
        $"{name} не найден.\nУстановите программу или укажите путь к ней в {SettingsHint}.");

    private static string Join(params string[] parts) => string.Join(" ", parts.Where(p => !string.IsNullOrWhiteSpace(p)));

    private static LocaleLaunch BuildLe(LocaleTool le, LocaleSpec locale, string exe, string args, bool dryRun)
    {
        var dir = Path.GetDirectoryName(le.ExePath)!;
        var cfg = Path.Combine(dir, "LEConfig.xml");
        Guid? guid = dryRun ? locale.LeProfileGuid
            : IsInsideLuna(le.ExePath) ? FindExisting(cfg, locale) ?? TryEnsureLeProfile(dir, locale)
            : TryEnsureLeProfile(dir, locale) ?? FindExisting(cfg, locale);
        if (guid != null)
            // GUID без фигурных скобок: LEProc сравнивает его со строкой из LEConfig.xml и при несовпадении молча выходит
            return new LocaleLaunch(le.ExePath, Join("-runas", guid.Value.ToString("D"), Quote(exe), args), "Locale Emulator");
        // Без своего профиля (нет прав на запись LEConfig.xml) LEProc без ключей берёт профиль игры (<exe>.le.config),
        // затем первый общий профиль, а без них — встроенный профиль по умолчанию (ja-JP). Годится только для японской локали.
        if (locale == Japanese)
            return new LocaleLaunch(le.ExePath, Join(Quote(exe), args), "Locale Emulator");
        throw new GameLaunchException(NoProfileMessage("LEConfig.xml", dir, locale));
    }

    private static LocaleLaunch BuildLr(LocaleTool lr, LocaleSpec locale, string exe, string args, bool dryRun)
    {
        var dir = Path.GetDirectoryName(lr.ExePath)!;
        var cfg = Path.Combine(dir, "LRConfig.xml");
        var guid = (dryRun ? locale.LrProfileGuid
            : IsInsideLuna(lr.ExePath) ? FindExisting(cfg, locale) ?? TryEnsureLrProfile(dir, locale)
            : TryEnsureLrProfile(dir, locale) ?? FindExisting(cfg, locale))
            ?? throw new GameLaunchException(NoProfileMessage("LRConfig.xml", dir, locale));
        return new LocaleLaunch(lr.ExePath, Join(guid.ToString("D"), Quote(exe), args), "Locale Remulator"); // как в LRConfig.xml, без скобок
    }

    private static string NoProfileMessage(string file, string dir, LocaleSpec locale) =>
        $"Не удалось добавить профиль «{locale.ProfileName}» в {file} (папка «{dir}» недоступна для записи), " +
        $"и готового профиля с локалью {locale.Culture} в нём нет.\nСоздайте такой профиль в настройках программы или переместите её в папку с правом записи.";

    private static LocaleLaunch BuildNtleas(LocaleTool nt, LocaleSpec locale, string exe, string args, string? ntArgs)
    {
        if (args.Length > 0) Log.Warn("Ntleas: аргументы запуска игры не передаются (у Ntleas свой формат параметров)");
        var p = string.IsNullOrWhiteSpace(ntArgs) ? locale.DefaultNtleasArgs : ntArgs!.Trim();
        return new LocaleLaunch(nt.ExePath, Join(Quote(exe), p), "Ntleas");
    }

    private static string Quote(string s) => "\"" + s.Trim('"') + "\"";

    // ---------- Профили LE / LR ----------

    /// <summary>Добавляет (или исправляет) профиль Fluo для локали в LEConfig.xml. null — записать не удалось.</summary>
    private static Guid? TryEnsureLeProfile(string leDir, LocaleSpec l)
    {
        var file = Path.Combine(leDir, "LEConfig.xml");
        try
        {
            var doc = LoadOrCreate(file, "LEConfig", out var profiles);
            var changed = Upsert(profiles, l.LeProfileGuid, l.ProfileName, true, new (string, string)[]
            {
                ("Parameter", ""), ("Location", l.Culture), ("Timezone", l.TimeZone),
                ("RunAsAdmin", "false"), ("RedirectRegistry", "true"), ("IsAdvancedRedirection", "false"), ("RunWithSuspend", "false"),
            });
            if (changed) { Save(doc, file); Log.Info($"Locale Emulator: профиль «{l.ProfileName}» записан в {file}"); }
            return l.LeProfileGuid;
        }
        catch (Exception ex)
        {
            Log.Warn($"Locale Emulator: не удалось записать профиль «{l.ProfileName}» в {file}: {ex.Message}");
            return null;
        }
    }

    /// <summary>Добавляет (или исправляет) профиль Fluo для локали в LRConfig.xml. null — записать не удалось.</summary>
    private static Guid? TryEnsureLrProfile(string lrDir, LocaleSpec l)
    {
        var file = Path.Combine(lrDir, "LRConfig.xml");
        try
        {
            var doc = LoadOrCreate(file, "LRConfig", out var profiles);
            bool changed = false;
            if (profiles.Attribute("Type") == null) { profiles.SetAttributeValue("Type", "exe"); changed = true; }
            changed |= Upsert(profiles, l.LrProfileGuid, l.ProfileName, false, new (string, string)[]
            {
                ("Location", l.Culture), ("CodePage", l.CodePage.ToString()), ("LCID", l.Lcid.ToString()),
                ("TimeZone", l.TimeZone), ("Bias", l.BiasMinutes.ToString()),
                ("RunAsAdmin", "false"), ("HookIME", "false"), ("HookLCID", "true"),
            });
            if (changed) { Save(doc, file); Log.Info($"Locale Remulator: профиль «{l.ProfileName}» записан в {file}"); }
            return l.LrProfileGuid;
        }
        catch (Exception ex)
        {
            Log.Warn($"Locale Remulator: не удалось записать профиль «{l.ProfileName}» в {file}: {ex.Message}");
            return null;
        }
    }

    /// <summary>Готовый профиль пользователя с нужной локалью и без прав администратора (например, стандартный «Run in Japanese»).</summary>
    private static Guid? FindExisting(string file, LocaleSpec l)
    {
        try
        {
            if (!File.Exists(file)) return null;
            var profiles = XDocument.Load(file).Root?.Element("Profiles");
            var p = profiles?.Elements("Profile").FirstOrDefault(e =>
                string.Equals((string?)e.Element("Location"), l.Culture, StringComparison.OrdinalIgnoreCase) &&
                string.IsNullOrWhiteSpace((string?)e.Element("Parameter")) &&
                !string.Equals((string?)e.Element("RunAsAdmin"), "true", StringComparison.OrdinalIgnoreCase));
            return p != null && Guid.TryParse((string?)p.Attribute("Guid"), out var g) ? g : null;
        }
        catch { return null; }
    }

    private static XDocument LoadOrCreate(string file, string rootName, out XElement profiles)
    {
        XDocument doc;
        if (File.Exists(file))
        {
            doc = XDocument.Load(file);
            if (doc.Root == null || doc.Root.Name.LocalName != rootName)
                throw new InvalidDataException($"неожиданный формат {Path.GetFileName(file)}");
        }
        else doc = new XDocument(new XDeclaration("1.0", "utf-8", null), new XElement(rootName));
        profiles = doc.Root!.Element("Profiles") ?? new XElement("Profiles");
        if (profiles.Parent == null) doc.Root.Add(profiles);
        return doc;
    }

    /// <summary>Создаёт профиль с данным GUID или приводит его значения к нужным. true — что-то изменилось.</summary>
    private static bool Upsert(XElement profiles, Guid guid, string name, bool leMainMenu, IEnumerable<(string Name, string Value)> values)
    {
        bool changed = false;
        var p = profiles.Elements("Profile").FirstOrDefault(e => Guid.TryParse((string?)e.Attribute("Guid"), out var g) && g == guid);
        if (p == null)
        {
            p = new XElement("Profile", new XAttribute("Name", name), new XAttribute("Guid", guid.ToString()));
            if (leMainMenu) p.SetAttributeValue("MainMenu", "false");
            profiles.Add(p);
            changed = true;
        }
        foreach (var (n, v) in values)
        {
            var el = p.Element(n);
            if (el == null) { p.Add(new XElement(n, v)); changed = true; }
            else if (!string.Equals(el.Value, v, StringComparison.OrdinalIgnoreCase)) { el.Value = v; changed = true; }
        }
        return changed;
    }

    private static void Save(XDocument doc, string file)
    {
        // Сначала во временный файл: при ошибке записи конфиг пользователя не повреждается
        var tmp = file + ".fluo.tmp";
        doc.Save(tmp);
        File.Move(tmp, file, overwrite: true);
    }
}
