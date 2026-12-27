using System.Text.Json;
using Fluo.Core.Models;
using Fluo.Core.Settings;
using Microsoft.Data.Sqlite;

namespace Fluo.Core.Data;

public sealed partial class Database
{
    // ======================= VNDB meta cache =======================
    private static Dictionary<string, VnMetadata> GetAllMeta(SqliteConnection c)
    {
        var dict = new Dictionary<string, VnMetadata>(StringComparer.OrdinalIgnoreCase);
        using var cmd = c.CreateCommand();
        cmd.CommandText = "SELECT vndb_id, json FROM vn_meta";
        using var r = cmd.ExecuteReader();
        while (r.Read())
        {
            try
            {
                var m = JsonSerializer.Deserialize<VnMetadata>(r.GetString(1), SettingsService.Json);
                if (m != null) dict[r.GetString(0)] = m;
            }
            catch (Exception ex) { Log.Warn($"Повреждённый кэш VNDB {r.GetString(0)}: {ex.Message}"); }
        }
        return dict;
    }

    public VnMetadata? GetMeta(string vndbId)
    {
        using var c = Open();
        var json = Scalar(c, "SELECT json FROM vn_meta WHERE vndb_id=$id", ("$id", vndbId)) as string;
        if (json == null) return null;
        try { return JsonSerializer.Deserialize<VnMetadata>(json, SettingsService.Json); } catch { return null; }
    }

    public void SaveMeta(VnMetadata m)
    {
        using var c = Open();
        Exec(c, "INSERT INTO vn_meta(vndb_id, json, fetched_utc) VALUES($id,$j,$f) ON CONFLICT(vndb_id) DO UPDATE SET json=$j, fetched_utc=$f",
            null, ("$id", m.VndbId), ("$j", JsonSerializer.Serialize(m, SettingsService.Json)), ("$f", Iso(m.FetchedUtc)));
    }

    // ======================= Sessions =======================
    public long StartSession(long gameId, string? exe)
    {
        using var c = Open();
        using var cmd = c.CreateCommand();
        var now = Iso(DateTime.UtcNow);
        cmd.CommandText = @"INSERT INTO sessions(game_id, start_utc, duration_seconds, last_heartbeat_utc, state, exe_path)
                            VALUES($g,$s,0,$s,0,$e); SELECT last_insert_rowid();";
        cmd.Parameters.AddWithValue("$g", gameId);
        cmd.Parameters.AddWithValue("$s", now);
        cmd.Parameters.AddWithValue("$e", (object?)exe ?? DBNull.Value);
        var id = Convert.ToInt64(cmd.ExecuteScalar());
        Exec(c, "UPDATE games SET last_played_utc=$s WHERE id=$g", null, ("$s", now), ("$g", gameId));
        return id;
    }

    /// <summary>Периодическое сохранение длительности текущей сессии (защита от потери времени при сбое).</summary>
    public void HeartbeatSession(long sessionId, long durationSeconds, long charsRead = 0, long linesRead = 0)
    {
        using var c = Open();
        Exec(c, "UPDATE sessions SET duration_seconds=$d, chars_read=$ch, lines_read=$ln, last_heartbeat_utc=$h WHERE id=$id AND state=0",
            null, ("$d", durationSeconds), ("$ch", charsRead), ("$ln", linesRead), ("$h", Iso(DateTime.UtcNow)), ("$id", sessionId));
    }

    public void EndSession(long sessionId, long durationSeconds, SessionState state = SessionState.Completed, long charsRead = 0, long linesRead = 0)
    {
        using var c = Open();
        Exec(c, "UPDATE sessions SET duration_seconds=$d, chars_read=$ch, lines_read=$ln, end_utc=$e, last_heartbeat_utc=$e, state=$st WHERE id=$id",
            null, ("$d", durationSeconds), ("$ch", charsRead), ("$ln", linesRead), ("$e", Iso(DateTime.UtcNow)), ("$st", (int)state), ("$id", sessionId));
    }

    public void DeleteSession(long sessionId)
    {
        using var c = Open();
        Exec(c, "DELETE FROM sessions WHERE id=$id", null, ("$id", sessionId));
    }

    private static PlaySession ReadSession(SqliteDataReader r) => new()
    {
        Id = r.GetInt64(0), GameId = r.GetInt64(1), StartUtc = ParseDate(r.GetString(2)), EndUtc = ParseDateN(Str(r, 3)),
        DurationSeconds = r.GetInt64(4), LastHeartbeatUtc = ParseDate(r.GetString(5)), State = (SessionState)r.GetInt64(6), ExePath = Str(r, 7),
        CharsRead = r.GetInt64(8), LinesRead = r.GetInt64(9),
    };

    private const string SessionCols = "id, game_id, start_utc, end_utc, duration_seconds, last_heartbeat_utc, state, exe_path, chars_read, lines_read";

    public List<PlaySession> GetSessions(long gameId)
    {
        using var c = Open();
        using var cmd = c.CreateCommand();
        cmd.CommandText = $"SELECT {SessionCols} FROM sessions WHERE game_id=$g ORDER BY start_utc DESC";
        cmd.Parameters.AddWithValue("$g", gameId);
        using var r = cmd.ExecuteReader();
        var l = new List<PlaySession>();
        while (r.Read()) l.Add(ReadSession(r));
        return l;
    }

    public List<PlaySession> GetAllSessions()
    {
        using var c = Open();
        using var cmd = c.CreateCommand();
        cmd.CommandText = $"SELECT {SessionCols} FROM sessions";
        using var r = cmd.ExecuteReader();
        var l = new List<PlaySession>();
        while (r.Read()) l.Add(ReadSession(r));
        return l;
    }

    public List<PlaySession> GetUnfinishedSessions()
    {
        using var c = Open();
        using var cmd = c.CreateCommand();
        cmd.CommandText = $"SELECT {SessionCols} FROM sessions WHERE state=0";
        using var r = cmd.ExecuteReader();
        var l = new List<PlaySession>();
        while (r.Read()) l.Add(ReadSession(r));
        return l;
    }

    // ======================= Screenshots =======================
    public long AddScreenshot(Screenshot s)
    {
        using var c = Open();
        using var cmd = c.CreateCommand();
        cmd.CommandText = @"INSERT INTO screenshots(game_id, file_path, created_utc, added_utc, width, height, file_size, source, note)
                            VALUES($g,$p,$c,$a,$w,$h,$s,$src,$n); SELECT last_insert_rowid();";
        cmd.Parameters.AddWithValue("$g", s.GameId);
        cmd.Parameters.AddWithValue("$p", s.FilePath);
        cmd.Parameters.AddWithValue("$c", Iso(s.CreatedUtc));
        cmd.Parameters.AddWithValue("$a", Iso(s.AddedUtc));
        cmd.Parameters.AddWithValue("$w", s.Width);
        cmd.Parameters.AddWithValue("$h", s.Height);
        cmd.Parameters.AddWithValue("$s", s.FileSize);
        cmd.Parameters.AddWithValue("$src", s.Source);
        cmd.Parameters.AddWithValue("$n", (object?)s.Note ?? DBNull.Value);
        s.Id = Convert.ToInt64(cmd.ExecuteScalar());
        return s.Id;
    }

    public List<Screenshot> GetScreenshots(long gameId)
    {
        using var c = Open();
        using var cmd = c.CreateCommand();
        cmd.CommandText = "SELECT id, game_id, file_path, created_utc, added_utc, width, height, file_size, source, note FROM screenshots WHERE game_id=$g ORDER BY added_utc DESC";
        cmd.Parameters.AddWithValue("$g", gameId);
        using var r = cmd.ExecuteReader();
        var l = new List<Screenshot>();
        while (r.Read())
            l.Add(new Screenshot
            {
                Id = r.GetInt64(0), GameId = r.GetInt64(1), FilePath = r.GetString(2), CreatedUtc = ParseDate(r.GetString(3)),
                AddedUtc = ParseDate(r.GetString(4)), Width = (int)r.GetInt64(5), Height = (int)r.GetInt64(6), FileSize = r.GetInt64(7),
                Source = Str(r, 8) ?? "manual", Note = Str(r, 9),
            });
        return l;
    }

    public Dictionary<long, int> GetScreenshotCounts()
    {
        using var c = Open();
        using var cmd = c.CreateCommand();
        cmd.CommandText = "SELECT game_id, COUNT(*) FROM screenshots GROUP BY game_id";
        using var r = cmd.ExecuteReader();
        var d = new Dictionary<long, int>();
        while (r.Read()) d[r.GetInt64(0)] = (int)r.GetInt64(1);
        return d;
    }

    public void DeleteScreenshot(long id)
    {
        using var c = Open();
        Exec(c, "DELETE FROM screenshots WHERE id=$id", null, ("$id", id));
    }

    // ======================= Collections =======================
    public List<Collection> GetCollections()
    {
        using var c = Open();
        var list = new List<Collection>();
        using (var cmd = c.CreateCommand())
        {
            cmd.CommandText = "SELECT id, name, sort_order FROM collections ORDER BY sort_order, name";
            using var r = cmd.ExecuteReader();
            while (r.Read()) list.Add(new Collection { Id = r.GetInt64(0), Name = r.GetString(1), SortOrder = (int)r.GetInt64(2) });
        }
        var byId = list.ToDictionary(x => x.Id);
        using (var cmd = c.CreateCommand())
        {
            cmd.CommandText = "SELECT collection_id, game_id FROM collection_games";
            using var r = cmd.ExecuteReader();
            while (r.Read())
                if (byId.TryGetValue(r.GetInt64(0), out var col)) col.GameIds.Add(r.GetInt64(1));
        }
        return list;
    }

    public long CreateCollection(string name)
    {
        using var c = Open();
        var order = Convert.ToInt32(Scalar(c, "SELECT COALESCE(MAX(sort_order),0)+1 FROM collections"));
        using var cmd = c.CreateCommand();
        cmd.CommandText = "INSERT INTO collections(name, sort_order, created_utc) VALUES($n,$o,$c); SELECT last_insert_rowid();";
        cmd.Parameters.AddWithValue("$n", name);
        cmd.Parameters.AddWithValue("$o", order);
        cmd.Parameters.AddWithValue("$c", Iso(DateTime.UtcNow));
        return Convert.ToInt64(cmd.ExecuteScalar());
    }

    public void RenameCollection(long id, string name)
    {
        using var c = Open();
        Exec(c, "UPDATE collections SET name=$n WHERE id=$id", null, ("$n", name), ("$id", id));
    }

    public void DeleteCollection(long id)
    {
        using var c = Open();
        Exec(c, "DELETE FROM collections WHERE id=$id", null, ("$id", id));
    }

    public void SetInCollection(long collectionId, long gameId, bool inCollection)
    {
        using var c = Open();
        if (inCollection)
            Exec(c, "INSERT OR IGNORE INTO collection_games(collection_id, game_id) VALUES($c,$g)", null, ("$c", collectionId), ("$g", gameId));
        else
            Exec(c, "DELETE FROM collection_games WHERE collection_id=$c AND game_id=$g", null, ("$c", collectionId), ("$g", gameId));
    }

    // ======================= Upscale profiles =======================
    public List<UpscaleProfile> GetProfiles()
    {
        using var c = Open();
        using var cmd = c.CreateCommand();
        cmd.CommandText = "SELECT id, name, game_id, is_builtin, json FROM upscale_profiles ORDER BY is_builtin DESC, game_id IS NOT NULL, name";
        using var r = cmd.ExecuteReader();
        var l = new List<UpscaleProfile>();
        while (r.Read())
        {
            UpscaleSettings s;
            try { s = JsonSerializer.Deserialize<UpscaleSettings>(r.GetString(4), SettingsService.Json) ?? new(); }
            catch { s = new(); }
            l.Add(new UpscaleProfile { Id = r.GetInt64(0), Name = r.GetString(1), GameId = LongN(r, 2), IsBuiltin = r.GetInt64(3) != 0, Settings = s });
        }
        return l;
    }

    public long SaveProfile(UpscaleProfile p)
    {
        using var c = Open();
        var json = JsonSerializer.Serialize(p.Settings, SettingsService.Json);
        if (p.Id == 0)
        {
            using var cmd = c.CreateCommand();
            cmd.CommandText = "INSERT INTO upscale_profiles(name, game_id, is_builtin, json) VALUES($n,$g,$b,$j); SELECT last_insert_rowid();";
            cmd.Parameters.AddWithValue("$n", p.Name);
            cmd.Parameters.AddWithValue("$g", (object?)p.GameId ?? DBNull.Value);
            cmd.Parameters.AddWithValue("$b", p.IsBuiltin ? 1 : 0);
            cmd.Parameters.AddWithValue("$j", json);
            p.Id = Convert.ToInt64(cmd.ExecuteScalar());
        }
        else
        {
            Exec(c, "UPDATE upscale_profiles SET name=$n, game_id=$g, json=$j WHERE id=$id", null,
                ("$n", p.Name), ("$g", p.GameId), ("$j", json), ("$id", p.Id));
        }
        return p.Id;
    }

    public void DeleteProfile(long id)
    {
        using var c = Open();
        using var tx = c.BeginTransaction();
        Exec(c, "UPDATE games SET upscale_profile_id=NULL WHERE upscale_profile_id=$id", tx, ("$id", id));
        Exec(c, "DELETE FROM upscale_profiles WHERE id=$id AND is_builtin=0", tx, ("$id", id));
        tx.Commit();
    }

    private static void SeedBuiltinProfiles(SqliteConnection c)
    {
        if (Convert.ToInt64(Scalar(c, "SELECT COUNT(*) FROM upscale_profiles WHERE is_builtin=1")) > 0) return;
        var seeds = new (string name, UpscaleSettings s)[]
        {
            ("FSR — универсальный", new UpscaleSettings { Algorithm = "fsr", Sharpness = 0.3 }),
            ("Anime4K — аниме-графика", new UpscaleSettings { Algorithm = "anime4k_m" }),
            ("Lanczos — обычное увеличение", new UpscaleSettings { Algorithm = "lanczos" }),
        };
        foreach (var (name, s) in seeds)
            Exec(c, "INSERT INTO upscale_profiles(name, game_id, is_builtin, json) VALUES($n,NULL,1,$j)", null,
                ("$n", name), ("$j", JsonSerializer.Serialize(s, SettingsService.Json)));
    }
}
