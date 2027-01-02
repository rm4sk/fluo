//! Validate an upstream test archive and write a new v1 archive from an isolated restore.
use fluo_core::{Library, Settings, backup};
use std::path::PathBuf;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let archive = PathBuf::from(args.next().ok_or("Pass a Fluo test archive")?);
    let target = PathBuf::from(
        args.next()
            .ok_or("Pass an unused .fluobackup destination")?,
    );
    let report = backup::verify(&archive)?;
    let temp = backup::stage(&archive, &std::env::temp_dir())?;
    let view = Library::inspect(temp.path())?.snapshot()?;
    let theme = Settings::load(temp.path())?.appearance().theme;
    println!(
        "Source {} games, {} sessions, {} collections, theme {}",
        report.games,
        view.sessions.len(),
        view.collections.len(),
        theme
    );
    let created = backup::create(temp.path(), &target, true)?;
    println!(
        "Written {} files for {} games",
        created.files, created.games
    );
    Ok(())
}
