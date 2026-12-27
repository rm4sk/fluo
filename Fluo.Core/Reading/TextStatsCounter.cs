using System.Globalization;
using System.Text;
using System.Text.Json;

namespace Fluo.Core.Reading;

/// <summary>Разобранное событие чтения от буфера обмена, texthooker WebSocket или ExStatic-клиента.</summary>
public sealed record ReadingUpdate(
    long Chars,
    long Lines,
    double? ExplicitSeconds = null,
    string? ProcessPath = null,
    bool IsAbsoluteTotal = false,
    string Source = "text");

/// <summary>
/// Подсчёт прочитанных символов в стиле ExStatic:
/// убирает пробелы, управляющие символы и (по настройке) пунктуацию/символы,
/// отсеивает случайные URL/пути и дубликаты подряд.
/// </summary>
public static class TextStatsCounter
{
    public const int MaxLineLength = 2000;

    /// <summary>Подсчёт значимых символов в строке текста.</summary>
    public static int CountChars(string? text, bool ignorePunctuation)
    {
        if (string.IsNullOrWhiteSpace(text)) return 0;
        int count = 0;
        foreach (var rune in text.EnumerateRunes())
        {
            if (Rune.IsWhiteSpace(rune) || Rune.IsControl(rune)) continue;
            var cat = Rune.GetUnicodeCategory(rune);
            if (cat == UnicodeCategory.Format || cat == UnicodeCategory.Surrogate || cat == UnicodeCategory.PrivateUse)
                continue;
            if (ignorePunctuation)
            {
                if (IsPunctuationOrSymbol(cat, rune.Value)) continue;
            }
            count++;
        }
        return count;
    }

    private static bool IsPunctuationOrSymbol(UnicodeCategory cat, int cp)
    {
        if (cat is UnicodeCategory.ConnectorPunctuation
            or UnicodeCategory.DashPunctuation
            or UnicodeCategory.OpenPunctuation
            or UnicodeCategory.ClosePunctuation
            or UnicodeCategory.InitialQuotePunctuation
            or UnicodeCategory.FinalQuotePunctuation
            or UnicodeCategory.OtherPunctuation
            or UnicodeCategory.MathSymbol
            or UnicodeCategory.CurrencySymbol
            or UnicodeCategory.ModifierSymbol
            or UnicodeCategory.OtherSymbol)
            return true;

        // CJK punctuation & fullwidth symbols block (U+3000..U+303F) except iteration marks (々 U+3005, 〆 U+3006)
        if (cp is >= 0x3000 and <= 0x303F && cp != 0x3005 && cp != 0x3006)
            return true;

        return false;
    }

    /// <summary>Проверка, похожа ли строка из буфера обмена на текст визуальной новеллы (а не на URL, путь или огромный копипаст).</summary>
    public static bool IsLikelyClipboardNovelText(string? raw)
    {
        if (string.IsNullOrWhiteSpace(raw)) return false;
        var s = raw.Trim();
        if (s.Length == 0 || s.Length > MaxLineLength) return false;
        if (s.StartsWith("http://", StringComparison.OrdinalIgnoreCase)
            || s.StartsWith("https://", StringComparison.OrdinalIgnoreCase)
            || s.StartsWith("file://", StringComparison.OrdinalIgnoreCase)
            || s.StartsWith("www.", StringComparison.OrdinalIgnoreCase))
            return false;
        // Локальный путь вида C:\... или \\server\...
        if ((s.Length >= 3 && char.IsLetter(s[0]) && s[1] == ':' && (s[2] == '\\' || s[2] == '/'))
            || s.StartsWith("\\\\", StringComparison.Ordinal))
            return false;
        // Слишком много переносов строк (например, скопирован код или таблица)
        int newlines = 0;
        for (int i = 0; i < s.Length; i++)
            if (s[i] == '\n' && ++newlines > 12) return false;
        return true;
    }

    /// <summary>
    /// Разбирает сообщение, полученное по WebSocket:
    /// 1) JSON формата ExStatic/Tadoku: { "time": 12.5, "process_path": "...", "chars_read": 340 }
    /// 2) JSON texthooker / Agent / LunaTranslator: { "sentence": "..." } / { "text": "..." } / { "line": "..." } / { "content": "..." }
    /// 3) Обычный текст строки.
    /// </summary>
    public static ReadingUpdate? ParseWebSocketMessage(string raw, bool ignorePunctuation, string source)
    {
        if (string.IsNullOrWhiteSpace(raw)) return null;
        var trimmed = raw.Trim();

        if (trimmed.StartsWith('{') && trimmed.EndsWith('}'))
        {
            try
            {
                using var doc = JsonDocument.Parse(trimmed);
                var root = doc.RootElement;
                if (root.ValueKind == JsonValueKind.Object)
                {
                    // Формат ExStatic / Tadoku
                    bool hasTime = root.TryGetProperty("time", out var timeEl) && timeEl.ValueKind == JsonValueKind.Number;
                    bool hasChars = root.TryGetProperty("chars_read", out var charsEl) && charsEl.ValueKind == JsonValueKind.Number;
                    string? procPath = root.TryGetProperty("process_path", out var ppEl) && ppEl.ValueKind == JsonValueKind.String
                        ? ppEl.GetString() : null;

                    if (hasTime || hasChars)
                    {
                        double? sec = hasTime ? timeEl.GetDouble() : null;
                        long chars = hasChars ? Math.Max(0, charsEl.GetInt64()) : 0;
                        // В Tadoku/ExStatic форке chars_read может передаваться как дельта или как накопленное значение
                        bool isTotal = root.TryGetProperty("is_total", out var totEl) && totEl.ValueKind == JsonValueKind.True;
                        return new ReadingUpdate(chars, chars > 0 ? 1 : 0, sec, procPath, isTotal, "exstatic");
                    }

                    // Текстовый JSON от Textractor / Agent / LunaTranslator / texthooker
                    foreach (var key in new[] { "sentence", "text", "line", "content", "message", "data" })
                    {
                        if (root.TryGetProperty(key, out var val) && val.ValueKind == JsonValueKind.String)
                        {
                            var txt = val.GetString();
                            int c = CountChars(txt, ignorePunctuation);
                            return c > 0 ? new ReadingUpdate(c, 1, null, procPath, false, source) : null;
                        }
                    }
                    return null;
                }
            }
            catch
            {
                // Невалидный JSON — считаем как обычную строку текста
            }
        }

        int charsCount = CountChars(trimmed, ignorePunctuation);
        return charsCount > 0 ? new ReadingUpdate(charsCount, 1, null, null, false, source) : null;
    }
}
