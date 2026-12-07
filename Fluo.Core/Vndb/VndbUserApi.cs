using System.Runtime.InteropServices;
using System.Text.Json.Nodes;

namespace Fluo.Core.Vndb;

public sealed class VndbAuthInfo
{
    public string Id { get; init; } = "";
    public string Username { get; init; } = "";
    public List<string> Permissions { get; init; } = new();
    public bool CanRead => Permissions.Contains("listread");
    public bool CanWrite => Permissions.Contains("listwrite");
}

/// <summary>Запись личного списка VNDB (только поля, которые использует синхронизация).</summary>
public sealed class UlistEntry
{
    public string VnId { get; init; } = "";
    public int? Vote { get; init; }
    public string? Notes { get; init; }
    public List<int> Labels { get; init; } = new();
    public string? Title { get; init; }
    public string? AltTitle { get; init; }
    public long LastMod { get; init; }
}

/// <summary>
/// Операции с личным списком через официальный VNDB API v2 (Kana):
/// GET /authinfo, POST /ulist, PATCH /ulist/{id}, DELETE /ulist/{id}.
/// Метки статусов VNDB: 1 Playing, 2 Finished, 3 Stalled, 4 Dropped (5 Wishlist, 6 Blacklist, 7 Voted — не трогаем).
/// </summary>
public sealed class VndbUserApi
{
    public const int LabelPlaying = 1, LabelFinished = 2, LabelStalled = 3, LabelDropped = 4;
    public static readonly int[] StatusLabels = { LabelPlaying, LabelFinished, LabelStalled, LabelDropped };

    private readonly VndbClient _client;
    public VndbUserApi(VndbClient client) => _client = client;

    public async Task<VndbAuthInfo> GetAuthInfoAsync(string token, CancellationToken ct)
    {
        var j = await _client.SendAsync(HttpMethod.Get, "authinfo", null, token, ct)
                ?? throw new VndbException("Пустой ответ VNDB на /authinfo", false);
        var perms = new List<string>();
        foreach (var p in j["permissions"]?.AsArray() ?? new JsonArray()) if (p != null) perms.Add(p.GetValue<string>());
        return new VndbAuthInfo { Id = J.S(j["id"]) ?? "", Username = J.S(j["username"]) ?? "", Permissions = perms };
    }

    /// <summary>Личный список (все записи или только указанные VN). Постраничная загрузка по 100 записей.</summary>
    public async Task<Dictionary<string, UlistEntry>> GetUlistAsync(string token, string userId, IReadOnlyCollection<string>? onlyIds, bool withTitles, CancellationToken ct)
    {
        var result = new Dictionary<string, UlistEntry>(StringComparer.OrdinalIgnoreCase);
        var fields = "id,vote,notes,labels.id,lastmod" + (withTitles ? ",vn.title,vn.alttitle" : "");
        // Фильтр по id отправляем порциями, чтобы не превышать размер запроса
        var chunks = onlyIds == null ? new List<List<string>> { new() } : onlyIds.Distinct().Chunk(80).Select(c => c.ToList()).ToList();
        foreach (var chunk in chunks)
        {
            if (onlyIds != null && chunk.Count == 0) continue;
            object? filters = null;
            if (onlyIds != null)
                filters = chunk.Count == 1
                    ? new object[] { "id", "=", chunk[0] }
                    : new object[] { "or" }.Concat(chunk.Select(id => (object)new object[] { "id", "=", id })).ToArray();
            for (int page = 1; page < 500; page++)
            {
                var body = new Dictionary<string, object?>
                {
                    ["user"] = userId, ["fields"] = fields, ["results"] = 100, ["page"] = page, ["sort"] = "id",
                };
                if (filters != null) body["filters"] = filters;
                var j = await _client.SendAsync(HttpMethod.Post, "ulist", body, token, ct)
                        ?? throw new VndbException("Пустой ответ VNDB на /ulist", false);
                foreach (var r in j["results"]?.AsArray() ?? new JsonArray())
                {
                    if (r == null) continue;
                    var labels = new List<int>();
                    foreach (var l in r["labels"]?.AsArray() ?? new JsonArray())
                        if (J.I(l?["id"]) is int lid) labels.Add(lid);
                    var e = new UlistEntry
                    {
                        VnId = J.S(r["id"]) ?? "",
                        Vote = J.I(r["vote"]),
                        Notes = J.S(r["notes"]),
                        Labels = labels,
                        Title = J.S(r["vn"]?["title"]),
                        AltTitle = J.S(r["vn"]?["alttitle"]),
                        LastMod = (long)(J.D(r["lastmod"]) ?? 0),
                    };
                    if (e.VnId.Length > 0) result[e.VnId] = e;
                }
                if (j["more"]?.GetValue<bool>() != true) break;
            }
        }
        return result;
    }

    /// <summary>
    /// PATCH /ulist/{id}: передаются только указанные поля, остальные данные записи VNDB не изменяются.
    /// Если тайтла нет в списке, VNDB добавляет его.
    /// </summary>
    public async Task PatchAsync(string token, string vnId, UlistPatch patch, CancellationToken ct)
    {
        var body = patch.ToJson();
        if (body.Count == 0) return;
        await _client.SendAsync(HttpMethod.Patch, "ulist/" + vnId, body.ToJsonString(), token, ct);
    }

    /// <summary>DELETE /ulist/{id} — только по явному действию пользователя.</summary>
    public Task DeleteAsync(string token, string vnId, CancellationToken ct)
        => _client.SendAsync(HttpMethod.Delete, "ulist/" + vnId, null, token, ct);
}

public sealed class UlistPatch
{
    public bool SetVote { get; set; }
    public int? Vote { get; set; }
    public bool SetNotes { get; set; }
    public string? Notes { get; set; }
    public List<int> LabelsSet { get; } = new();
    public List<int> LabelsUnset { get; } = new();

    public bool IsEmpty => !SetVote && !SetNotes && LabelsSet.Count == 0 && LabelsUnset.Count == 0;

    public JsonObject ToJson()
    {
        var o = new JsonObject();
        if (SetVote) o["vote"] = Vote is int v ? JsonValue.Create(v) : null;
        if (SetNotes) o["notes"] = string.IsNullOrEmpty(Notes) ? null : JsonValue.Create(Notes);
        if (LabelsSet.Count > 0) o["labels_set"] = new JsonArray(LabelsSet.Select(x => (JsonNode?)JsonValue.Create(x)).ToArray());
        if (LabelsUnset.Count > 0) o["labels_unset"] = new JsonArray(LabelsUnset.Select(x => (JsonNode?)JsonValue.Create(x)).ToArray());
        return o;
    }

    public string Describe()
    {
        var parts = new List<string>();
        if (LabelsSet.Count > 0 || LabelsUnset.Count > 0) parts.Add("статус");
        if (SetVote) parts.Add("оценка");
        if (SetNotes) parts.Add("notes");
        return string.Join(", ", parts);
    }
}

/// <summary>
/// Хранение токена VNDB: шифрование Windows DPAPI (CurrentUser) в отдельном файле.
/// Токен расшифровывается только текущим пользователем Windows и никогда не пишется в журналы.
/// </summary>
public static class VndbTokenStore
{
    private static string FilePath => Path.Combine(AppPaths.DataRoot, "vndb_token.dat");
    private static readonly byte[] Entropy = "Fluo.VNDB.Token.v1"u8.ToArray();

    public static bool Exists => File.Exists(FilePath);

    public static void Save(string token)
    {
        var data = System.Text.Encoding.UTF8.GetBytes(token);
        File.WriteAllBytes(FilePath, Protect(data, true));
    }

    public static string? Load()
    {
        try
        {
            if (!File.Exists(FilePath)) return null;
            var raw = Protect(File.ReadAllBytes(FilePath), false);
            return System.Text.Encoding.UTF8.GetString(raw);
        }
        catch (Exception ex)
        {
            Log.Warn("Не удалось прочитать токен VNDB: " + ex.Message);
            return null;
        }
    }

    public static void Delete()
    {
        try { if (File.Exists(FilePath)) File.Delete(FilePath); } catch (Exception ex) { Log.Warn("Удаление токена VNDB: " + ex.Message); }
    }

    // ---- DPAPI ----
    [StructLayout(LayoutKind.Sequential)]
    private struct DataBlob { public int cbData; public IntPtr pbData; }

    [DllImport("crypt32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    private static extern bool CryptProtectData(ref DataBlob pDataIn, string? szDataDescr, ref DataBlob pOptionalEntropy,
        IntPtr pvReserved, IntPtr pPromptStruct, int dwFlags, ref DataBlob pDataOut);

    [DllImport("crypt32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    private static extern bool CryptUnprotectData(ref DataBlob pDataIn, IntPtr ppszDataDescr, ref DataBlob pOptionalEntropy,
        IntPtr pvReserved, IntPtr pPromptStruct, int dwFlags, ref DataBlob pDataOut);

    [DllImport("kernel32.dll")]
    private static extern IntPtr LocalFree(IntPtr hMem);

    private const int CRYPTPROTECT_UI_FORBIDDEN = 0x1;

    internal static byte[] Protect(byte[] input, bool encrypt)
    {
        var inBlob = new DataBlob();
        var entBlob = new DataBlob();
        var outBlob = new DataBlob();
        var hIn = GCHandle.Alloc(input, GCHandleType.Pinned);
        var hEnt = GCHandle.Alloc(Entropy, GCHandleType.Pinned);
        try
        {
            inBlob.cbData = input.Length; inBlob.pbData = hIn.AddrOfPinnedObject();
            entBlob.cbData = Entropy.Length; entBlob.pbData = hEnt.AddrOfPinnedObject();
            var ok = encrypt
                ? CryptProtectData(ref inBlob, "Fluo VNDB token", ref entBlob, IntPtr.Zero, IntPtr.Zero, CRYPTPROTECT_UI_FORBIDDEN, ref outBlob)
                : CryptUnprotectData(ref inBlob, IntPtr.Zero, ref entBlob, IntPtr.Zero, IntPtr.Zero, CRYPTPROTECT_UI_FORBIDDEN, ref outBlob);
            if (!ok) throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());
            var result = new byte[outBlob.cbData];
            Marshal.Copy(outBlob.pbData, result, 0, outBlob.cbData);
            return result;
        }
        finally
        {
            hIn.Free(); hEnt.Free();
            if (outBlob.pbData != IntPtr.Zero) LocalFree(outBlob.pbData);
        }
    }
}
