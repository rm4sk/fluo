//! Print library counts from an explicit test profile without running migrations.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = std::env::args_os()
        .nth(1)
        .map(std::path::PathBuf::from)
        .ok_or("Pass a Fluo test profile directory")?;
    let snapshot = fluo_core::Library::inspect(&root)?.snapshot()?;
    let appearance = fluo_core::Settings::load(&root)?.appearance();
    println!(
        "games={} sessions={} collections={} profiles={} seconds={} chars={} theme={}",
        snapshot.games.len(),
        snapshot.sessions.len(),
        snapshot.collections.len(),
        snapshot.profiles.len(),
        snapshot.games.iter().map(|g| g.total_seconds).sum::<i64>(),
        snapshot.games.iter().map(|g| g.chars_read).sum::<i64>(),
        appearance.theme
    );
    Ok(())
}
