using System.Net.Http.Headers;
using System.Text.Json.Nodes;
using Fluo.Core.Models;
using Fluo.Core.Vndb;

namespace Fluo.Core.Media;

public enum ArtKind { Cover, Banner }

/// <summary>Готовое изображение для обложки или баннера.</summary>
public sealed record ArtCandidate(string Url, string? Thumb, int Width, int Height, string Source, string? Note, bool Nsfw);

/// <summary>Игра в SteamGridDB.</summary>
public sealed record SgdbGame(int Id, string Name, string? Year);

/// <summary>Поиск готовых обложек и баннеров: VNDB (обложки релизов, скриншоты) и SteamGridDB (Grid / Hero).</summary>
public static class ArtSources
{
    // ---------------- VNDB ----------------
    public static async Task<List<ArtCandidate>> FromVndbAsync(VndbClient client, Game g, ArtKind kind, CancellationToken ct)
    {
        var list = new List<ArtCandidate>();
        var seen = new HashSet<string>();
        void Add(ArtCandidate c) { if (!string.IsNullOrEmpty(c.Url) && seen.Add(c.Url)) list.Add(c); }
        var m = g.Meta;
        if (g.VndbId == null) return list;

        if (kind == ArtKind.Cover && m?.ImageUrl != null)
            Add(new ArtCandidate(m.ImageUrl, m.ImageUrl, 0, 0, "VNDB", "Основная обложка VN", m.ImageSexual >= 1));

        var body = new
        {
            filters = new object[] { "vn", "=", new object[] { "id", "=", g.VndbId } },
            fields = "id,title,languages.lang,images.url,images.thumbnail,images.type,images.dims,images.sexual",
            sort = "released",
            results = 100,
        };
        var json = await client.PostAsync("release", body, ct);
        foreach (var r in json["results"]?.AsArray() ?? new JsonArray())
        {
            if (r == null) continue;
            var langs = string.Join(", ", (r["languages"]?.AsArray() ?? new JsonArray()).Select(l => J.S(l?["lang"])).Where(x => x != null));
            foreach (var im in r["images"]?.AsArray() ?? new JsonArray())
            {
                var type = J.S(im?["type"]);
                var url = J.S(im?["url"]);
                if (url == null) continue;
                int w = J.I(im?["dims"]?[0]) ?? 0, h = J.I(im?["dims"]?[1]) ?? 0;
                bool nsfw = (J.D(im?["sexual"]) ?? 0) >= 1;
                bool fits = kind == ArtKind.Cover
                    ? type is "pkgfront" or "dig" && (h == 0 || h >= w)
                    : (type is "pkgfront" or "dig" or "pkgcontent" && w > h * 1.2);
                if (!fits) continue;
                var note = (type == "dig" ? "цифровая обложка" : type == "pkgcontent" ? "иллюстрация" : "обложка релиза") + (langs.Length > 0 ? " · " + langs : "");
                Add(new ArtCandidate(url, J.S(im?["thumbnail"]) ?? url, w, h, "VNDB", note, nsfw));
            }
        }
        if (kind == ArtKind.Banner && m != null)
            foreach (var s in m.Screenshots)
                Add(new ArtCandidate(s.Url, s.Thumbnail ?? s.Url, 0, 0, "VNDB", "скриншот", s.Sexual >= 1));
        return list;
    }

    // ---------------- SteamGridDB ----------------
    private static readonly HttpClient Sgdb = CreateSgdb();
    private static HttpClient CreateSgdb()
    {
        var h = new HttpClient { BaseAddress = new Uri("https://www.steamgriddb.com/api/v2/"), Timeout = TimeSpan.FromSeconds(20) };
        h.DefaultRequestHeaders.UserAgent.Add(new ProductInfoHeaderValue("Fluo", Updates.UpdateService.CurrentVersion.ToString(3)));
        return h;
    }

    private static async Task<JsonNode> SgdbGetAsync(string apiKey, string path, CancellationToken ct)
    {
        using var req = new HttpRequestMessage(HttpMethod.Get, path);
        req.Headers.Authorization = new AuthenticationHeaderValue("Bearer", apiKey.Trim());
        using var resp = await Sgdb.SendAsync(req, ct);
        if ((int)resp.StatusCode == 401) throw new InvalidOperationException("SteamGridDB отклонил API-ключ. Проверьте ключ в Настройки → VNDB и сеть.");
        if ((int)resp.StatusCode == 404) return new JsonObject { ["success"] = false };
        resp.EnsureSuccessStatusCode();
        return JsonNode.Parse(await resp.Content.ReadAsStringAsync(ct)) ?? new JsonObject();
    }

    public static async Task<SgdbGame?> SgdbBySteamAsync(string apiKey, int appId, CancellationToken ct)
    {
        var j = await SgdbGetAsync(apiKey, $"games/steam/{appId}", ct);
        var d = j["data"];
        return j["success"]?.GetValue<bool>() == true && d != null ? new SgdbGame(J.I(d["id"]) ?? 0, J.S(d["name"]) ?? "", null) : null;
    }

    public static async Task<List<SgdbGame>> SgdbSearchAsync(string apiKey, string term, CancellationToken ct)
    {
        var j = await SgdbGetAsync(apiKey, "search/autocomplete/" + Uri.EscapeDataString(term.Trim()), ct);
        var list = new List<SgdbGame>();
        foreach (var d in j["data"]?.AsArray() ?? new JsonArray())
        {
            if (d == null) continue;
            string? year = null;
            if (J.D(d["release_date"]) is double ts && ts > 0) year = DateTimeOffset.FromUnixTimeSeconds((long)ts).Year.ToString();
            list.Add(new SgdbGame(J.I(d["id"]) ?? 0, J.S(d["name"]) ?? "", year));
        }
        return list;
    }

    public static async Task<List<ArtCandidate>> FromSgdbAsync(string apiKey, int sgdbGameId, ArtKind kind, CancellationToken ct)
    {
        var path = kind == ArtKind.Cover
            ? $"grids/game/{sgdbGameId}?dimensions=600x900,342x482,660x930&types=static&nsfw=any&humor=false"
            : $"heroes/game/{sgdbGameId}?types=static&nsfw=any&humor=false";
        var j = await SgdbGetAsync(apiKey, path, ct);
        var list = new List<ArtCandidate>();
        foreach (var d in j["data"]?.AsArray() ?? new JsonArray())
        {
            if (d == null || J.S(d["url"]) is not { } url) continue;
            var style = J.S(d["style"]);
            var author = J.S(d["author"]?["name"]);
            var note = string.Join(" · ", new[] { style, author }.Where(x => !string.IsNullOrEmpty(x)));
            list.Add(new ArtCandidate(url, J.S(d["thumb"]) ?? url, J.I(d["width"]) ?? 0, J.I(d["height"]) ?? 0, "SteamGridDB",
                note.Length > 0 ? note : null, d["nsfw"]?.GetValue<bool>() == true));
        }
        return list;
    }
}

/// <summary>API-ключ SteamGridDB: шифруется DPAPI (CurrentUser), как токен VNDB.</summary>
public static class SgdbKeyStore
{
    private static string FilePath => Path.Combine(AppPaths.DataRoot, "sgdb_key.dat");
    private static string? _cached;
    private static bool _loaded;

    public static string? Key
    {
        get
        {
            if (_loaded) return _cached;
            _loaded = true;
            try
            {
                if (File.Exists(FilePath))
                    _cached = System.Text.Encoding.UTF8.GetString(VndbTokenStore.Protect(File.ReadAllBytes(FilePath), false));
            }
            catch (Exception ex) { Log.Warn("Не удалось прочитать ключ SteamGridDB: " + ex.Message); }
            return _cached;
        }
        set
        {
            _loaded = true;
            _cached = string.IsNullOrWhiteSpace(value) ? null : value.Trim();
            try
            {
                if (_cached == null) { if (File.Exists(FilePath)) File.Delete(FilePath); }
                else File.WriteAllBytes(FilePath, VndbTokenStore.Protect(System.Text.Encoding.UTF8.GetBytes(_cached), true));
            }
            catch (Exception ex) { Log.Warn("Сохранение ключа SteamGridDB: " + ex.Message); }
        }
    }
}
