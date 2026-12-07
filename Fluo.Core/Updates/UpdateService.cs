using System.Net.Http.Headers;
using System.Text.Json;

namespace Fluo.Core.Updates;

public sealed record ReleaseAsset(string Name, string Url, long Size);

public sealed record UpdateInfo(Version Version, string Tag, string Title, string Notes, string PageUrl, DateTime? PublishedUtc, IReadOnlyList<ReleaseAsset> Assets)
{
    /// <summary>Подходящий файл для скачивания: установщик для установленной версии, zip — для portable.</summary>
    public ReleaseAsset? PickAsset(bool portable)
    {
        bool IsZip(ReleaseAsset a) => a.Name.EndsWith(".zip", StringComparison.OrdinalIgnoreCase);
        bool IsExe(ReleaseAsset a) => a.Name.EndsWith(".exe", StringComparison.OrdinalIgnoreCase);
        return portable
            ? Assets.FirstOrDefault(a => IsZip(a) && a.Name.Contains("portable", StringComparison.OrdinalIgnoreCase)) ?? Assets.FirstOrDefault(IsZip)
            : Assets.FirstOrDefault(a => IsExe(a) && a.Name.Contains("setup", StringComparison.OrdinalIgnoreCase)) ?? Assets.FirstOrDefault(IsExe);
    }
}

public enum UpdateCheckStatus { UpToDate, UpdateAvailable, NoReleases, NotConfigured, Error }

public sealed record UpdateCheckResult(UpdateCheckStatus Status, UpdateInfo? Update = null, string? Error = null);

/// <summary>Проверка новых версий через GitHub Releases (последний опубликованный релиз, без черновиков и pre-release).</summary>
public static class UpdateService
{
    /// <summary>Репозиторий с релизами Fluo в формате «владелец/имя».</summary>
    public const string GitHubRepo = "rm4sk/fluo";

    public static string RepoUrl => string.IsNullOrWhiteSpace(GitHubRepo) ? "" : "https://github.com/" + GitHubRepo;
    public static string ReleasesUrl => string.IsNullOrWhiteSpace(GitHubRepo) ? "" : RepoUrl + "/releases";

    public static Version CurrentVersion
    {
        get
        {
            var v = typeof(UpdateService).Assembly.GetName().Version ?? new Version(1, 0, 0);
            return new Version(v.Major, v.Minor, Math.Max(0, v.Build));
        }
    }

    private static readonly HttpClient Http = CreateClient();

    private static HttpClient CreateClient()
    {
        var h = new HttpClient { Timeout = TimeSpan.FromSeconds(15) };
        h.DefaultRequestHeaders.UserAgent.Add(new ProductInfoHeaderValue("Fluo", CurrentVersion.ToString(3)));
        h.DefaultRequestHeaders.Accept.Add(new MediaTypeWithQualityHeaderValue("application/vnd.github+json"));
        h.DefaultRequestHeaders.Add("X-GitHub-Api-Version", "2022-11-28");
        return h;
    }

    public static async Task<UpdateCheckResult> CheckAsync(CancellationToken ct = default)
    {
        if (string.IsNullOrWhiteSpace(GitHubRepo)) return new(UpdateCheckStatus.NotConfigured);
        try
        {
            using var resp = await Http.GetAsync($"https://api.github.com/repos/{GitHubRepo}/releases/latest", ct);
            if (resp.StatusCode == System.Net.HttpStatusCode.NotFound) return new(UpdateCheckStatus.NoReleases);
            if ((int)resp.StatusCode == 403 || (int)resp.StatusCode == 429)
                return new(UpdateCheckStatus.Error, Error: "GitHub временно ограничил количество запросов. Попробуйте позже.");
            resp.EnsureSuccessStatusCode();
            await using var stream = await resp.Content.ReadAsStreamAsync(ct);
            using var doc = await JsonDocument.ParseAsync(stream, cancellationToken: ct);
            var r = doc.RootElement;

            var tag = Str(r, "tag_name");
            var ver = ParseVersion(tag);
            if (ver == null) return new(UpdateCheckStatus.Error, Error: $"Не удалось разобрать номер версии релиза «{tag}».");

            var assets = new List<ReleaseAsset>();
            if (r.TryGetProperty("assets", out var arr) && arr.ValueKind == JsonValueKind.Array)
                foreach (var a in arr.EnumerateArray())
                    assets.Add(new ReleaseAsset(Str(a, "name"), Str(a, "browser_download_url"),
                        a.TryGetProperty("size", out var sz) && sz.TryGetInt64(out var n) ? n : 0));

            DateTime? published = r.TryGetProperty("published_at", out var p) && p.ValueKind == JsonValueKind.String && p.TryGetDateTime(out var dt)
                ? dt.ToUniversalTime() : null;
            var title = Str(r, "name");
            var info = new UpdateInfo(ver, tag, string.IsNullOrWhiteSpace(title) ? tag : title, Str(r, "body").Trim(),
                Str(r, "html_url") is { Length: > 0 } u ? u : ReleasesUrl, published, assets);

            return new(ver > CurrentVersion ? UpdateCheckStatus.UpdateAvailable : UpdateCheckStatus.UpToDate, info);
        }
        catch (OperationCanceledException) when (!ct.IsCancellationRequested)
        {
            return new(UpdateCheckStatus.Error, Error: "GitHub не ответил вовремя. Проверьте подключение к интернету.");
        }
        catch (HttpRequestException ex)
        {
            Log.Warn("Проверка обновлений: " + ex.Message);
            return new(UpdateCheckStatus.Error, Error: "Нет связи с GitHub. Проверьте подключение к интернету.");
        }
        catch (Exception ex)
        {
            Log.Error("Проверка обновлений", ex);
            return new(UpdateCheckStatus.Error, Error: ex.Message);
        }
    }

    private static readonly HttpClient DownloadHttp = CreateDownloadClient();

    private static HttpClient CreateDownloadClient()
    {
        var h = new HttpClient { Timeout = System.Threading.Timeout.InfiniteTimeSpan };
        h.DefaultRequestHeaders.UserAgent.Add(new ProductInfoHeaderValue("Fluo", CurrentVersion.ToString(3)));
        return h;
    }

    /// <summary>Скачивает файл релиза в папку назначения. Уже скачанный файл нужного размера повторно не загружается.</summary>
    public static async Task<string> DownloadAsync(ReleaseAsset asset, string destDir, IProgress<double>? progress = null, CancellationToken ct = default)
    {
        Directory.CreateDirectory(destDir);
        var path = Path.Combine(destDir, Path.GetFileName(asset.Name));
        if (File.Exists(path) && asset.Size > 0 && new FileInfo(path).Length == asset.Size) { progress?.Report(1); return path; }
        var part = path + ".part";
        using (var resp = await DownloadHttp.GetAsync(asset.Url, HttpCompletionOption.ResponseHeadersRead, ct))
        {
            resp.EnsureSuccessStatusCode();
            var total = resp.Content.Headers.ContentLength ?? asset.Size;
            await using var src = await resp.Content.ReadAsStreamAsync(ct);
            await using var dst = new FileStream(part, FileMode.Create, FileAccess.Write, FileShare.None, 1 << 16, true);
            var buf = new byte[1 << 16];
            long done = 0; int n; double last = -1;
            while (true)
            {
                using var readCts = CancellationTokenSource.CreateLinkedTokenSource(ct);
                readCts.CancelAfter(TimeSpan.FromSeconds(60));
                n = await src.ReadAsync(buf, readCts.Token);
                if (n <= 0) break;
                await dst.WriteAsync(buf.AsMemory(0, n), ct);
                done += n;
                if (total > 0)
                {
                    var f = (double)done / total;
                    if (f - last >= 0.01) { last = f; progress?.Report(f); }
                }
            }
            if (asset.Size > 0 && done != asset.Size)
                throw new IOException($"Файл скачан не полностью ({done} из {asset.Size} байт).");
        }
        File.Move(part, path, true);
        progress?.Report(1);
        return path;
    }

    /// <summary>«v1.2.3», «1.2», «Fluo-1.2.3-beta» → 1.2.3.</summary>
    public static Version? ParseVersion(string? tag)
    {
        if (string.IsNullOrWhiteSpace(tag)) return null;
        var m = System.Text.RegularExpressions.Regex.Match(tag, @"(\d+)\.(\d+)(?:\.(\d+))?");
        if (!m.Success) return null;
        return new Version(int.Parse(m.Groups[1].Value), int.Parse(m.Groups[2].Value),
            m.Groups[3].Success ? int.Parse(m.Groups[3].Value) : 0);
    }

    private static string Str(JsonElement e, string name) =>
        e.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.String ? v.GetString() ?? "" : "";
}
