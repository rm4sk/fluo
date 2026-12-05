using System.Globalization;
using System.Text;
using System.Text.RegularExpressions;

namespace Fluo.Core.Library;

/// <summary>Нормализация названий папок и нечёткое сравнение с названиями VNDB.</summary>
public static partial class TitleMatcher
{
    [GeneratedRegex(@"\[[^\]]*\]|\([^)]*\)|\{[^}]*\}|【[^】]*】")]
    private static partial Regex Brackets();

    [GeneratedRegex(@"\b(v|ver|version)\s?\d+([._]\d+)*[a-z]?\b", RegexOptions.IgnoreCase)]
    private static partial Regex Versions();

    [GeneratedRegex(@"\b(eng|english|rus|russian|jp|jap|japanese|uncensored|censored|patched|patch|steam|gog|repack|portable|r18|18\+|fullversion|full|complete|edition|dlc|installer|x64|x86|win|windows|translated|mtl|fix)\b", RegexOptions.IgnoreCase)]
    private static partial Regex Junk();

    [GeneratedRegex(@"[\s]+")]
    private static partial Regex Spaces();

    /// <summary>Превращает имя папки в строку поиска: убирает теги в скобках, версии, «мусорные» слова.</summary>
    public static string CleanFolderName(string folder)
    {
        var s = folder;
        s = Brackets().Replace(s, " ");
        s = Versions().Replace(s, " "); // до замены точек: «v1.2» удаляется целиком
        s = s.Replace('_', ' ').Replace('.', ' ');
        // CamelCase → Camel Case (для имён вида "SteinsGate")
        var sb = new StringBuilder();
        for (int i = 0; i < s.Length; i++)
        {
            if (i > 0 && char.IsUpper(s[i]) && char.IsLower(s[i - 1]) && char.IsLetter(s[i - 1])) sb.Append(' ');
            sb.Append(s[i]);
        }
        s = sb.ToString();
        s = Versions().Replace(s, " ");
        s = Junk().Replace(s, " ");
        s = s.Replace(" - ", " ").Trim(' ', '-', '+', '~');
        s = Spaces().Replace(s, " ").Trim();
        return s.Length == 0 ? folder.Trim() : s;
    }

    /// <summary>Нормализация для сравнения: нижний регистр, без диакритики, только буквы/цифры.</summary>
    public static string Normalize(string s)
    {
        if (string.IsNullOrEmpty(s)) return "";
        var formD = s.Normalize(NormalizationForm.FormKD);
        var sb = new StringBuilder(formD.Length);
        foreach (var ch in formD)
        {
            var cat = CharUnicodeInfo.GetUnicodeCategory(ch);
            if (cat == UnicodeCategory.NonSpacingMark) continue;
            if (char.IsLetterOrDigit(ch)) sb.Append(char.ToLowerInvariant(ch));
            else sb.Append(' ');
        }
        return Spaces().Replace(sb.ToString(), " ").Trim();
    }

    /// <summary>Похожесть 0..1: максимум из нормализованного Левенштейна (без пробелов) и Жаккара по словам.</summary>
    public static double Similarity(string a, string b)
    {
        var na = Normalize(a);
        var nb = Normalize(b);
        if (na.Length == 0 || nb.Length == 0) return 0;
        if (na == nb) return 1.0;
        var ca = na.Replace(" ", "");
        var cb = nb.Replace(" ", "");
        if (ca == cb) return 0.99;

        double lev = 1.0 - (double)Levenshtein(ca, cb) / Math.Max(ca.Length, cb.Length);

        var ta = na.Split(' ').ToHashSet();
        var tb = nb.Split(' ').ToHashSet();
        double jac = (double)ta.Intersect(tb).Count() / ta.Union(tb).Count();

        // Папка часто содержит название целиком + подзаголовок, или наоборот
        double contain = 0;
        if (ca.Length >= 4 && cb.Length >= 4 && (ca.Contains(cb) || cb.Contains(ca)))
            contain = 0.75 + 0.2 * Math.Min(ca.Length, cb.Length) / Math.Max(ca.Length, cb.Length);

        var score = Math.Max(lev, Math.Max(jac * 0.95, contain));
        // Разные номера частей («Game» vs «Game 2», «0», «II») — это разные игры
        if (!NumberTokens(ta).SetEquals(NumberTokens(tb))) score -= 0.15;
        return Math.Max(0, score);
    }

    private static readonly HashSet<string> Roman = new() { "ii", "iii", "iv", "v", "vi", "vii", "viii", "ix", "x" };

    private static HashSet<string> NumberTokens(IEnumerable<string> tokens) =>
        tokens.Where(t => t.All(char.IsDigit) || Roman.Contains(t)).ToHashSet();

    public static int Levenshtein(string a, string b)
    {
        if (a.Length == 0) return b.Length;
        if (b.Length == 0) return a.Length;
        var prev = new int[b.Length + 1];
        var cur = new int[b.Length + 1];
        for (int j = 0; j <= b.Length; j++) prev[j] = j;
        for (int i = 1; i <= a.Length; i++)
        {
            cur[0] = i;
            for (int j = 1; j <= b.Length; j++)
            {
                int cost = a[i - 1] == b[j - 1] ? 0 : 1;
                cur[j] = Math.Min(Math.Min(cur[j - 1] + 1, prev[j] + 1), prev[j - 1] + cost);
            }
            (prev, cur) = (cur, prev);
        }
        return prev[b.Length];
    }

    public static double BestSimilarity(string query, IEnumerable<string> names)
    {
        double best = 0;
        foreach (var n in names)
        {
            if (string.IsNullOrWhiteSpace(n)) continue;
            best = Math.Max(best, Similarity(query, n));
            if (best >= 1) break;
        }
        return best;
    }
}
