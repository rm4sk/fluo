using System.Net;
using System.Net.Http.Headers;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using Fluo.Core.Models;

namespace Fluo.Core.Vndb;

public sealed class VndbException : Exception
{
    public bool IsNetworkError { get; }
    /// <summary>HTTP-код ответа (0 — нет ответа сервера).</summary>
    public int StatusCode { get; }
    public bool IsAuthError => StatusCode is 401 or 403;
    public bool IsRateLimit => StatusCode == 429;
    public VndbException(string message, bool network, Exception? inner = null, int status = 0) : base(message, inner)
    {
        IsNetworkError = network;
        StatusCode = status;
    }
}

/// <summary>
/// Клиент официального VNDB API v2 (Kana): https://api.vndb.org/kana.
/// Соблюдает ограничения: не более ~200 запросов за 5 минут (интервал ≥ 1.6 с при длительной нагрузке,
/// короткие всплески допускаются), обработка 429 с Retry-After, последовательные запросы.
/// </summary>
public sealed class VndbClient : IDisposable
{
    private const string BaseUrl = "https://api.vndb.org/kana/";
    private readonly HttpClient _http;
    private readonly SemaphoreSlim _gate = new(1, 1);
    private readonly Queue<DateTime> _recent = new();
    private DateTime _last = DateTime.MinValue;

    public VndbClient()
    {
        var handler = new SocketsHttpHandler { AutomaticDecompression = DecompressionMethods.All, PooledConnectionLifetime = TimeSpan.FromMinutes(5) };
        _http = new HttpClient(handler) { Timeout = TimeSpan.FromSeconds(25) };
        _http.DefaultRequestHeaders.UserAgent.Add(new ProductInfoHeaderValue("Fluo-VN-Launcher", "1.0"));
        _http.DefaultRequestHeaders.Accept.Add(new MediaTypeWithQualityHeaderValue("application/json"));
    }

    public HttpClient Http => _http;

    private async Task ThrottleAsync(CancellationToken ct)
    {
        // Минимальный интервал между запросами
        var wait = _last.AddMilliseconds(350) - DateTime.UtcNow;
        if (wait > TimeSpan.Zero) await Task.Delay(wait, ct);
        // Скользящее окно: не более 150 запросов за 5 минут (запас относительно лимита 200)
        while (_recent.Count > 0 && _recent.Peek() < DateTime.UtcNow.AddMinutes(-5)) _recent.Dequeue();
        if (_recent.Count >= 150)
        {
            var until = _recent.Peek().AddMinutes(5) - DateTime.UtcNow;
            if (until > TimeSpan.Zero) await Task.Delay(until, ct);
        }
        _last = DateTime.UtcNow;
        _recent.Enqueue(_last);
    }

    public async Task<JsonNode> PostAsync(string endpoint, object body, CancellationToken ct)
        => await SendAsync(HttpMethod.Post, endpoint, body, null, ct) ?? throw new VndbException("Пустой ответ VNDB", false);

    /// <summary>
    /// Универсальный запрос к API. token — токен пользователя (заголовок «Authorization: Token …»); в журнал не пишется.
    /// Возвращает null для ответов без тела (204 No Content).
    /// </summary>
    public async Task<JsonNode?> SendAsync(HttpMethod method, string endpoint, object? body, string? token, CancellationToken ct)
    {
        await _gate.WaitAsync(ct);
        try
        {
            for (int attempt = 0; ; attempt++)
            {
                await ThrottleAsync(ct);
                HttpResponseMessage resp;
                try
                {
                    using var req = new HttpRequestMessage(method, BaseUrl + endpoint);
                    if (body != null)
                        req.Content = new StringContent(body is string s ? s : JsonSerializer.Serialize(body), Encoding.UTF8, "application/json");
                    if (token != null) req.Headers.Authorization = new AuthenticationHeaderValue("Token", token);
                    resp = await _http.SendAsync(req, ct);
                }
                catch (TaskCanceledException) when (!ct.IsCancellationRequested)
                {
                    if (attempt < 2) continue;
                    throw new VndbException("VNDB не отвечает (таймаут).", true);
                }
                catch (HttpRequestException ex)
                {
                    throw new VndbException("Нет подключения к VNDB: " + ex.Message, true, ex);
                }

                using (resp)
                {
                    if (resp.StatusCode == (HttpStatusCode)429 && attempt < 3)
                    {
                        var ra = resp.Headers.RetryAfter?.Delta ?? TimeSpan.FromSeconds(5 * (attempt + 1));
                        Log.Warn($"VNDB 429, ожидание {ra.TotalSeconds:0} с");
                        await Task.Delay(ra, ct);
                        continue;
                    }
                    if ((int)resp.StatusCode >= 500 && attempt < 2)
                    {
                        await Task.Delay(2000 * (attempt + 1), ct);
                        continue;
                    }
                    var text = await resp.Content.ReadAsStringAsync(ct);
                    if (!resp.IsSuccessStatusCode)
                    {
                        var code = (int)resp.StatusCode;
                        var msg = code switch
                        {
                            401 => "токен недействителен или отозван",
                            403 => "недостаточно прав у токена",
                            429 => "превышен лимит запросов, повторите позже",
                            _ => text.Trim(),
                        };
                        throw new VndbException($"VNDB вернул ошибку {code}: {msg}", code >= 500, null, code);
                    }
                    if (string.IsNullOrWhiteSpace(text)) return null;
                    return JsonNode.Parse(text);
                }
            }
        }
        finally { _gate.Release(); }
    }

    private const string SearchFields =
        "id,title,alttitle,titles.title,titles.latin,titles.lang,titles.main,aliases,released,rating,votecount,image.url,image.thumbnail,image.sexual,developers.name";

    private const string FullFields =
        "id,title,alttitle,titles.title,titles.latin,titles.lang,titles.main,aliases,released,rating,votecount,description," +
        "length,length_minutes,languages,olang,platforms,image.url,image.sexual,developers.name," +
        "screenshots.url,screenshots.thumbnail,screenshots.sexual,screenshots.violence," +
        "tags.id,tags.name,tags.category,tags.rating,tags.spoiler";

    public static string? NormalizeId(string input)
    {
        input = input.Trim();
        var m = System.Text.RegularExpressions.Regex.Match(input, @"(?:vndb\.org/)?v(\d+)", System.Text.RegularExpressions.RegexOptions.IgnoreCase);
        if (m.Success) return "v" + m.Groups[1].Value;
        if (int.TryParse(input, out var n) && n > 0) return "v" + n;
        return null;
    }

    public async Task<List<VnCandidate>> SearchAsync(string query, int results, CancellationToken ct)
    {
        var body = new { filters = new object[] { "search", "=", query }, fields = SearchFields, results, sort = "searchrank" };
        var json = await PostAsync("vn", body, ct);
        return ParseCandidates(json);
    }

    /// <summary>
    /// VN из VNDB по Steam AppID (через внешние ссылки релизов). Результат: appid → id VN.
    /// AppID, для которых в VNDB нет релиза, в словарь не попадают (это не визуальная новелла).
    /// </summary>
    public async Task<Dictionary<int, string>> FindVnBySteamAsync(IReadOnlyCollection<int> appIds, CancellationToken ct)
    {
        var map = new Dictionary<int, (string vn, int vnCount)>();
        foreach (var chunk in appIds.Distinct().Chunk(40))
        {
            var filters = new List<object> { "or" };
            foreach (var id in chunk) filters.Add(new object[] { "extlink", "=", new object[] { "steam", id } });
            if (chunk.Length == 1) filters = new List<object>((object[])filters[1]);
            int page = 1;
            while (true)
            {
                var body = new { filters = filters.ToArray(), fields = "id,vns.id,extlinks.name,extlinks.id", results = 100, page };
                var json = await PostAsync("release", body, ct);
                foreach (var r in json["results"]?.AsArray() ?? new JsonArray())
                {
                    var vns = (r?["vns"]?.AsArray() ?? new JsonArray()).Select(v => J.S(v?["id"])).Where(v => v != null).ToList();
                    if (vns.Count == 0) continue;
                    foreach (var e in r?["extlinks"]?.AsArray() ?? new JsonArray())
                    {
                        if (J.S(e?["name"]) != "steam" || !int.TryParse(J.S(e?["id"]), out var appId) || !chunk.Contains(appId)) continue;
                        // Предпочитаем релиз с одной VN (а не сборник)
                        if (!map.TryGetValue(appId, out var cur) || vns.Count < cur.vnCount) map[appId] = (vns[0]!, vns.Count);
                    }
                }
                if (json["more"]?.GetValue<bool>() != true || page >= 5) break;
                page++;
            }
        }
        return map.ToDictionary(kv => kv.Key, kv => kv.Value.vn);
    }

    public async Task<VnCandidate?> GetCandidateAsync(string id, CancellationToken ct)
    {
        var body = new { filters = new object[] { "id", "=", id }, fields = SearchFields, results = 1 };
        var json = await PostAsync("vn", body, ct);
        return ParseCandidates(json).FirstOrDefault();
    }

    private static List<VnCandidate> ParseCandidates(JsonNode json)
    {
        var list = new List<VnCandidate>();
        foreach (var r in json["results"]?.AsArray() ?? new JsonArray())
        {
            if (r == null) continue;
            var c = new VnCandidate
            {
                Id = r["id"]?.GetValue<string>() ?? "",
                Title = r["title"]?.GetValue<string>() ?? "",
                AltTitle = J.S(r["alttitle"]),
                Released = J.S(r["released"]),
                Rating = J.D(r["rating"]),
                ImageUrl = J.S(r["image"]?["thumbnail"]) ?? J.S(r["image"]?["url"]),
                ImageSexual = r["image"]?["sexual"]?.GetValue<double>() ?? 0,
                VoteCount = J.I(r["votecount"]) ?? 0,
            };
            foreach (var d in r["developers"]?.AsArray() ?? new JsonArray())
                if (d?["name"] != null) c.Developers.Add(d["name"]!.GetValue<string>());
            c.AllNames.Add(c.Title);
            if (c.AltTitle != null) c.AllNames.Add(c.AltTitle);
            foreach (var t in r["titles"]?.AsArray() ?? new JsonArray())
            {
                if (t?["title"] != null) c.AllNames.Add(t["title"]!.GetValue<string>());
                if (J.S(t?["latin"]) is { } ls) c.AllNames.Add(ls);
            }
            foreach (var a in r["aliases"]?.AsArray() ?? new JsonArray())
                if (a != null) c.Aliases.Add(a.GetValue<string>());
            c.AllNames = c.AllNames.Distinct().ToList();
            list.Add(c);
        }
        return list;
    }

    /// <summary>Полные метаданные VN + данные изданий (издатели, возрастной рейтинг).</summary>
    public async Task<VnMetadata?> GetVnAsync(string id, CancellationToken ct)
    {
        var body = new { filters = new object[] { "id", "=", id }, fields = FullFields, results = 1 };
        var json = await PostAsync("vn", body, ct);
        var r = json["results"]?.AsArray().FirstOrDefault();
        if (r == null) return null;

        var m = new VnMetadata
        {
            VndbId = r["id"]!.GetValue<string>(),
            Title = r["title"]?.GetValue<string>() ?? "",
            AltTitle = J.S(r["alttitle"]),
            Released = J.S(r["released"]),
            Rating = J.D(r["rating"]),
            VoteCount = r["votecount"]?.GetValue<int>() ?? 0,
            Description = VndbMarkup.ToPlainText(J.S(r["description"])),
            LengthMinutes = J.I(r["length_minutes"]),
            LengthCategory = J.I(r["length"]),
            ImageUrl = J.S(r["image"]?["url"]),
            ImageSexual = r["image"]?["sexual"]?.GetValue<double>() ?? 0,
            FetchedUtc = DateTime.UtcNow,
        };
        foreach (var t in r["titles"]?.AsArray() ?? new JsonArray())
        {
            if (t == null) continue;
            m.Titles.Add(new VnTitle
            {
                Title = t["title"]?.GetValue<string>() ?? "",
                Latin = J.S(t["latin"]),
                Lang = J.S(t["lang"]),
                Main = t["main"]?.GetValue<bool>() ?? false,
            });
        }
        foreach (var a in r["aliases"]?.AsArray() ?? new JsonArray()) if (a != null) m.Aliases.Add(a.GetValue<string>());
        foreach (var a in r["languages"]?.AsArray() ?? new JsonArray()) if (a != null) m.Languages.Add(a.GetValue<string>());
        if (J.S(r["olang"]) is { } ol) m.OriginalLanguages.Add(ol);
        foreach (var a in r["platforms"]?.AsArray() ?? new JsonArray()) if (a != null) m.Platforms.Add(a.GetValue<string>());
        foreach (var d in r["developers"]?.AsArray() ?? new JsonArray())
            if (d?["name"] != null) m.Developers.Add(d["name"]!.GetValue<string>());
        foreach (var s in r["screenshots"]?.AsArray() ?? new JsonArray())
        {
            if (s == null) continue;
            m.Screenshots.Add(new VnScreenshot
            {
                Url = s["url"]?.GetValue<string>() ?? "",
                Thumbnail = J.S(s["thumbnail"]),
                Sexual = s["sexual"]?.GetValue<double>() ?? 0,
                Violence = s["violence"]?.GetValue<double>() ?? 0,
            });
        }
        foreach (var t in r["tags"]?.AsArray() ?? new JsonArray())
        {
            if (t == null) continue;
            m.Tags.Add(new VnTag
            {
                Id = t["id"]?.GetValue<string>() ?? "",
                Name = t["name"]?.GetValue<string>() ?? "",
                Category = t["category"]?.GetValue<string>() ?? "cont",
                Rating = t["rating"]?.GetValue<double>() ?? 0,
                Spoiler = t["spoiler"]?.GetValue<int>() ?? 0,
            });
        }
        m.Tags.Sort((a, b) => b.Rating.CompareTo(a.Rating));
        m.Genres = GenreMap.FromTags(m.Tags);

        // Издания: издатели и возрастной рейтинг (необязательная часть — ошибка не мешает основным данным)
        try
        {
            var relBody = new
            {
                filters = new object[] { "vn", "=", new object[] { "id", "=", id } },
                fields = "minage,official,producers.name,producers.developer,producers.publisher",
                results = 100,
            };
            var rel = await PostAsync("release", relBody, ct);
            var publishers = new List<string>();
            var ages = new List<int>();
            foreach (var x in rel["results"]?.AsArray() ?? new JsonArray())
            {
                if (x == null) continue;
                if (J.I(x["minage"]) is int age && (x["official"]?.GetValue<bool>() ?? true)) ages.Add(age);
                foreach (var p in x["producers"]?.AsArray() ?? new JsonArray())
                    if (p?["publisher"]?.GetValue<bool>() == true && p["name"] != null)
                    {
                        var n = p["name"]!.GetValue<string>();
                        if (!publishers.Contains(n)) publishers.Add(n);
                    }
            }
            m.Publishers = publishers;
            if (ages.Count > 0) m.AgeRating = ages.Max();
        }
        catch (VndbException ex) when (!ex.IsNetworkError)
        {
            Log.Warn($"VNDB releases {id}: {ex.Message}");
        }
        return m;
    }

    /// <summary>Релизы VN: язык, машинный перевод, тип (Relation), издатели. До 3 страниц по 100.</summary>
    public async Task<List<ReleaseInfo>> GetReleasesAsync(string vnId, CancellationToken ct)
    {
        var list = new List<ReleaseInfo>();
        int page = 1;
        while (true)
        {
            var body = new
            {
                filters = new object[] { "vn", "=", new object[] { "id", "=", vnId } },
                fields = "id,title,alttitle,released,minage,official,patch,freeware,platforms,languages.lang,languages.mtl,vns.id,vns.rtype,producers.name,producers.developer,producers.publisher",
                sort = "released",
                results = 100,
                page,
            };
            var json = await PostAsync("release", body, ct);
            foreach (var r in json["results"]?.AsArray() ?? new JsonArray())
            {
                if (r == null) continue;
                var rel = new ReleaseInfo
                {
                    Id = J.S(r["id"]) ?? "",
                    Title = J.S(r["title"]) ?? "",
                    Released = J.S(r["released"]),
                    MinAge = J.I(r["minage"]),
                    Official = r["official"]?.GetValue<bool>() ?? true,
                    Patch = r["patch"]?.GetValue<bool>() ?? false,
                    Freeware = r["freeware"]?.GetValue<bool>() ?? false,
                };
                foreach (var l in r["languages"]?.AsArray() ?? new JsonArray())
                {
                    if (J.S(l?["lang"]) is { } lang && !rel.Languages.Contains(lang)) rel.Languages.Add(lang);
                    if (l?["mtl"]?.GetValue<bool>() == true) rel.Mtl = true;
                }
                foreach (var pl in r["platforms"]?.AsArray() ?? new JsonArray())
                    if (J.S(pl) is { } ps) rel.Platforms.Add(ps);
                foreach (var v in r["vns"]?.AsArray() ?? new JsonArray())
                    if (J.S(v?["id"]) == vnId) rel.Rtype = J.S(v?["rtype"]);
                foreach (var pr in r["producers"]?.AsArray() ?? new JsonArray())
                {
                    if (J.S(pr?["name"]) is not { } name) continue;
                    if (pr?["publisher"]?.GetValue<bool>() == true && !rel.Publishers.Contains(name)) rel.Publishers.Add(name);
                    if (pr?["developer"]?.GetValue<bool>() == true && !rel.Developers.Contains(name)) rel.Developers.Add(name);
                }
                list.Add(rel);
            }
            if (json["more"]?.GetValue<bool>() != true || page >= 3) break;
            page++;
        }
        return list;
    }

    private const string CharacterFields =
        "id,name,original,aliases,description,image.url,image.sexual,image.violence," +
        "blood_type,height,weight,bust,waist,hips,cup,age,birthday,sex," +
        "vns.id,vns.role,vns.spoiler,traits.id,traits.name,traits.spoiler,traits.group_name";

    private static int RoleOrder(string? role) => role switch
    {
        "main" => 0,
        "primary" => 1,
        "side" => 2,
        "appears" => 3,
        _ => 4,
    };

    private static int NumericId(string id) =>
        id.Length > 1 && int.TryParse(id[1..], out var n) ? n : int.MaxValue;

    /// <summary>Персонажи VN из VNDB API v2 (/kana/character). До 5 страниц по 100.</summary>
    public async Task<List<VnCharacter>> GetCharactersAsync(string vnId, CancellationToken ct)
    {
        var list = new List<VnCharacter>();
        int page = 1;
        while (true)
        {
            var body = new
            {
                filters = new object[] { "vn", "=", new object[] { "id", "=", vnId } },
                fields = CharacterFields,
                results = 100,
                page,
            };
            var json = await PostAsync("character", body, ct);
            foreach (var r in json["results"]?.AsArray() ?? new JsonArray())
            {
                if (r == null) continue;
                string role = "appears";
                int spoiler = 0;
                bool matchedVn = false;
                foreach (var v in r["vns"]?.AsArray() ?? new JsonArray())
                {
                    if (J.S(v?["id"]) != vnId) continue;
                    var vr = J.S(v?["role"]) ?? "appears";
                    var vs = J.I(v?["spoiler"]) ?? 0;
                    if (!matchedVn || RoleOrder(vr) < RoleOrder(role) || (RoleOrder(vr) == RoleOrder(role) && vs < spoiler))
                    {
                        role = vr;
                        spoiler = vs;
                        matchedVn = true;
                    }
                }

                string? sex = null, sexSpoiler = null;
                if (r["sex"] is JsonArray sexArr)
                {
                    if (sexArr.Count > 0) sex = J.S(sexArr[0]);
                    if (sexArr.Count > 1) sexSpoiler = J.S(sexArr[1]);
                }

                int[]? birthday = null;
                if (r["birthday"] is JsonArray bArr && bArr.Count >= 2 && J.I(bArr[0]) is int bm && J.I(bArr[1]) is int bd)
                    birthday = new[] { bm, bd };

                var ch = new VnCharacter
                {
                    Id = J.S(r["id"]) ?? "",
                    Name = J.S(r["name"]) ?? "",
                    Original = J.S(r["original"]),
                    Description = J.S(r["description"]),
                    Role = role,
                    Spoiler = spoiler,
                    ImageUrl = J.S(r["image"]?["url"]),
                    ImageSexual = J.D(r["image"]?["sexual"]) ?? 0,
                    ImageViolence = J.D(r["image"]?["violence"]) ?? 0,
                    Sex = sex,
                    SexSpoiler = sexSpoiler,
                    Age = J.I(r["age"]),
                    Birthday = birthday,
                    BloodType = J.S(r["blood_type"]),
                    Height = J.I(r["height"]),
                    Weight = J.I(r["weight"]),
                    Bust = J.I(r["bust"]),
                    Waist = J.I(r["waist"]),
                    Hips = J.I(r["hips"]),
                    Cup = J.S(r["cup"]),
                };
                foreach (var a in r["aliases"]?.AsArray() ?? new JsonArray())
                    if (J.S(a) is { Length: > 0 } al) ch.Aliases.Add(al);
                foreach (var t in r["traits"]?.AsArray() ?? new JsonArray())
                {
                    if (t == null) continue;
                    var tname = J.S(t["name"]);
                    if (string.IsNullOrEmpty(tname)) continue;
                    ch.Traits.Add(new VnCharacterTrait
                    {
                        Id = J.S(t["id"]) ?? "",
                        Name = tname,
                        Group = J.S(t["group_name"]),
                        Spoiler = J.I(t["spoiler"]) ?? 0,
                    });
                }
                list.Add(ch);
            }
            if (json["more"]?.GetValue<bool>() != true || page >= 5) break;
            page++;
        }

        // Озвучка персонажей (сэйю) для этой VN — необязательная часть, ошибка не мешает показу персонажей
        if (list.Count > 0)
        {
            try
            {
                var vaBody = new
                {
                    filters = new object[] { "id", "=", vnId },
                    fields = "va.note,va.staff.id,va.staff.name,va.staff.original,va.character.id",
                    results = 1,
                };
                var vaJson = await PostAsync("vn", vaBody, ct);
                var vnNode = vaJson["results"]?.AsArray().FirstOrDefault();
                var byChar = list.ToDictionary(c => c.Id, StringComparer.OrdinalIgnoreCase);
                foreach (var va in vnNode?["va"]?.AsArray() ?? new JsonArray())
                {
                    var cid = J.S(va?["character"]?["id"]);
                    var sid = J.S(va?["staff"]?["id"]);
                    var sname = J.S(va?["staff"]?["name"]);
                    if (cid == null || sid == null || string.IsNullOrEmpty(sname) || !byChar.TryGetValue(cid, out var ch)) continue;
                    var note = J.S(va?["note"]);
                    if (ch.VoiceActors.Any(x => x.StaffId == sid && x.Note == note)) continue;
                    ch.VoiceActors.Add(new VnVoiceActor
                    {
                        StaffId = sid,
                        Name = sname,
                        Original = J.S(va?["staff"]?["original"]),
                        Note = note,
                    });
                }
            }
            catch (VndbException ex) when (!ex.IsNetworkError)
            {
                Log.Warn($"VNDB VA {vnId}: {ex.Message}");
            }
        }

        list.Sort((a, b) =>
        {
            int c = RoleOrder(a.Role).CompareTo(RoleOrder(b.Role));
            if (c != 0) return c;
            c = a.Spoiler.CompareTo(b.Spoiler);
            if (c != 0) return c;
            return NumericId(a.Id).CompareTo(NumericId(b.Id));
        });
        return list;
    }

    public void Dispose() => _http.Dispose();
}

