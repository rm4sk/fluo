using System.Net;
using System.Net.Http.Headers;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json.Nodes;
using Fluo.Core.Data;
using Fluo.Core.Settings;

namespace Fluo.Core.Translation;

public sealed record TranslationServiceInfo(string Id, string Name, string Note);
public sealed record TranslationLanguage(string Id, string Name);

public sealed class TranslationException : Exception
{
    public TranslationException(string message, Exception? inner = null) : base(message, inner) { }
}

/// <summary>
/// Машинный перевод описаний через бесплатные сервисы без ключей API.
/// Результаты кэшируются в БД (повторный перевод того же текста не отправляется в сеть).
/// </summary>
public sealed class TranslationService : IDisposable
{
    public static readonly IReadOnlyList<TranslationServiceInfo> Services = new[]
    {
        new TranslationServiceInfo("google", "Google Translate", "Бесплатный веб-интерфейс Google, без ключа. Хорошее качество, длинные тексты."),
        new TranslationServiceInfo("mymemory", "MyMemory", "Бесплатный API MyMemory (translated.net), без ключа. Лимит ≈ 5000 символов в сутки."),
        new TranslationServiceInfo("lingva", "Lingva Translate", "Открытый прокси-интерфейс к Google без отслеживания. Адрес сервера можно изменить."),
    };

    public static readonly IReadOnlyList<TranslationLanguage> Languages = new[]
    {
        new TranslationLanguage("ru", "Русский"), new TranslationLanguage("uk", "Українська"), new TranslationLanguage("be", "Беларуская"),
        new TranslationLanguage("en", "English"), new TranslationLanguage("de", "Deutsch"), new TranslationLanguage("fr", "Français"),
        new TranslationLanguage("es", "Español"), new TranslationLanguage("it", "Italiano"), new TranslationLanguage("pl", "Polski"),
        new TranslationLanguage("pt", "Português"), new TranslationLanguage("ja", "日本語"), new TranslationLanguage("zh-CN", "中文"),
        new TranslationLanguage("ko", "한국어"), new TranslationLanguage("kk", "Қазақ"), new TranslationLanguage("lv", "Latviešu"),
    };

    public static string ServiceName(string id) => Services.FirstOrDefault(s => s.Id == id)?.Name ?? id;

    private readonly HttpClient _http;
    private readonly Database _db;
    private readonly SettingsService _settings;

    public TranslationService(Database db, SettingsService settings)
    {
        _db = db; _settings = settings;
        var handler = new SocketsHttpHandler { AutomaticDecompression = DecompressionMethods.All, PooledConnectionLifetime = TimeSpan.FromMinutes(5) };
        _http = new HttpClient(handler) { Timeout = TimeSpan.FromSeconds(30) };
        _http.DefaultRequestHeaders.UserAgent.Add(new ProductInfoHeaderValue("Mozilla", "5.0"));
        _http.DefaultRequestHeaders.UserAgent.Add(new ProductInfoHeaderValue("Fluo-VN-Launcher", "1.0"));
    }

    private static string Key(string service, string lang, string text)
    {
        var hash = Convert.ToHexString(SHA256.HashData(Encoding.UTF8.GetBytes(text)));
        return $"{service}|{lang}|{hash}";
    }

    public string? GetCached(string text, string? service = null, string? lang = null)
    {
        var s = _settings.Current;
        try { return _db.GetTranslation(Key(service ?? s.TranslateService, lang ?? s.TranslateTarget, text)); }
        catch { return null; }
    }

    public async Task<string> TranslateAsync(string text, CancellationToken ct, string? service = null, string? lang = null)
    {
        var s = _settings.Current;
        service ??= s.TranslateService;
        lang ??= s.TranslateTarget;
        if (string.IsNullOrWhiteSpace(text)) return text;
        var key = Key(service, lang, text);
        var cached = GetCached(text, service, lang);
        if (cached != null) return cached;

        string result;
        try
        {
            result = service switch
            {
                "mymemory" => await MyMemoryAsync(text, lang, ct),
                "lingva" => await LingvaAsync(text, lang, s.LingvaInstance, ct),
                _ => await GoogleAsync(text, lang, ct),
            };
        }
        catch (TranslationException) { throw; }
        catch (OperationCanceledException) when (ct.IsCancellationRequested) { throw; }
        catch (TaskCanceledException ex) { throw new TranslationException($"{ServiceName(service)} не отвечает (таймаут).", ex); }
        catch (HttpRequestException ex) { throw new TranslationException($"Нет подключения к {ServiceName(service)}: {ex.Message}", ex); }
        catch (Exception ex) { throw new TranslationException($"{ServiceName(service)}: не удалось разобрать ответ ({ex.Message}).", ex); }

        if (string.IsNullOrWhiteSpace(result)) throw new TranslationException($"{ServiceName(service)} вернул пустой перевод.");
        try { _db.SaveTranslation(key, service, lang, result); } catch (Exception ex) { Log.Warn("Кэш перевода: " + ex.Message); }
        return result;
    }

    /// <summary>Делит текст на части по абзацам (и предложениям для очень длинных абзацев), сохраняя переносы строк.</summary>
    private static List<string> Chunk(string text, int max)
    {
        var parts = new List<string>();
        var sb = new StringBuilder();
        foreach (var para in text.Replace("\r\n", "\n").Split('\n'))
        {
            var pieces = para.Length <= max ? new[] { para } : SplitSentences(para, max);
            foreach (var p in pieces)
            {
                if (sb.Length > 0 && sb.Length + p.Length + 1 > max) { parts.Add(sb.ToString()); sb.Clear(); }
                if (sb.Length > 0) sb.Append('\n');
                sb.Append(p);
            }
        }
        if (sb.Length > 0) parts.Add(sb.ToString());
        return parts;
    }

    private static string[] SplitSentences(string s, int max)
    {
        var res = new List<string>();
        var cur = new StringBuilder();
        foreach (var word in s.Split(' '))
        {
            if (cur.Length > 0 && cur.Length + word.Length + 1 > max) { res.Add(cur.ToString()); cur.Clear(); }
            if (cur.Length > 0) cur.Append(' ');
            cur.Append(word);
        }
        if (cur.Length > 0) res.Add(cur.ToString());
        return res.ToArray();
    }

    private async Task<string> GoogleAsync(string text, string lang, CancellationToken ct)
    {
        var sb = new StringBuilder();
        foreach (var chunk in Chunk(text, 4000))
        {
            var url = $"https://translate.googleapis.com/translate_a/single?client=gtx&sl=auto&tl={Uri.EscapeDataString(lang)}&dt=t&ie=UTF-8&oe=UTF-8";
            using var content = new FormUrlEncodedContent(new[] { new KeyValuePair<string, string>("q", chunk) });
            using var resp = await _http.PostAsync(url, content, ct);
            var body = await resp.Content.ReadAsStringAsync(ct);
            if (!resp.IsSuccessStatusCode) throw new TranslationException($"Google Translate вернул ошибку {(int)resp.StatusCode}.");
            var arr = JsonNode.Parse(body)?[0]?.AsArray() ?? throw new TranslationException("Google Translate: неожиданный ответ.");
            if (sb.Length > 0) sb.Append('\n');
            foreach (var seg in arr) sb.Append(seg?[0]?.GetValue<string>() ?? "");
        }
        return sb.ToString();
    }

    private async Task<string> MyMemoryAsync(string text, string lang, CancellationToken ct)
    {
        // Ограничение MyMemory: до 500 байт на запрос. Описания VNDB в основном на английском.
        var sb = new StringBuilder();
        var first = true;
        foreach (var para in text.Replace("\r\n", "\n").Split('\n'))
        {
            if (!first) sb.Append('\n');
            first = false;
            if (para.Trim().Length == 0) { sb.Append(para); continue; }
            var pieces = Encoding.UTF8.GetByteCount(para) <= 450 ? new[] { para } : SplitSentences(para, 300);
            var line = new List<string>();
            foreach (var p in pieces)
            {
                var url = $"https://api.mymemory.translated.net/get?q={Uri.EscapeDataString(p)}&langpair=en|{Uri.EscapeDataString(lang)}";
                using var resp = await _http.GetAsync(url, ct);
                var body = await resp.Content.ReadAsStringAsync(ct);
                var j = JsonNode.Parse(body);
                var status = j?["responseStatus"]?.ToString();
                if (!resp.IsSuccessStatusCode || (status != null && status != "200"))
                {
                    var details = j?["responseDetails"]?.ToString();
                    throw new TranslationException("MyMemory: " + (string.IsNullOrWhiteSpace(details) ? $"ошибка {(int)resp.StatusCode}" : details));
                }
                line.Add(WebUtility.HtmlDecode(j?["responseData"]?["translatedText"]?.GetValue<string>() ?? ""));
            }
            sb.Append(string.Join(" ", line));
        }
        return sb.ToString();
    }

    private async Task<string> LingvaAsync(string text, string lang, string instance, CancellationToken ct)
    {
        instance = string.IsNullOrWhiteSpace(instance) ? "https://lingva.ml" : instance.TrimEnd('/');
        var sb = new StringBuilder();
        foreach (var chunk in Chunk(text, 1200))
        {
            // Lingva принимает текст в пути запроса; переносы строк передаются как есть (закодированные)
            var url = $"{instance}/api/v1/auto/{Uri.EscapeDataString(lang)}/{Uri.EscapeDataString(chunk)}";
            using var resp = await _http.GetAsync(url, ct);
            var body = await resp.Content.ReadAsStringAsync(ct);
            if (!resp.IsSuccessStatusCode) throw new TranslationException($"Lingva ({instance}) вернул ошибку {(int)resp.StatusCode}.");
            var j = JsonNode.Parse(body);
            if (sb.Length > 0) sb.Append('\n');
            sb.Append(j?["translation"]?.GetValue<string>() ?? throw new TranslationException("Lingva: неожиданный ответ."));
        }
        return sb.ToString();
    }

    public void Dispose() => _http.Dispose();
}
