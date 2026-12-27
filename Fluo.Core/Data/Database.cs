using System.Globalization;
using Microsoft.Data.Sqlite;

namespace Fluo.Core.Data;

/// <summary>
/// Локальная база SQLite. Режим WAL + foreign keys. Версионирование схемы через PRAGMA user_version:
/// миграции только добавляют изменения, поэтому база от старой версии приложения обновляется без потери данных.
/// </summary>
public sealed partial class Database
{
    private readonly string _connectionString;
    public string FilePath { get; }

    /// <summary>Текущая версия схемы. При изменении схемы добавляйте новую миграцию в Migrations.</summary>
    public const int SchemaVersion = 6;

    /// <summary>Вызывается после каждого UpdateGame (используется синхронизацией VNDB для обнаружения локальных изменений).</summary>
    public event Action<Models.Game>? GameSaved;

    public Database(string file)
    {
        FilePath = file;
        _connectionString = new SqliteConnectionStringBuilder
        {
            DataSource = file,
            Mode = SqliteOpenMode.ReadWriteCreate,
            Cache = SqliteCacheMode.Private,
            Pooling = true,
            DefaultTimeout = 30,
        }.ToString();
    }

    public SqliteConnection Open()
    {
        var c = new SqliteConnection(_connectionString);
        c.Open();
        using var cmd = c.CreateCommand();
        cmd.CommandText = "PRAGMA foreign_keys=ON; PRAGMA busy_timeout=5000;";
        cmd.ExecuteNonQuery();
        return c;
    }

    public void Initialize()
    {
        using var c = Open();
        Exec(c, "PRAGMA journal_mode=WAL;");
        Exec(c, "PRAGMA synchronous=NORMAL;");
        var version = Convert.ToInt32(Scalar(c, "PRAGMA user_version;"));
        if (version > SchemaVersion)
            throw new InvalidOperationException(
                $"База данных создана более новой версией приложения (схема {version}, поддерживается {SchemaVersion}). Обновите Fluo.");
        if (version > 0 && version < SchemaVersion)
        {
            // Перед миграцией сохраняем копию базы
            c.Close();
            SqliteConnection.ClearAllPools();
            try { File.Copy(FilePath, FilePath + $".v{version}.bak", true); } catch (Exception ex) { Log.Warn("Не удалось сделать копию БД перед миграцией: " + ex.Message); }
            c.Open();
        }
        for (int v = version + 1; v <= SchemaVersion; v++)
        {
            using var tx = c.BeginTransaction();
            foreach (var sql in Migrations[v - 1])
                Exec(c, sql, tx);
            Exec(c, $"PRAGMA user_version={v};", tx);
            tx.Commit();
            Log.Info($"БД: применена миграция до версии {v}");
        }
        SeedBuiltinProfiles(c);
    }

    private static readonly string[][] Migrations =
    {
        // v1 — исходная схема
        new[]
        {
            @"CREATE TABLE games(
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                title TEXT NOT NULL,
                folder_path TEXT NOT NULL,
                folder_key TEXT NOT NULL UNIQUE,
                exe_path TEXT, working_dir TEXT, launch_args TEXT,
                run_as_admin INTEGER NOT NULL DEFAULT 0,
                engine TEXT, fingerprint TEXT, exe_size INTEGER NOT NULL DEFAULT 0,
                vndb_id TEXT, identify_state INTEGER NOT NULL DEFAULT 0, meta_updated_utc TEXT,
                status INTEGER NOT NULL DEFAULT 0, favorite INTEGER NOT NULL DEFAULT 0, hidden INTEGER NOT NULL DEFAULT 0,
                user_rating INTEGER, user_review TEXT, notes TEXT,
                date_added_utc TEXT NOT NULL, last_played_utc TEXT,
                total_seconds INTEGER NOT NULL DEFAULT 0, last_session_seconds INTEGER NOT NULL DEFAULT 0,
                is_missing INTEGER NOT NULL DEFAULT 0,
                cover_path TEXT, banner_path TEXT,
                custom_cover INTEGER NOT NULL DEFAULT 0, custom_banner INTEGER NOT NULL DEFAULT 0,
                upscale_profile_id INTEGER, custom_genres TEXT,
                wrapper_path TEXT, wrapper_args TEXT, extra_process_names TEXT)",
            "CREATE INDEX ix_games_vndb ON games(vndb_id)",
            "CREATE INDEX ix_games_fingerprint ON games(fingerprint)",
            "CREATE TABLE vn_meta(vndb_id TEXT PRIMARY KEY, json TEXT NOT NULL, fetched_utc TEXT NOT NULL)",
            @"CREATE TABLE sessions(
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                game_id INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
                start_utc TEXT NOT NULL, end_utc TEXT,
                duration_seconds INTEGER NOT NULL DEFAULT 0,
                last_heartbeat_utc TEXT NOT NULL,
                state INTEGER NOT NULL DEFAULT 0,
                exe_path TEXT)",
            "CREATE INDEX ix_sessions_game ON sessions(game_id)",
            @"CREATE TABLE screenshots(
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                game_id INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
                file_path TEXT NOT NULL,
                created_utc TEXT NOT NULL, added_utc TEXT NOT NULL,
                width INTEGER NOT NULL DEFAULT 0, height INTEGER NOT NULL DEFAULT 0,
                file_size INTEGER NOT NULL DEFAULT 0,
                source TEXT, note TEXT)",
            "CREATE INDEX ix_screenshots_game ON screenshots(game_id)",
            "CREATE TABLE collections(id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL, sort_order INTEGER NOT NULL DEFAULT 0, created_utc TEXT)",
            @"CREATE TABLE collection_games(
                collection_id INTEGER NOT NULL REFERENCES collections(id) ON DELETE CASCADE,
                game_id INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
                PRIMARY KEY(collection_id, game_id))",
            @"CREATE TABLE upscale_profiles(
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL,
                game_id INTEGER REFERENCES games(id) ON DELETE CASCADE,
                is_builtin INTEGER NOT NULL DEFAULT 0,
                json TEXT NOT NULL)",
            "CREATE TABLE app_meta(key TEXT PRIMARY KEY, value TEXT)",
        },
        // v2 — Notes VNDB, синхронизация личного списка VNDB, кэш переводов. Оценка хранится как REAL (1.0–10.0).
        new[]
        {
            "ALTER TABLE games ADD COLUMN vndb_notes TEXT",
            @"CREATE TABLE vndb_sync_state(
                game_id INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
                field TEXT NOT NULL,
                vndb_id TEXT NOT NULL,
                local_value TEXT,
                server_value TEXT,
                server_known INTEGER NOT NULL DEFAULT 0,
                local_modified_utc TEXT,
                synced_utc TEXT,
                pending INTEGER NOT NULL DEFAULT 0,
                conflict_value TEXT,
                conflict_kind TEXT,
                last_error TEXT,
                attempts INTEGER NOT NULL DEFAULT 0,
                PRIMARY KEY(game_id, field))",
            @"CREATE TABLE vndb_sync_log(
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                time_utc TEXT NOT NULL,
                game_id INTEGER, vndb_id TEXT,
                operation TEXT NOT NULL, fields TEXT, result TEXT NOT NULL, message TEXT)",
            "CREATE INDEX ix_vndb_sync_log_time ON vndb_sync_log(time_utc)",
            "CREATE TABLE translations(key TEXT PRIMARY KEY, service TEXT NOT NULL, lang TEXT NOT NULL, text TEXT NOT NULL, created_utc TEXT NOT NULL)",
        },
        // v3 — запуск с эмуляцией локали: японской или русской (Fluo 1.4)
        new[]
        {
            "ALTER TABLE games ADD COLUMN locale_method INTEGER NOT NULL DEFAULT 0",
            "ALTER TABLE games ADD COLUMN locale TEXT",
        },
        // v4 — визуальные новеллы из Steam: AppID и запуск через клиент Steam (Fluo 1.5)
        new[]
        {
            "ALTER TABLE games ADD COLUMN steam_app_id INTEGER",
            "ALTER TABLE games ADD COLUMN launch_via_steam INTEGER NOT NULL DEFAULT 1",
        },
        // v5 — выбранный релиз VNDB и переводчик (Fluo 1.5.1)
        new[]
        {
            "ALTER TABLE games ADD COLUMN release_info TEXT",
            "ALTER TABLE games ADD COLUMN translator TEXT",
        },
        // v6 — встроенное отслеживание чтения (символы, строки, скорость чтения — аналог ExStatic)
        new[]
        {
            "ALTER TABLE sessions ADD COLUMN chars_read INTEGER NOT NULL DEFAULT 0",
            "ALTER TABLE sessions ADD COLUMN lines_read INTEGER NOT NULL DEFAULT 0",
            "ALTER TABLE games ADD COLUMN total_chars_read INTEGER NOT NULL DEFAULT 0",
            "ALTER TABLE games ADD COLUMN last_session_chars INTEGER NOT NULL DEFAULT 0",
        },
    };

    // ---------- helpers ----------
    internal static void Exec(SqliteConnection c, string sql, SqliteTransaction? tx = null, params (string, object?)[] args)
    {
        using var cmd = c.CreateCommand();
        cmd.Transaction = tx;
        cmd.CommandText = sql;
        foreach (var (n, v) in args) cmd.Parameters.AddWithValue(n, v ?? DBNull.Value);
        cmd.ExecuteNonQuery();
    }

    internal static object? Scalar(SqliteConnection c, string sql, params (string, object?)[] args)
    {
        using var cmd = c.CreateCommand();
        cmd.CommandText = sql;
        foreach (var (n, v) in args) cmd.Parameters.AddWithValue(n, v ?? DBNull.Value);
        var r = cmd.ExecuteScalar();
        return r is DBNull ? null : r;
    }

    internal static string Iso(DateTime d) => d.ToUniversalTime().ToString("o", CultureInfo.InvariantCulture);
    internal static string? Iso(DateTime? d) => d.HasValue ? Iso(d.Value) : null;

    internal static DateTime ParseDate(object? v) =>
        v is string s && DateTime.TryParse(s, CultureInfo.InvariantCulture, DateTimeStyles.RoundtripKind, out var d)
            ? d.ToUniversalTime() : DateTime.MinValue;

    internal static DateTime? ParseDateN(object? v) => v is string s && s.Length > 0 ? ParseDate(s) : null;

    internal static string? Str(SqliteDataReader r, int i) => r.IsDBNull(i) ? null : r.GetString(i);
    internal static long? LongN(SqliteDataReader r, int i) => r.IsDBNull(i) ? null : r.GetInt64(i);

    public static string FolderKey(string path)
    {
        try { path = Path.GetFullPath(path); } catch { }
        return path.TrimEnd('\\', '/').ToLowerInvariant();
    }

    /// <summary>Проверка целостности (используется и при восстановлении бэкапа).</summary>
    public static string IntegrityCheck(string file)
    {
        var cs = new SqliteConnectionStringBuilder { DataSource = file, Mode = SqliteOpenMode.ReadOnly, Pooling = false }.ToString();
        using var c = new SqliteConnection(cs);
        c.Open();
        return Convert.ToString(Scalar(c, "PRAGMA integrity_check;")) ?? "unknown";
    }

    /// <summary>Согласованная копия базы через SQLite Online Backup API (безопасно во время работы).</summary>
    public void BackupTo(string destFile)
    {
        if (File.Exists(destFile)) File.Delete(destFile);
        using var src = Open();
        var cs = new SqliteConnectionStringBuilder { DataSource = destFile, Pooling = false }.ToString();
        using var dst = new SqliteConnection(cs);
        dst.Open();
        src.BackupDatabase(dst);
        dst.Close();
    }
}

