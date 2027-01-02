use crate::{Collection, Error, Game, Library, Profile, Result, Session, Snapshot};
use rusqlite::{Connection, OpenFlags, Row, TransactionBehavior, params};
use std::{path::Path, time::Duration};

const MIGRATIONS: [&str; 6] = [
    include_str!("../migrations/1.sql"),
    include_str!("../migrations/2.sql"),
    include_str!("../migrations/3.sql"),
    include_str!("../migrations/4.sql"),
    include_str!("../migrations/5.sql"),
    include_str!("../migrations/6.sql"),
];

pub(crate) const CURRENT_SCHEMA: u32 = MIGRATIONS.len() as u32;

/// Keep the session rows used on a page in the same SQLite snapshot as
/// the game totals. The library grid only needs the totals.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SessionScope {
    None,
    Game(i64),
    All,
}

fn sessions(db: &Connection, scope: SessionScope) -> Result<Vec<Session>> {
    let columns = "SELECT id,game_id,start_utc,end_utc,duration_seconds,chars_read,lines_read,state FROM sessions";
    let order = "ORDER BY start_utc DESC,id DESC";
    let decode = |row: &Row<'_>| {
        Ok(Session {
            id: row.get(0)?,
            game_id: row.get(1)?,
            start: row.get(2)?,
            end: row.get(3)?,
            seconds: row.get(4)?,
            chars_read: row.get(5)?,
            lines_read: row.get(6)?,
            state: row.get(7)?,
        })
    };
    match scope {
        SessionScope::None => Ok(Vec::new()),
        SessionScope::All => list(db, &format!("{columns} {order}"), decode),
        SessionScope::Game(id) => Ok(db
            .prepare(&format!("{columns} WHERE game_id=?1 {order}"))?
            .query_map([id], decode)?
            .collect::<rusqlite::Result<_>>()?),
    }
}

fn collections(db: &Connection) -> Result<Vec<Collection>> {
    // Older libraries can give many collections the same position. Fluo 1.7.1
    // sorts those by name. Read memberships once, even for large libraries.
    let mut groups = list(
        db,
        "SELECT id,name FROM collections ORDER BY sort_order,name,id",
        |r| {
            Ok(Collection {
                id: r.get(0)?,
                name: r.get(1)?,
                games: vec![],
            })
        },
    )?;
    if !groups.is_empty() {
        let mut members: std::collections::HashMap<_, _> = groups
            .iter_mut()
            .map(|group| (group.id, &mut group.games))
            .collect();
        let mut statement = db.prepare_cached(
            "SELECT collection_id,game_id FROM collection_games ORDER BY collection_id,game_id",
        )?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            if let Some(games) = members.get_mut(&row.get::<_, i64>(0)?) {
                games.push(row.get(1)?);
            }
        }
    }
    Ok(groups)
}

fn version(db: &Connection) -> Result<usize> {
    let v = db.query_row("PRAGMA user_version", [], |row| row.get::<_, u32>(0))? as usize;
    if v > MIGRATIONS.len() {
        return Err(Error::Invalid("Newer Fluo database"));
    }
    Ok(v)
}

fn publish_snapshot(root: &Path, schema: usize, mut file: tempfile::NamedTempFile) -> Result<()> {
    file.as_file().sync_all()?;
    for suffix in 0..=u32::MAX {
        let name = match suffix {
            0 => format!("library.db.v{schema}.bak"),
            n => format!("library.db.v{schema}.{n}.bak"),
        };
        match file.persist_noclobber(root.join(name)) {
            Ok(_) => return Ok(()),
            Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => {
                file = error.file;
            }
            Err(error) => return Err(error.error.into()),
        }
    }
    Err(Error::Invalid("Too many migration backups"))
}

fn list<T>(
    db: &Connection,
    sql: &str,
    decode: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
) -> Result<Vec<T>> {
    Ok(db
        .prepare(sql)?
        .query_map([], decode)?
        .collect::<rusqlite::Result<_>>()?)
}

// Compare with the migrations for the declared version. PRAGMA integrity_check
// alone accepts a valid SQLite file with unrelated tables or missing columns.
pub(crate) fn check_layout(db: &Connection, schema: usize) -> Result<()> {
    use std::collections::BTreeSet;

    const INVALID: Error =
        Error::Invalid("Структура базы Fluo не соответствует версии. Проверьте резервную копию.");
    if !(1..=MIGRATIONS.len()).contains(&schema) {
        return Err(INVALID);
    }
    let expected = Connection::open_in_memory()?;
    for migration in &MIGRATIONS[..schema] {
        expected.execute_batch(migration)?;
    }
    fn columns(c: &Connection) -> Result<BTreeSet<(String, String, i64)>> {
        // Ignore unrelated extensions and prohibit a view replacing a table.
        let mut query = c.prepare(
            "SELECT lower(t.name), lower(col.name), col.pk
             FROM pragma_table_list AS t JOIN pragma_table_info(t.name, t.schema) AS col
             WHERE t.schema='main' AND t.type='table' AND t.name NOT GLOB 'sqlite_*'",
        )?;
        let rows = query.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
    if !columns(&expected)?.is_subset(&columns(db)?) {
        return Err(INVALID);
    }
    Ok(())
}

impl Library {
    /// One read-only pass at startup, before settings recovery or session repair.
    /// A blank directory is fine. Never replace a missing database next to a journal.
    pub fn preflight(root: &Path) -> Result<()> {
        let path = root.join("library.db");
        if !path.try_exists()? {
            for file in ["library.db-wal", "library.db-shm", "library.db-journal"] {
                if root.join(file).try_exists()? {
                    return Err(Error::Invalid(
                        "Есть журнал SQLite, но файл library.db отсутствует. Сохраните папку целиком перед восстановлением.",
                    ));
                }
            }
            return Ok(());
        }
        let mut db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        db.execute_batch("PRAGMA trusted_schema=OFF;")?;
        let tx = db.transaction()?;
        check_layout(&tx, version(&tx)?)?;
        let result: String = tx.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
        if result != "ok" || tx.prepare("PRAGMA foreign_key_check")?.exists([])? {
            return Err(Error::Invalid(
                "Нарушена целостность базы Fluo. Проверьте резервную копию.",
            ));
        }
        Ok(())
    }

    pub fn inspect(root: &Path) -> Result<Self> {
        let db =
            Connection::open_with_flags(root.join("library.db"), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        if version(&db)? != MIGRATIONS.len() {
            return Err(Error::Invalid("Migration required"));
        }
        Ok(Self(db))
    }

    pub fn open(root: &Path) -> Result<Self> {
        let path = root.join("library.db");
        let mut db = Connection::open(&path)?;
        db.busy_timeout(Duration::from_secs(5))?;
        let v = version(&db)?;
        if v == 0
            && db.query_row("SELECT count(*) FROM sqlite_schema", [], |r| {
                r.get::<_, i64>(0)
            })? != 0
        {
            return Err(Error::Invalid("Unknown database schema"));
        }
        db.execute_batch(
            "PRAGMA foreign_keys=ON; PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;",
        )?;
        let tx = if v < MIGRATIONS.len() {
            db.transaction_with_behavior(TransactionBehavior::Immediate)?
        } else {
            db.transaction()?
        };
        // Another launcher may have completed the upgrade while we waited.
        let v = version(&tx)?;
        let snapshot = if v > 0 && v < MIGRATIONS.len() {
            // Hold the writer lock through commit. SQLite backup needs a separate reader.
            let source = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            let temp = tempfile::NamedTempFile::new_in(root)?;
            source.backup(
                rusqlite::MAIN_DB,
                temp.path(),
                rusqlite::backup::NO_PROGRESS,
            )?;
            Some(temp)
        } else {
            None
        };
        for (index, sql) in MIGRATIONS.iter().enumerate().skip(v) {
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", (index + 1) as u32)?;
        }
        if !tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM upscale_profiles WHERE is_builtin=1)",
            [],
            |r| r.get::<_, bool>(0),
        )? {
            let seed: Vec<(String, serde_json::Value)> =
                serde_json::from_str(include_str!("presets.json"))?;
            for (name, doc) in seed {
                tx.execute(
                    "INSERT INTO upscale_profiles(name,is_builtin,json) VALUES(?1,1,?2)",
                    params![name, doc.to_string()],
                )?;
            }
        }
        // Publish only after all SQL succeeds. Failure here also rolls back the migration.
        if let Some(snapshot) = snapshot {
            publish_snapshot(root, v, snapshot)?;
        }
        tx.commit()?;
        Ok(Self(db))
    }

    pub fn snapshot(&self) -> Result<Snapshot> {
        self.snapshot_with_tags(false)
    }

    pub fn snapshot_with_tags(&self, show_ero_tags: bool) -> Result<Snapshot> {
        self.snapshot_for(show_ero_tags, SessionScope::All)
    }

    pub fn snapshot_for(&self, show_ero_tags: bool, scope: SessionScope) -> Result<Snapshot> {
        let db = self.0.unchecked_transaction()?;
        let games = list(
            &db,
            "SELECT id,title,folder_path,exe_path,status,favorite,hidden,notes,cover_path,total_seconds,total_chars_read,user_rating,games.vndb_id,last_played_utc,
             date_added_utc,user_review,is_missing,identify_state,steam_app_id,vn_meta.json,translator,release_info,banner_path,custom_cover,custom_genres,custom_banner,
             last_session_seconds
             FROM games LEFT JOIN vn_meta ON games.vndb_id=vn_meta.vndb_id ORDER BY title,id",
            |r| {
                Ok(Game {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    folder: r.get(2)?,
                    exe: r.get(3)?,
                    status: r.get(4)?,
                    favorite: r.get(5)?,
                    hidden: r.get(6)?,
                    notes: r.get(7)?,
                    cover: r.get(8)?,
                    banner:r.get(22)?,custom_cover:r.get(23)?,custom_banner:r.get(25)?,
                    total_seconds: r.get(9)?,
                    chars_read: r.get(10)?,
                    rating: r.get(11)?,
                    vndb_id: r.get(12)?,
                    last_played: r.get(13)?,
                    last_session_seconds: r.get(26)?,
                    added:r.get(14)?,review:r.get(15)?,missing:r.get(16)?,identify_state:r.get(17)?,steam_id:r.get(18)?,
                    metadata: crate::Metadata::read(
                        r.get(19)?, r.get(20)?, r.get(21)?, r.get(24)?, show_ero_tags,
                    ),
                })
            },
        )?;
        let sessions = sessions(&db, scope)?;
        let profiles = list(
            &db,
            "SELECT id,name,json_extract(json,'$.Algorithm') FROM upscale_profiles ORDER BY id",
            |r| {
                Ok(Profile {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    algorithm: r.get(2)?,
                })
            },
        )?;
        let collections = collections(&db)?;
        db.commit()?;
        Ok(Snapshot {
            games,
            sessions,
            profiles,
            collections,
        })
    }
}
