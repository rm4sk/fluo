using System.Text.RegularExpressions;
using Fluo.Core.Models;

namespace Fluo.Core.Vndb;

public static partial class VndbMarkup
{
    [GeneratedRegex(@"\[url=[^\]]*\](.*?)\[/url\]", RegexOptions.Singleline | RegexOptions.IgnoreCase)]
    private static partial Regex Url();

    [GeneratedRegex(@"\[spoiler\].*?\[/spoiler\]", RegexOptions.Singleline | RegexOptions.IgnoreCase)]
    private static partial Regex SpoilerBlock();

    [GeneratedRegex(@"\[/?(b|i|u|s|quote|raw|code|spoiler)\]", RegexOptions.IgnoreCase)]
    private static partial Regex SimpleTags();

    [GeneratedRegex(@"\n{3,}")]
    private static partial Regex ExtraBlankLines();

    /// <summary>Убирает BBCode-разметку описаний VNDB, оставляя текст ссылок. При hideSpoilers удаляет блоки [spoiler]…[/spoiler].</summary>
    public static string? ToPlainText(string? s, bool hideSpoilers = false)
    {
        if (string.IsNullOrWhiteSpace(s)) return null;
        if (hideSpoilers) s = SpoilerBlock().Replace(s, "");
        s = Url().Replace(s, "$1");
        s = SimpleTags().Replace(s, "");
        s = s.Replace("\r\n", "\n");
        s = ExtraBlankLines().Replace(s, "\n\n").Trim();
        return s.Length == 0 ? null : s;
    }
}

/// <summary>
/// В VNDB нет отдельного поля «жанры» — есть иерархия тегов. Жанры выводятся из фиксированного набора
/// тегов-тем (по ID, т.к. ID стабильны), с весом не ниже порога и без спойлеров. Остальные теги показываются отдельно.
/// </summary>
public static class GenreMap
{
    private static readonly Dictionary<string, string[]> Map = new()
    {
        ["g96"] = new[] { "Романтика" },
        ["g97"] = new[] { "Романтика", "Юри" },
        ["g98"] = new[] { "Романтика", "Яой (BL)" },
        ["g2002"] = new[] { "Яой (BL)" },
        ["g104"] = new[] { "Комедия" },
        ["g142"] = new[] { "Комедия", "Повседневность" },
        ["g150"] = new[] { "Комедия", "Повседневность" },
        ["g151"] = new[] { "Комедия", "Школа" },
        ["g356"] = new[] { "Комедия", "Пародия" },
        ["g147"] = new[] { "Драма" },
        ["g168"] = new[] { "Драма" },
        ["g453"] = new[] { "Драма", "Повседневность" },
        ["g454"] = new[] { "Повседневность" },
        ["g19"] = new[] { "Мистерия" },
        ["g153"] = new[] { "Мистерия", "Детектив" },
        ["g323"] = new[] { "Детектив" },
        ["g7"] = new[] { "Ужасы" },
        ["g3280"] = new[] { "Ужасы" },
        ["g3520"] = new[] { "Ужасы", "Психологическое" },
        ["g2"] = new[] { "Фэнтези" },
        ["g1765"] = new[] { "Фэнтези", "Тёмное фэнтези" },
        ["g105"] = new[] { "Научная фантастика" },
        ["g106"] = new[] { "Научная фантастика" },
        ["g682"] = new[] { "Научная фантастика", "Киберпанк" },
        ["g53"] = new[] { "Научная фантастика" },
        ["g249"] = new[] { "Путешествия во времени" },
        ["g12"] = new[] { "Экшен" },
        ["g789"] = new[] { "Триллер" },
        ["g324"] = new[] { "Триллер" },
        ["g596"] = new[] { "Накигэ" },
        ["g693"] = new[] { "Уцугэ" },
        ["g214"] = new[] { "Нукигэ" },
        ["g542"] = new[] { "Отомэ" },
        ["g199"] = new[] { "Спорт" },
        ["g772"] = new[] { "Антиутопия" },
        ["g68"] = new[] { "Постапокалипсис" },
        ["g46"] = new[] { "Военное" },
        ["g456"] = new[] { "Военное" },
        ["g322"] = new[] { "Криминал" },
        ["g6"] = new[] { "Сверхспособности" },
        ["g709"] = new[] { "Кинетическая новелла" },
        ["g2180"] = new[] { "Исекай" },
        ["g368"] = new[] { "Музыка" },
    };

    public static List<string> FromTags(IEnumerable<VnTag> tags, double minRating = 1.2)
    {
        var res = new List<string>();
        foreach (var t in tags.Where(t => t.Spoiler == 0 && t.Rating >= minRating).OrderByDescending(t => t.Rating))
            if (Map.TryGetValue(t.Id, out var genres))
                foreach (var g in genres)
                    if (!res.Contains(g)) res.Add(g);
        return res;
    }

    public static bool IsGenreTag(string tagId) => Map.ContainsKey(tagId);
}
