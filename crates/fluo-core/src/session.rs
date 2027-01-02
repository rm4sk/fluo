use crate::{Error, Library, Result, Session};
use rusqlite::{TransactionBehavior, params};

/// Native startup data. Executable paths do not belong in the UI session history.
pub struct InterruptedSession {
    pub id: i64,
    pub game: i64,
    pub start: String,
    pub heartbeat: String,
    pub exe: Option<String>,
    pub seconds: i64,
    pub chars: i64,
    pub lines: i64,
}

fn updated(rows: usize) -> Result<()> {
    if rows != 1 {
        return Err(Error::Invalid("Missing or stale record"));
    }
    Ok(())
}

fn recalculate(tx: &rusqlite::Transaction<'_>, game: i64) -> Result<()> {
    updated(tx.execute("UPDATE games SET
        (total_seconds,total_chars_read)=(SELECT COALESCE(SUM(duration_seconds),0),COALESCE(SUM(chars_read),0)
            FROM sessions WHERE game_id=?1),
        last_session_seconds=COALESCE((SELECT duration_seconds FROM sessions WHERE game_id=?1 ORDER BY start_utc DESC,id DESC LIMIT 1),0),
        last_session_chars=COALESCE((SELECT chars_read FROM sessions WHERE game_id=?1 ORDER BY start_utc DESC,id DESC LIMIT 1),0),
        last_played_utc=(SELECT MAX(start_utc) FROM sessions WHERE game_id=?1)
        WHERE id=?1",[game])?)
}

impl Library {
    /// Fetch only unfinished rows. Opening a profile should not materialise its
    /// entire catalogue and session history just to find interrupted games.
    pub fn interrupted_sessions(&self) -> Result<Vec<InterruptedSession>> {
        let mut query = self.0.prepare(
            "SELECT id,game_id,start_utc,last_heartbeat_utc,exe_path,duration_seconds,chars_read,lines_read
             FROM sessions WHERE state=0 ORDER BY id DESC",
        )?;
        let rows = query.query_map([], |r| {
            Ok(InterruptedSession {
                id: r.get(0)?,
                game: r.get(1)?,
                start: r.get(2)?,
                heartbeat: r.get(3)?,
                exe: r.get(4)?,
                seconds: r.get(5)?,
                chars: r.get(6)?,
                lines: r.get(7)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Delete only the confirmed snapshot. An active tracker owns the totals
    /// until its session closes, even when removing an older row.
    pub fn remove_session(&mut self, expected: &Session) -> Result<()> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let count = tx.execute(
            "DELETE FROM sessions WHERE id=?1 AND game_id=?2
            AND start_utc=?3 AND end_utc IS ?4 AND state=?5 AND state IN (1,2)
            AND duration_seconds=?6 AND chars_read=?7 AND lines_read=?8
            AND NOT EXISTS(SELECT 1 FROM sessions WHERE game_id=?2 AND state=0)",
            params![
                expected.id,
                expected.game_id,
                expected.start,
                expected.end,
                expected.state,
                expected.seconds,
                expected.chars_read,
                expected.lines_read
            ],
        )?;
        if count != 1 {
            return Err(Error::Invalid(
                "Сессия изменилась или игра запущена. Проверьте историю.",
            ));
        }
        recalculate(&tx, expected.game_id)?;
        tx.commit()?;
        Ok(())
    }
    /// Called only after the process has successfully started.
    pub fn mark_playing(&mut self, id: i64) -> Result<bool> {
        Ok(self.0.execute("UPDATE games SET status=1 WHERE status=0 AND id=(SELECT game_id FROM sessions WHERE id=?1 AND state=0)",[id])?==1)
    }

    /// The idle threshold can invalidate time from a previous heartbeat.
    /// Require the last saved value so a stale writer cannot undo another update.
    pub fn adjust_time(&mut self, id: i64, expected: i64, corrected: i64) -> Result<()> {
        updated(self.0.execute(
            "UPDATE sessions SET duration_seconds=?3,
            last_heartbeat_utc=strftime('%Y-%m-%dT%H:%M:%f0000Z','now')
            WHERE id=?1 AND state=0 AND duration_seconds=?2 AND ?3 BETWEEN 0 AND ?2",
            [id, expected, corrected],
        )?)
    }

    pub fn complete_tracked(
        &mut self,
        id: i64,
        seconds: i64,
        chars: i64,
        lines: i64,
        minimum: i64,
    ) -> Result<bool> {
        if seconds >= minimum || chars > 0 {
            self.finish_session(id, seconds, chars, lines, false)?;
            return Ok(true);
        }
        let tx = self.0.transaction()?;
        let game: i64 = tx.query_row(
            "DELETE FROM sessions WHERE id=?1 AND state=0 AND chars_read=0
             AND duration_seconds<=?2 AND ?2>=0 RETURNING game_id",
            [id, seconds],
            |r| r.get(0),
        )?;
        // start_session changed only last_played_utc. Totals still reflect completed sessions.
        tx.execute("UPDATE games SET last_played_utc=(SELECT MAX(start_utc) FROM sessions WHERE game_id=?1) WHERE id=?1",[game])?;
        tx.commit()?;
        Ok(false)
    }

    pub fn cancel_start(&mut self, id: i64) -> Result<()> {
        let tx = self.0.transaction()?;
        let game: i64 = tx.query_row(
            "DELETE FROM sessions WHERE id=?1 AND state=0 AND duration_seconds=0 RETURNING game_id",
            [id],
            |row| row.get(0),
        )?;
        tx.execute("UPDATE games SET last_played_utc=(SELECT MAX(start_utc) FROM sessions WHERE game_id=?1) WHERE id=?1",[game])?;
        tx.commit()?;
        Ok(())
    }

    pub fn add_game(&mut self, title: &str, folder: &str, exe: &str) -> Result<i64> {
        if title.trim().is_empty()
            || folder.is_empty()
            || exe.contains(['/', '\\', ':'])
            || !exe.to_ascii_lowercase().ends_with(".exe")
        {
            return Err(Error::Invalid(
                "Expected a title, folder and executable name",
            ));
        }
        let key = folder
            .trim_end_matches(['\\', '/'])
            .replace('/', "\\")
            .to_lowercase();
        self.0.execute(
            "INSERT INTO games(title,folder_path,folder_key,exe_path,date_added_utc,custom_genres)
            VALUES(?1,?2,?3,?4,strftime('%Y-%m-%dT%H:%M:%f0000Z','now'),'[]')",
            params![title.trim(), folder, key, exe],
        )?;
        Ok(self.0.last_insert_rowid())
    }

    pub fn create_collection(&mut self, name: &str) -> Result<i64> {
        self.create_collection_for(name, None)
    }

    pub fn create_collection_for(&mut self, name: &str, game: Option<i64>) -> Result<i64> {
        if name.trim().is_empty() {
            return Err(Error::Invalid("Empty collection name"));
        }
        let tx = self.0.transaction()?;
        tx.execute("INSERT INTO collections(name,sort_order,created_utc)
            VALUES(?1,(SELECT coalesce(max(sort_order),0)+1 FROM collections),strftime('%Y-%m-%dT%H:%M:%f0000Z','now'))",[name.trim()])?;
        let id = tx.last_insert_rowid();
        if let Some(game) = game {
            tx.execute(
                "INSERT INTO collection_games(collection_id,game_id) VALUES(?1,?2)",
                [id, game],
            )?;
        }
        tx.commit()?;
        Ok(id)
    }

    pub fn rename_collection(&mut self, id: i64, name: &str) -> Result<()> {
        if name.trim().is_empty() {
            return Err(Error::Invalid("Введите название коллекции"));
        }
        if self.0.execute(
            "UPDATE collections SET name=?2 WHERE id=?1",
            rusqlite::params![id, name.trim()],
        )? != 1
        {
            return Err(Error::Invalid("Коллекция не найдена"));
        }
        Ok(())
    }

    pub fn delete_collection(&mut self, id: i64) -> Result<()> {
        if self
            .0
            .execute("DELETE FROM collections WHERE id=?1", [id])?
            != 1
        {
            return Err(Error::Invalid("Коллекция не найдена"));
        }
        Ok(())
    }

    pub fn set_member(&mut self, collection: i64, game: i64, add: bool) -> Result<()> {
        let sql = if add {
            "INSERT OR IGNORE INTO collection_games(collection_id,game_id) VALUES(?1,?2)"
        } else {
            "DELETE FROM collection_games WHERE collection_id=?1 AND game_id=?2"
        };
        self.0.execute(sql, [collection, game])?;
        Ok(())
    }

    pub fn start_session(&mut self, game: i64, exe: &str) -> Result<i64> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        updated(tx.execute("INSERT INTO sessions(game_id,start_utc,last_heartbeat_utc,exe_path)
            SELECT ?1,strftime('%Y-%m-%dT%H:%M:%f0000Z','now'),strftime('%Y-%m-%dT%H:%M:%f0000Z','now'),?2
            WHERE NOT EXISTS(SELECT 1 FROM sessions WHERE game_id=?1 AND state=0)",params![game,exe])?)?;
        let id = tx.last_insert_rowid();
        tx.execute("UPDATE games SET last_played_utc=(SELECT start_utc FROM sessions WHERE id=?1) WHERE id=?2",[id,game])?;
        tx.commit()?;
        Ok(id)
    }

    pub fn heartbeat(&mut self, id: i64, seconds: i64, chars: i64, lines: i64) -> Result<()> {
        updated(self.0.execute(
            "UPDATE sessions SET duration_seconds=?2,chars_read=?3,lines_read=?4,
            last_heartbeat_utc=strftime('%Y-%m-%dT%H:%M:%f0000Z','now')
            WHERE id=?1 AND state=0 AND duration_seconds<=?2 AND chars_read<=?3 AND lines_read<=?4",
            [id, seconds, chars, lines],
        )?)
    }

    pub fn finish_session(
        &mut self,
        id: i64,
        seconds: i64,
        chars: i64,
        lines: i64,
        recovered: bool,
    ) -> Result<()> {
        let tx = self.0.transaction()?;
        updated(tx.execute("UPDATE sessions SET duration_seconds=?2,chars_read=?3,lines_read=?4,state=?5,
            end_utc=CASE WHEN ?5=2 THEN last_heartbeat_utc ELSE strftime('%Y-%m-%dT%H:%M:%f0000Z','now') END,
            last_heartbeat_utc=CASE WHEN ?5=2 THEN last_heartbeat_utc ELSE strftime('%Y-%m-%dT%H:%M:%f0000Z','now') END
            WHERE id=?1 AND state=0 AND duration_seconds<=?2 AND chars_read<=?3 AND lines_read<=?4",
            [id,seconds,chars,lines,if recovered{2}else{1}])?)?;
        let game = tx.query_row("SELECT game_id FROM sessions WHERE id=?1", [id], |row| {
            row.get(0)
        })?;
        recalculate(&tx, game)?;
        tx.commit()?;
        Ok(())
    }
}
