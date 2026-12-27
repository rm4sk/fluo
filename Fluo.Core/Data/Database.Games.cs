using System.Text.Json;
using Fluo.Core.Models;
using Microsoft.Data.Sqlite;

namespace Fluo.Core.Data;

public sealed partial class Database
{
    private const string GameColumns = @"id, title, folder_path, exe_path, working_dir, launch_args, run_as_admin, engine, fingerprint, exe_size,
        vndb_id, identify_state, meta_updated_utc, status, favorite, hidden, user_rating, user_review, notes,
        date_added_utc, last_played_utc, total_seconds, last_session_seconds, is_missing, cover_path, banner_path,
        custom_cover, custom_banner, upscale_profile_id, custom_genres, wrapper_path, wrapper_args, extra_process_names, vndb_notes, locale_method, locale, steam_app_id, launch_via_steam, release_info, translator, total_chars_read, last_session_chars";

    private static Game ReadGame(SqliteDataReader r)
    {
        var g = new Game
        {
            Id = r.GetInt64(0),
            Title = r.GetString(1),
            FolderPath = r.GetString(2),
            ExePath = Str(r, 3),
            WorkingDir = Str(r, 4),
            LaunchArgs = Str(r, 5),
            RunAsAdmin = r.GetInt64(6) != 0,
            Engine = Str(r, 7),
            Fingerprint = Str(r, 8),
            ExeSize = r.GetInt64(9),
            VndbId = Str(r, 10),
            IdentifyState = (IdentifyState)r.GetInt64(11),
            MetaUpdatedUtc = ParseDateN(Str(r, 12)),
            Status = (GameStatus)r.GetInt64(13),
            Favorite = r.GetInt64(14) != 0,
            Hidden = r.GetInt64(15) != 0,
            UserRating = r.IsDBNull(16) ? null : Game.NormalizeRating(r.GetDouble(16)),
            UserReview = Str(r, 17),
            Notes = Str(r, 18),
            DateAddedUtc = ParseDate(Str(r, 19)),
            LastPlayedUtc = ParseDateN(Str(r, 20)),
            TotalSeconds = r.GetInt64(21),
            LastSessionSeconds = r.GetInt64(22),
            IsMissing = r.GetInt64(23) != 0,
            CoverPath = Str(r, 24),
            BannerPath = Str(r, 25),
            CustomCover = r.GetInt64(26) != 0,
            CustomBanner = r.GetInt64(27) != 0,
            UpscaleProfileId = LongN(r, 28),
            WrapperPath = Str(r, 30),
            WrapperArgs = Str(r, 31),
            ExtraProcessNames = Str(r, 32),
            VndbNotes = Str(r, 33),
            LocaleMethod = Enum.IsDefined(typeof(Fluo.Core.Launch.LocaleMethod), (int)r.GetInt64(34)) ? (Fluo.Core.Launch.LocaleMethod)r.GetInt64(34) : Fluo.Core.Launch.LocaleMethod.Off,
            Locale = Str(r, 35),
            SteamAppId = r.IsDBNull(36) ? null : (int)r.GetInt64(36),
            LaunchViaSteam = r.GetInt64(37) != 0,
            TranslatorManual = Str(r, 39),
            TotalCharsRead = r.GetInt64(40),
            LastSessionChars = r.GetInt64(41),
        };
        if (Str(r, 38) is { Length: > 0 } rel)
        {
            try { g.Release = JsonSerializer.Deserialize<ReleaseInfo>(rel); } catch { }
        }
        var cg = Str(r, 29);
        if (!string.IsNullOrEmpty(cg))
        {
            try { g.CustomGenres = JsonSerializer.Deserialize<List<string>>(cg) ?? new(); } catch { }
        }
        return g;
    }

    public List<Game> GetAllGames()
    {
        using var c = Open();
        var meta = GetAllMeta(c);
        using var cmd = c.CreateCommand();
        cmd.CommandText = $"SELECT {GameColumns} FROM games";
        using var r = cmd.ExecuteReader();
        var list = new List<Game>();
        while (r.Read())
        {
            var g = ReadGame(r);
            if (g.VndbId != null && meta.TryGetValue(g.VndbId, out var m)) g.Meta = m;
            list.Add(g);
        }
        return list;
    }

    public Game? GetGame(long id)
    {
        using var c = Open();
        using var cmd = c.CreateCommand();
        cmd.CommandText = $"SELECT {GameColumns} FROM games WHERE id=$id";
        cmd.Parameters.AddWithValue("$id", id);
        using var r = cmd.ExecuteReader();
        if (!r.Read()) return null;
        var g = ReadGame(r);
        if (g.VndbId != null) g.Meta = GetMeta(g.VndbId);
        return g;
    }

    public bool FolderExistsInLibrary(string folder)
    {
        using var c = Open();
        return Scalar(c, "SELECT 1 FROM games WHERE folder_key=$k", ("$k", FolderKey(folder))) != null;
    }

    public long InsertGame(Game g)
    {
        using var c = Open();
        using var cmd = c.CreateCommand();
        cmd.CommandText = @"INSERT INTO games(title, folder_path, folder_key, exe_path, working_dir, launch_args, run_as_admin, engine, fingerprint, exe_size,
            vndb_id, identify_state, status, favorite, hidden, date_added_utc, total_seconds, is_missing, custom_genres, steam_app_id, launch_via_steam)
            VALUES($title,$folder,$key,$exe,$wd,$args,$admin,$engine,$fp,$size,$vndb,$ids,$status,$fav,0,$added,0,0,$cg,$steam,$viasteam);
            SELECT last_insert_rowid();";
        cmd.Parameters.AddWithValue("$title", g.Title);
        cmd.Parameters.AddWithValue("$folder", g.FolderPath);
        cmd.Parameters.AddWithValue("$key", FolderKey(g.FolderPath));
        cmd.Parameters.AddWithValue("$exe", (object?)g.ExePath ?? DBNull.Value);
        cmd.Parameters.AddWithValue("$wd", (object?)g.WorkingDir ?? DBNull.Value);
        cmd.Parameters.AddWithValue("$args", (object?)g.LaunchArgs ?? DBNull.Value);
        cmd.Parameters.AddWithValue("$admin", g.RunAsAdmin ? 1 : 0);
        cmd.Parameters.AddWithValue("$engine", (object?)g.Engine ?? DBNull.Value);
        cmd.Parameters.AddWithValue("$fp", (object?)g.Fingerprint ?? DBNull.Value);
        cmd.Parameters.AddWithValue("$size", g.ExeSize);
        cmd.Parameters.AddWithValue("$vndb", (object?)g.VndbId ?? DBNull.Value);
        cmd.Parameters.AddWithValue("$ids", (int)g.IdentifyState);
        cmd.Parameters.AddWithValue("$status", (int)g.Status);
        cmd.Parameters.AddWithValue("$fav", g.Favorite ? 1 : 0);
        cmd.Parameters.AddWithValue("$added", Iso(g.DateAddedUtc == default ? DateTime.UtcNow : g.DateAddedUtc));
        cmd.Parameters.AddWithValue("$cg", JsonSerializer.Serialize(g.CustomGenres));
        cmd.Parameters.AddWithValue("$steam", (object?)g.SteamAppId ?? DBNull.Value);
        cmd.Parameters.AddWithValue("$viasteam", g.LaunchViaSteam ? 1 : 0);
        g.Id = Convert.ToInt64(cmd.ExecuteScalar());
        return g.Id;
    }

    /// <summary>Полное обновление пользовательских и технических полей игры (кроме времени игры — оно считается по сессиям).</summary>
    public void UpdateGame(Game g)
    {
        using var c = Open();
        using var cmd = c.CreateCommand();
        cmd.CommandText = @"UPDATE games SET title=$title, folder_path=$folder, folder_key=$key, exe_path=$exe, working_dir=$wd, launch_args=$args,
            run_as_admin=$admin, engine=$engine, fingerprint=$fp, exe_size=$size, vndb_id=$vndb, identify_state=$ids, meta_updated_utc=$mu,
            status=$status, favorite=$fav, hidden=$hidden, user_rating=$ur, user_review=$rev, notes=$notes, last_played_utc=$lp,
            is_missing=$miss, cover_path=$cover, banner_path=$banner, custom_cover=$cc, custom_banner=$cb, upscale_profile_id=$prof,
            custom_genres=$cg, wrapper_path=$wp, wrapper_args=$wa, extra_process_names=$epn, vndb_notes=$vnotes, locale_method=$locale, locale=$loc,
            steam_app_id=$steam, launch_via_steam=$viasteam, release_info=$rel, translator=$tr
            WHERE id=$id";
        cmd.Parameters.AddWithValue("$rel", g.Release == null ? DBNull.Value : JsonSerializer.Serialize(g.Release));
        cmd.Parameters.AddWithValue("$tr", string.IsNullOrWhiteSpace(g.TranslatorManual) ? DBNull.Value : g.TranslatorManual.Trim());
        cmd.Parameters.AddWithValue("$vnotes", (object?)g.VndbNotes ?? DBNull.Value);
        cmd.Parameters.AddWithValue("$id", g.Id);
        cmd.Parameters.AddWithValue("$title", g.Title);
        cmd.Parameters.AddWithValue("$folder", g.FolderPath);
        cmd.Parameters.AddWithValue("$key", FolderKey(g.FolderPath));
        cmd.Parameters.AddWithValue("$exe", (object?)g.ExePath ?? DBNull.Value);
        cmd.Parameters.AddWithValue("$wd", (object?)g.WorkingDir ?? DBNull.Value);
        cmd.Parameters.AddWithValue("$args", (object?)g.LaunchArgs ?? DBNull.Value);
        cmd.Parameters.AddWithValue("$admin", g.RunAsAdmin ? 1 : 0);
        cmd.Parameters.AddWithValue("$engine", (object?)g.Engine ?? DBNull.Value);
        cmd.Parameters.AddWithValue("$fp", (object?)g.Fingerprint ?? DBNull.Value);
        cmd.Parameters.AddWithValue("$size", g.ExeSize);
        cmd.Parameters.AddWithValue("$vndb", (object?)g.VndbId ?? DBNull.Value);
        cmd.Parameters.AddWithValue("$ids", (int)g.IdentifyState);
        cmd.Parameters.AddWithValue("$mu", (object?)Iso(g.MetaUpdatedUtc) ?? DBNull.Value);
        cmd.Parameters.AddWithValue("$status", (int)g.Status);
        cmd.Parameters.AddWithValue("$fav", g.Favorite ? 1 : 0);
        cmd.Parameters.AddWithValue("$hidden", g.Hidden ? 1 : 0);
        cmd.Parameters.AddWithValue("$ur", (object?)g.UserRating ?? DBNull.Value);
        cmd.Parameters.AddWithValue("$rev", (object?)g.UserReview ?? DBNull.Value);
        cmd.Parameters.AddWithValue("$notes", (object?)g.Notes ?? DBNull.Value);
        cmd.Parameters.AddWithValue("$lp", (object?)Iso(g.LastPlayedUtc) ?? DBNull.Value);
        cmd.Parameters.AddWithValue("$miss", g.IsMissing ? 1 : 0);
        cmd.Parameters.AddWithValue("$cover", (object?)g.CoverPath ?? DBNull.Value);
        cmd.Parameters.AddWithValue("$banner", (object?)g.BannerPath ?? DBNull.Value);
        cmd.Parameters.AddWithValue("$cc", g.CustomCover ? 1 : 0);
        cmd.Parameters.AddWithValue("$cb", g.CustomBanner ? 1 : 0);
        cmd.Parameters.AddWithValue("$prof", (object?)g.UpscaleProfileId ?? DBNull.Value);
        cmd.Parameters.AddWithValue("$cg", JsonSerializer.Serialize(g.CustomGenres));
        cmd.Parameters.AddWithValue("$wp", (object?)g.WrapperPath ?? DBNull.Value);
        cmd.Parameters.AddWithValue("$wa", (object?)g.WrapperArgs ?? DBNull.Value);
        cmd.Parameters.AddWithValue("$epn", (object?)g.ExtraProcessNames ?? DBNull.Value);
        cmd.Parameters.AddWithValue("$locale", (int)g.LocaleMethod);
        cmd.Parameters.AddWithValue("$loc", (object?)g.Locale ?? DBNull.Value);
        cmd.Parameters.AddWithValue("$steam", (object?)g.SteamAppId ?? DBNull.Value);
        cmd.Parameters.AddWithValue("$viasteam", g.LaunchViaSteam ? 1 : 0);
        cmd.ExecuteNonQuery();
        try { GameSaved?.Invoke(g); } catch (Exception ex) { Log.Warn("GameSaved: " + ex.Message); }
    }

    /// <summary>Удаляет только запись из библиотеки (и связанные данные лаунчера). Игровые файлы не затрагиваются.</summary>
    public void DeleteGame(long id)
    {
        using var c = Open();
        using var tx = c.BeginTransaction();
        Exec(c, "DELETE FROM upscale_profiles WHERE game_id=$id", tx, ("$id", id));
        Exec(c, "DELETE FROM games WHERE id=$id", tx, ("$id", id));
        tx.Commit();
    }

    /// <summary>Пересчитывает суммарное время и прочитанные символы по сессиям (единственный источник истины — таблица sessions).</summary>
    public (long total, long last, DateTime? lastPlayed, long totalChars, long lastChars) RecalculatePlaytime(long gameId)
    {
        using var c = Open();
        using var tx = c.BeginTransaction();
        Exec(c, @"UPDATE games SET
                total_seconds = COALESCE((SELECT SUM(duration_seconds) FROM sessions WHERE game_id=$id), 0),
                last_session_seconds = COALESCE((SELECT duration_seconds FROM sessions WHERE game_id=$id ORDER BY start_utc DESC LIMIT 1), 0),
                last_played_utc = (SELECT MAX(start_utc) FROM sessions WHERE game_id=$id),
                total_chars_read = COALESCE((SELECT SUM(chars_read) FROM sessions WHERE game_id=$id), 0),
                last_session_chars = COALESCE((SELECT chars_read FROM sessions WHERE game_id=$id ORDER BY start_utc DESC LIMIT 1), 0)
              WHERE id=$id", tx, ("$id", gameId));
        tx.Commit();
        using var cmd = c.CreateCommand();
        cmd.CommandText = "SELECT total_seconds, last_session_seconds, last_played_utc, total_chars_read, last_session_chars FROM games WHERE id=$id";
        cmd.Parameters.AddWithValue("$id", gameId);
        using var r = cmd.ExecuteReader();
        if (!r.Read()) return (0, 0, null, 0, 0);
        return (r.GetInt64(0), r.GetInt64(1), ParseDateN(Str(r, 2)), r.GetInt64(3), r.GetInt64(4));
    }

    /// <summary>Массовая замена префикса пути (перенос библиотеки на другой диск/ПК).</summary>
    public int ReplacePathPrefix(string oldPrefix, string newPrefix)
    {
        var games = GetAllGames();
        int n = 0;
        var op = oldPrefix.TrimEnd('\\');
        var np = newPrefix.TrimEnd('\\');
        foreach (var g in games)
        {
            if (!g.FolderPath.StartsWith(op, StringComparison.OrdinalIgnoreCase)) continue;
            var rest = g.FolderPath[op.Length..];
            if (rest.Length > 0 && rest[0] != '\\') continue;
            g.FolderPath = np + rest;
            if (g.ExePath != null && Path.IsPathRooted(g.ExePath) && g.ExePath.StartsWith(op + "\\", StringComparison.OrdinalIgnoreCase))
                g.ExePath = np + g.ExePath[op.Length..];
            if (g.WorkingDir != null && Path.IsPathRooted(g.WorkingDir) && g.WorkingDir.StartsWith(op + "\\", StringComparison.OrdinalIgnoreCase))
                g.WorkingDir = np + g.WorkingDir[op.Length..];
            g.IsMissing = !Directory.Exists(g.FolderPath);
            try { UpdateGame(g); n++; } catch (SqliteException ex) { Log.Warn($"Замена пути для {g.Title}: {ex.Message}"); }
        }
        return n;
    }
}

