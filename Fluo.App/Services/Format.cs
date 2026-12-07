using System.Globalization;

namespace Fluo.App.Services;

public static class Format
{
    public static readonly CultureInfo Ru = new("ru-RU");

    public static string Duration(long seconds, bool showZero = true)
    {
        if (seconds <= 0) return showZero ? "0 мин" : "—";
        var h = seconds / 3600;
        var m = seconds % 3600 / 60;
        if (h == 0) return m == 0 ? $"{seconds} с" : $"{m} мин";
        return m == 0 ? $"{h} ч" : $"{h} ч {m} мин";
    }

    public static string HoursShort(long seconds) =>
        seconds <= 0 ? "" : seconds < 3600 ? $"{Math.Max(1, seconds / 60)} мин" : $"{seconds / 3600.0:0.#} ч";

    public static string RelativeDate(DateTime? utc)
    {
        if (utc == null) return "никогда";
        var local = utc.Value.ToLocalTime();
        var days = (DateTime.Now.Date - local.Date).TotalDays;
        if (days < 1) return "сегодня, " + local.ToString("HH:mm");
        if (days < 2) return "вчера, " + local.ToString("HH:mm");
        if (days < 7) return $"{(int)days} дн. назад";
        return local.ToString("d MMMM yyyy", Ru);
    }

    public static string Date(DateTime? utc) => utc == null ? "—" : utc.Value.ToLocalTime().ToString("d MMMM yyyy, HH:mm", Ru);

    public static string FileSize(long bytes) =>
        bytes < 1024 ? $"{bytes} Б" : bytes < 1024 * 1024 ? $"{bytes / 1024.0:0} КБ"
        : bytes < 1024L * 1024 * 1024 ? (bytes / 1024.0 / 1024.0).ToString("0.0", Ru) + " МБ"
        : bytes < 1024L * 1024 * 1024 * 1024 ? (bytes / 1024.0 / 1024.0 / 1024.0).ToString("0.00", Ru) + " ГБ"
        : (bytes / 1024.0 / 1024.0 / 1024.0 / 1024.0).ToString("0.00", Ru) + " ТБ";

    public static string Plural(int n, string one, string few, string many)
    {
        var n10 = n % 10; var n100 = n % 100;
        if (n10 == 1 && n100 != 11) return one;
        if (n10 >= 2 && n10 <= 4 && (n100 < 10 || n100 >= 20)) return few;
        return many;
    }

    public static string Released(string? r)
    {
        if (string.IsNullOrEmpty(r)) return "—";
        if (r == "TBA") return "Не объявлено";
        if (DateTime.TryParseExact(r, "yyyy-MM-dd", CultureInfo.InvariantCulture, DateTimeStyles.None, out var d)) return d.ToString("d MMMM yyyy", Ru);
        if (DateTime.TryParseExact(r, "yyyy-MM", CultureInfo.InvariantCulture, DateTimeStyles.None, out d)) return d.ToString("MMMM yyyy", Ru);
        return r;
    }

    public static string LengthCategory(int? c) => c switch
    {
        1 => "Очень короткая (< 2 ч)",
        2 => "Короткая (2–10 ч)",
        3 => "Средняя (10–30 ч)",
        4 => "Длинная (30–50 ч)",
        5 => "Очень длинная (> 50 ч)",
        _ => "—",
    };

    private static readonly Dictionary<string, string> Langs = new()
    {
        ["ja"] = "Японский", ["en"] = "Английский", ["ru"] = "Русский", ["zh-Hans"] = "Китайский (упр.)", ["zh-Hant"] = "Китайский (трад.)",
        ["zh"] = "Китайский", ["ko"] = "Корейский", ["de"] = "Немецкий", ["fr"] = "Французский", ["es"] = "Испанский", ["it"] = "Итальянский",
        ["pt-br"] = "Португальский (Бр.)", ["pt-pt"] = "Португальский", ["pl"] = "Польский", ["uk"] = "Украинский", ["vi"] = "Вьетнамский",
        ["th"] = "Тайский", ["tr"] = "Турецкий", ["id"] = "Индонезийский", ["ar"] = "Арабский", ["cs"] = "Чешский", ["hu"] = "Венгерский",
        ["nl"] = "Нидерландский", ["sv"] = "Шведский", ["fi"] = "Финский", ["he"] = "Иврит", ["ro"] = "Румынский", ["el"] = "Греческий",
    };

    public static string Language(string code) => Langs.TryGetValue(code, out var n) ? n : code;

    private static readonly Dictionary<string, string> Platforms = new()
    {
        ["win"] = "Windows", ["lin"] = "Linux", ["mac"] = "macOS", ["and"] = "Android", ["ios"] = "iOS", ["web"] = "Браузер",
        ["swi"] = "Switch", ["ps4"] = "PS4", ["ps5"] = "PS5", ["psv"] = "PS Vita", ["psp"] = "PSP", ["ps3"] = "PS3", ["ps2"] = "PS2",
        ["xb1"] = "Xbox One", ["xbs"] = "Xbox Series", ["x36"] = "Xbox 360", ["dvd"] = "DVD", ["nds"] = "Nintendo DS", ["n3d"] = "3DS",
        ["dos"] = "DOS", ["p98"] = "PC-98", ["drc"] = "Dreamcast", ["sat"] = "Saturn",
    };

    public static string Platform(string code) => Platforms.TryGetValue(code, out var n) ? n : code;
}
