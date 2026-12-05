using Microsoft.Data.Sqlite;

namespace Fluo.Core.Data;

/// <summary>Состояние синхронизации одного поля записи личного списка VNDB.</summary>
public sealed class SyncFieldState
{
    public long GameId { get; set; }
    public string Field { get; set; } = "";
    public string VndbId { get; set; } = "";
    /// <summary>Последнее известное локальное значение (в кодировке синхронизации).</summary>
    public string? LocalValue { get; set; }
    /// <summary>Последнее подтверждённое серверное значение.</summary>
    public string? ServerValue { get; set; }
    public bool ServerKnown { get; set; }
    public DateTime? LocalModifiedUtc { get; set; }
    public DateTime? SyncedUtc { get; set; }
    /// <summary>Есть изменения, ожидающие отправки.</summary>
    public bool Pending { get; set; }
    /// <summary>Значение на VNDB, отличающееся от последнего подтверждённого (изменено на сайте).</summary>
    public string? ConflictValue { get; set; }
    /// <summary>null — нет; "incoming" — изменено только на VNDB; "conflict" — изменено и локально, и на VNDB.</summary>
    public string? ConflictKind { get; set; }
    public string? LastError { get; set; }
    public int Attempts { get; set; }

    public SyncFieldState Clone() => (SyncFieldState)MemberwiseClone();
}

public sealed class SyncLogEntry
{
    public long Id { get; set; }
    public DateTime TimeUtc { get; set; }
    public long? GameId { get; set; }
    public string? VndbId { get; set; }
    public string Operation { get; set; } = "";
    public string? Fields { get; set; }
    public string Result { get; set; } = "";
    public string? Message { get; set; }
}

public sealed partial class Database
{
    public List<SyncFieldState> GetSyncStates()
    {
        using var c = Open();
        using var cmd = c.CreateCommand();
        cmd.CommandText = @"SELECT game_id, field, vndb_id, local_value, server_value, server_known, local_modified_utc, synced_utc,
                                   pending, conflict_value, conflict_kind, last_error, attempts FROM vndb_sync_state";
        using var r = cmd.ExecuteReader();
        var list = new List<SyncFieldState>();
        while (r.Read())
        {
            list.Add(new SyncFieldState
            {
                GameId = r.GetInt64(0),
                Field = r.GetString(1),
                VndbId = r.GetString(2),
                LocalValue = Str(r, 3),
                ServerValue = Str(r, 4),
                ServerKnown = r.GetInt64(5) != 0,
                LocalModifiedUtc = ParseDateN(Str(r, 6)),
                SyncedUtc = ParseDateN(Str(r, 7)),
                Pending = r.GetInt64(8) != 0,
                ConflictValue = Str(r, 9),
                ConflictKind = Str(r, 10),
                LastError = Str(r, 11),
                Attempts = (int)r.GetInt64(12),
            });
        }
        return list;
    }

    public void SaveSyncState(SyncFieldState s)
    {
        using var c = Open();
        Exec(c, @"INSERT INTO vndb_sync_state(game_id, field, vndb_id, local_value, server_value, server_known, local_modified_utc, synced_utc,
                                              pending, conflict_value, conflict_kind, last_error, attempts)
                  VALUES($g,$f,$v,$lv,$sv,$sk,$lm,$su,$p,$cv,$ck,$le,$a)
                  ON CONFLICT(game_id, field) DO UPDATE SET vndb_id=$v, local_value=$lv, server_value=$sv, server_known=$sk,
                      local_modified_utc=$lm, synced_utc=$su, pending=$p, conflict_value=$cv, conflict_kind=$ck, last_error=$le, attempts=$a",
            null,
            ("$g", s.GameId), ("$f", s.Field), ("$v", s.VndbId), ("$lv", s.LocalValue), ("$sv", s.ServerValue), ("$sk", s.ServerKnown ? 1 : 0),
            ("$lm", Iso(s.LocalModifiedUtc)), ("$su", Iso(s.SyncedUtc)), ("$p", s.Pending ? 1 : 0), ("$cv", s.ConflictValue),
            ("$ck", s.ConflictKind), ("$le", s.LastError), ("$a", s.Attempts));
    }

    public void DeleteSyncStates(long? gameId = null)
    {
        using var c = Open();
        if (gameId == null) Exec(c, "DELETE FROM vndb_sync_state");
        else Exec(c, "DELETE FROM vndb_sync_state WHERE game_id=$g", null, ("$g", gameId.Value));
    }

    public void AddSyncLog(SyncLogEntry e)
    {
        try
        {
            using var c = Open();
            Exec(c, "INSERT INTO vndb_sync_log(time_utc, game_id, vndb_id, operation, fields, result, message) VALUES($t,$g,$v,$o,$f,$r,$m)", null,
                ("$t", Iso(e.TimeUtc == default ? DateTime.UtcNow : e.TimeUtc)), ("$g", e.GameId), ("$v", e.VndbId), ("$o", e.Operation),
                ("$f", e.Fields), ("$r", e.Result), ("$m", e.Message));
            // Журнал ограничен последними 2000 записями
            Exec(c, "DELETE FROM vndb_sync_log WHERE id <= (SELECT id FROM vndb_sync_log ORDER BY id DESC LIMIT 1 OFFSET 2000)");
        }
        catch (SqliteException ex) { Log.Warn("Журнал синхронизации: " + ex.Message); }
    }

    public List<SyncLogEntry> GetSyncLog(int limit)
    {
        using var c = Open();
        using var cmd = c.CreateCommand();
        cmd.CommandText = "SELECT id, time_utc, game_id, vndb_id, operation, fields, result, message FROM vndb_sync_log ORDER BY id DESC LIMIT $n";
        cmd.Parameters.AddWithValue("$n", limit);
        using var r = cmd.ExecuteReader();
        var list = new List<SyncLogEntry>();
        while (r.Read())
            list.Add(new SyncLogEntry
            {
                Id = r.GetInt64(0), TimeUtc = ParseDate(Str(r, 1)), GameId = LongN(r, 2), VndbId = Str(r, 3),
                Operation = r.GetString(4), Fields = Str(r, 5), Result = r.GetString(6), Message = Str(r, 7),
            });
        return list;
    }

    public void ClearSyncLog()
    {
        using var c = Open();
        Exec(c, "DELETE FROM vndb_sync_log");
    }

    // ---------- Кэш переводов ----------
    public string? GetTranslation(string key)
    {
        using var c = Open();
        return Scalar(c, "SELECT text FROM translations WHERE key=$k", ("$k", key)) as string;
    }

    public void SaveTranslation(string key, string service, string lang, string text)
    {
        using var c = Open();
        Exec(c, "INSERT OR REPLACE INTO translations(key, service, lang, text, created_utc) VALUES($k,$s,$l,$t,$c)", null,
            ("$k", key), ("$s", service), ("$l", lang), ("$t", text), ("$c", Iso(DateTime.UtcNow)));
    }

    public void ClearTranslations()
    {
        using var c = Open();
        Exec(c, "DELETE FROM translations");
    }

    public int CountTranslations()
    {
        using var c = Open();
        return Convert.ToInt32(Scalar(c, "SELECT COUNT(*) FROM translations"));
    }
}
