//! Optional local 1.7.1 compatibility check. Only file streams are opened on the
//! original. SQLite, settings recovery and backup operations run on temporary copies.
use fluo_core::{Library, Settings, backup};
use rusqlite::{Connection, OpenFlags, types::ValueRef};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, Read, Seek};
use std::path::Path;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn source(path: &Path) -> Result<File> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() || meta.is_symlink() {
        return Err("Not a regular file".into());
    }
    let mut options = File::options();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Hold both files read-only, denying new writers throughout the copy.
        options.share_mode(1);
    }
    let file = options.open(path)?;
    if !file.metadata()?.is_file() {
        return Err("Not a regular file".into());
    }
    Ok(file)
}

fn copy_database(data: &Path, dir: &Path) -> Result<()> {
    fluo_core::launch::local_directory(data)?;
    let mut database = source(&data.join("library.db"))?;
    let mut settings = source(&data.join("settings.json"))?;
    for name in [
        "library.db-wal",
        "library.db-shm",
        "library.db-journal",
        "settings.pending.json",
    ] {
        if data.join(name).try_exists()? {
            return Err("Close Fluo and finish any pending recovery first".into());
        }
    }
    for (name, file) in [
        ("library.db", &mut database),
        ("settings.json", &mut settings),
    ] {
        let path = dir.join(name);
        let mut out = File::create_new(&path)?;
        if io::copy(file, &mut out)? != file.metadata()?.len() {
            return Err("Incomplete copy".into());
        }
        out.sync_all()?;
        drop(out);
        file.rewind()?;
        if checksum(file)? != checksum(&mut File::open(path)?)? {
            return Err("Copy mismatch".into());
        }
    }
    Ok(())
}

fn checksum(reader: &mut File) -> Result<[u8; 32]> {
    let mut digest = Sha256::new();
    let mut buffer = [0; 32 * 1024];
    loop {
        let n = reader.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        digest.update(&buffer[..n]);
    }
    Ok(digest.finalize().into())
}

fn contents(dir: &Path) -> Result<([u8; 32], usize)> {
    let db = Connection::open_with_flags(dir.join("library.db"), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    db.execute_batch("PRAGMA trusted_schema = OFF;")?;
    let mut result = Sha256::new();
    let mut count = 0;
    for table in db.prepare("SELECT name FROM sqlite_schema WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name")?
        .query_map([], |row| row.get::<_, String>(0))? {
        let table = table?;
        if !table.bytes().all(|c| c.is_ascii_alphanumeric() || c==b'_') {
            return Err("Unsupported table".into());
        }
        count+=1;
        result.update(table.as_bytes());
        let mut query = db.prepare(&format!("SELECT * FROM \"{table}\" ORDER BY rowid"))?;
        let columns = query.column_count();
        let mut rows = query.query([])?;
        while let Some(row) = rows.next()? {
            result.update([0xff]);
            for i in 0..columns {
                let v = row.get_ref(i)?;
                match v {
                    ValueRef::Null => result.update([0]),
                    ValueRef::Integer(n) => {result.update([1]);result.update(n.to_le_bytes());}
                    ValueRef::Real(n) => {result.update([2]);result.update(n.to_le_bytes());}
                    ValueRef::Text(s) | ValueRef::Blob(s) => {
                        result.update([if matches!(v,ValueRef::Text(_)){3}else{4}]);
                        result.update(s.len().to_le_bytes());
                        result.update(s);
                    }
                }
            }
        }
    }
    Ok((result.finalize().into(), count))
}

fn check(data: &Path) -> Result<()> {
    let lab = tempfile::tempdir()?;
    let dir = lab.path().join("Data");
    fs::create_dir(&dir)?;
    copy_database(data, &dir)?;
    Library::preflight(&dir)?;
    let initial = contents(&dir)?;
    let settings = Settings::load(&dir)?;
    let tags = settings.library_options().show_ero_tags;
    let snapshot = Library::open(&dir)?.snapshot_with_tags(tags)?;
    let appearance = settings.appearance();
    // Compare what the WebView receives, including any numeric fields that
    // are reconstructed from JSON. Never print rows on a mismatch.
    let previous = serde_json::to_vec(&serde_json::to_value(&snapshot)?)?;
    let direct = serde_json::to_vec(&snapshot)?;
    if serde_json::from_slice::<serde_json::Value>(&direct)?
        != serde_json::from_slice::<serde_json::Value>(&previous)?
    {
        return Err("WebView response mismatch".into());
    }
    let archive = lab.path().join("copy.fluobackup");
    backup::create(&dir, &archive, false)?;
    let (restored, _) = backup::prepare(&archive, lab.path())?;
    let reopened = Library::open(restored.path())?.snapshot_with_tags(tags)?;
    if contents(&dir)? != initial
        || contents(restored.path())? != initial
        || direct != serde_json::to_vec(&reopened)?
        || serde_json::to_value(appearance)?
            != serde_json::to_value(Settings::load(restored.path())?.appearance())?
    {
        return Err("Observation mismatch".into());
    }
    restored.close()?;
    lab.close()?;
    println!(
        "Verified {} tables, {} games, {} collections, {} sessions, {} profiles. WebView data matched. Source files opened read-only. Scratch data removed.",
        initial.1,
        snapshot.games.len(),
        snapshot.collections.len(),
        snapshot.sessions.len(),
        snapshot.profiles.len()
    );
    Ok(())
}

fn main() {
    let Some(path) = std::env::args_os().nth(1) else {
        eprintln!("Pass the absolute path to the Data directory of a closed Fluo 1.7.1 library.");
        std::process::exit(2);
    };
    if check(Path::new(&path)).is_err() {
        // Errors can include a private path or a field value. Never echo them.
        eprintln!(
            "Copy check failed. Verify the closed 1.7.1 library, file access and available space."
        );
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_a_closed_profile_without_changing_the_source() {
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path();
        drop(Library::open(data).unwrap());
        let database = data.join("library.db");
        let settings = data.join("settings.json");
        fs::write(
            &settings,
            br#"{"SchemaVersion":2,"Theme":"Peony","UnknownKey":99}"#,
        )
        .unwrap();
        let before = (fs::read(&database).unwrap(), fs::read(&settings).unwrap());
        check(data).unwrap();
        assert_eq!(fs::read(&database).unwrap(), before.0);
        assert_eq!(fs::read(&settings).unwrap(), before.1);
        assert_eq!(fs::read_dir(data).unwrap().count(), 2);
    }

    #[test]
    fn rejects_pending_writes_and_never_opens_sqlite_on_the_input() {
        let source = tempfile::tempdir().unwrap();
        let scratch = tempfile::tempdir().unwrap();
        let data = source.path();
        fs::write(data.join("library.db"), b"unopened").unwrap();
        fs::write(data.join("settings.json"), b"{}").unwrap();
        for name in [
            "library.db-wal",
            "library.db-shm",
            "library.db-journal",
            "settings.pending.json",
        ] {
            let marker = data.join(name);
            fs::write(&marker, b"not committed").unwrap();
            assert!(copy_database(data, scratch.path()).is_err());
            assert_eq!(fs::read_dir(scratch.path()).unwrap().count(), 0);
            assert_eq!(fs::read(&marker).unwrap(), b"not committed");
            fs::remove_file(marker).unwrap();
        }
    }
}
