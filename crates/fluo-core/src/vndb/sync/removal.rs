//! Explicit deletion from the owner's list. The network operation must never
//! run inside a SQLite transaction. Losing its reply must not re-add the VN.
use super::{
    ALL, check_id, game_rows,
    review::{DUPLICATE, STALE, log},
};
use crate::{Error, Library, Result, Settings, vndb::account};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use std::path::{Path, PathBuf};

pub(super) const UNCONFIRMED: &str = "delete-unconfirmed";

#[must_use = "A missing reply leaves automatic sync paused for this game"]
pub struct ListRemoval {
    root: PathBuf,
    user: String,
    game: i64,
    vn: String,
    stamp: String,
}

fn check_owner(root: &Path, user: &str) -> Result<()> {
    let owner = account::status(root)?;
    if owner["write"] != true || owner["id"] != user {
        return Err(Error::Invalid(STALE));
    }
    Ok(())
}

fn target(db: &Connection, game: i64, vn: &str) -> Result<String> {
    let (title, duplicate) = db
        .query_row(
            "SELECT title,EXISTS(SELECT 1 FROM games WHERE vndb_id=?2 AND id<>?1)
         FROM games WHERE id=?1 AND vndb_id=?2 AND NOT EXISTS(
            SELECT 1 FROM vndb_sync_state WHERE game_id=?1 AND
            (field='entry' OR (field IN ('status','vote','notes') AND vndb_id<>?2)))",
            params![game, vn],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, bool>(1)?)),
        )
        .optional()?
        .ok_or(Error::Invalid(STALE))?;
    if duplicate {
        return Err(Error::Invalid(DUPLICATE));
    }
    Ok(title)
}

impl ListRemoval {
    /// Only show the title from the verified local binding in the confirmation.
    pub fn title(root: &Path, user: &str, game: i64, vn: &str) -> Result<String> {
        check_id(vn)?;
        check_owner(root, user)?;
        target(&Library::inspect(root)?.0, game, vn)
    }

    /// Commit a 1.7.1-compatible guard before sending DELETE. It also excludes
    /// the game from existing review queues if the process exits mid-request.
    pub fn begin(root: &Path, user: &str, game: i64, vn: &str) -> Result<Self> {
        check_id(vn)?;
        let mut db = Library::open(root)?;
        let tx =
            db.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        check_owner(root, user)?;
        target(&tx, game, vn)?;
        let stamp = account::now();
        tx.execute(
            "INSERT INTO vndb_sync_state(game_id,field,vndb_id,local_value,local_modified_utc,last_error)
             VALUES(?1,'entry',?2,'removed',?3,?4)",
            params![game,vn,stamp,UNCONFIRMED],
        )?;
        tx.commit()?;
        Ok(Self {
            root: root.into(),
            user: user.into(),
            game,
            vn: vn.into(),
            stamp,
        })
    }

    /// The service definitively refused the operation. Restore the exact
    /// previous queue, including its retry counts and any manual decisions.
    pub fn refused(self) -> Result<()> {
        self.finish(false)
    }

    pub fn confirmed(self) -> Result<()> {
        self.finish(true)
    }

    fn finish(self, confirmed: bool) -> Result<()> {
        let mut db = Library::open(&self.root)?;
        let tx =
            db.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        check_owner(&self.root, &self.user)?;
        if tx.execute(
            "DELETE FROM vndb_sync_state WHERE game_id=?1 AND vndb_id=?2
             AND field='entry' AND local_value='removed' AND local_modified_utc=?3 AND last_error=?4
             AND EXISTS(SELECT 1 FROM games WHERE id=?1 AND vndb_id=?2)",
            params![self.game, self.vn, self.stamp, UNCONFIRMED],
        )? != 1
        {
            return Err(Error::Invalid(STALE));
        }
        if confirmed {
            let playtime = Settings::load(&self.root)?.sync_playtime(&self.root);
            let current = game_rows(&tx, Some(self.game))?
                .pop()
                .ok_or(Error::Invalid(STALE))?;
            for field in ALL {
                if tx.execute(
                    "INSERT INTO vndb_sync_state(game_id,field,vndb_id,local_value,server_value,server_known)
                     VALUES(?1,?2,?3,?4,'',1)
                     ON CONFLICT(game_id,field) DO UPDATE SET
                        local_value=?4,server_value='',server_known=1,pending=0,
                        conflict_kind=NULL,conflict_value=NULL,last_error=NULL,attempts=0
                     WHERE vndb_id=?3",
                    params![self.game,field.name(),self.vn,current.value(field, playtime)],
                )? != 1 {
                    return Err(Error::Invalid(STALE));
                }
            }
            tx.execute(
                "INSERT INTO vndb_sync_state(game_id,field,vndb_id,local_value,server_known)
                 VALUES(?1,'entry',?2,'removed',1)",
                params![self.game, self.vn],
            )?;
            log(
                &tx,
                Some((self.game, &self.vn)),
                "delete",
                "ok",
                "Запись удалена из личного списка VNDB.",
            )?;
        }
        tx.commit()?;
        Ok(())
    }
}
