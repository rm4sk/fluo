//! Make a separate, edited copy of a closed synthetic reference profile.
use fluo_core::{Library, Settings};
use std::{fs, path::PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let src = PathBuf::from(args.next().ok_or("Pass a synthetic reference profile")?);
    let dst = PathBuf::from(args.next().ok_or("Pass a new destination")?);
    fs::create_dir(&dst)?;
    let input = rusqlite::Connection::open_with_flags(
        src.join("library.db"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?;
    input.backup(
        rusqlite::MAIN_DB,
        dst.join("library.db"),
        rusqlite::backup::NO_PROGRESS,
    )?;
    fs::copy(src.join("settings.json"), dst.join("settings.json"))?;
    let mut db = Library::open(&dst)?;
    let game = db
        .snapshot()?
        .games
        .into_iter()
        .next()
        .ok_or("Empty fixture")?;
    db.edit_game(
        game.id,
        &fluo_core::GameEdit {
            status: 2,
            favorite: true,
            notes: "Rust → Fluo".into(),
            hidden: game.hidden,
            review: game.review.unwrap_or_default(),
            rating: game.rating,
            ..Default::default()
        },
    )?;
    let session = db.start_session(game.id, "demo.exe")?;
    db.finish_session(session, 60, 8, 2, false)?;
    let mut settings = Settings::load(&dst)?;
    settings.set_appearance("Lagoon", Some(true))?;
    settings.save(&dst)?;
    Ok(())
}
