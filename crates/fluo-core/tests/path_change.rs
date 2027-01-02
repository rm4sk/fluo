use fluo_core::scanner::PathChange;
#[test]
fn matches_whole_windows_components_and_keeps_the_original_suffix() {
    let move_root = PathChange::new(r"c:\Игры\ЛЕТО\", r"D:\Visual Novels").unwrap();
    assert_eq!(
        move_root.replace(r"C:/ИГРЫ/лето").as_deref(),
        Some(r"D:\Visual Novels")
    );
    assert_eq!(
        move_root.replace(r"C:\Игры\Лето\旅\Game.exe").as_deref(),
        Some(r"D:\Visual Novels\旅\Game.exe")
    );
    for keep in [
        r"C:\Игры\Лето-2\Game.exe",
        r"E:\Игры\Лето",
        r"data\game.exe",
        r"C:\Игры\Лето\..\a",
        r"\\host\share\x",
    ] {
        assert_eq!(move_root.replace(keep), None);
    }
}
#[test]
fn a_drive_root_keeps_its_separator_and_ambiguous_destinations_are_rejected() {
    let root = PathChange::new(r"C:\", r"E:\").unwrap();
    assert_eq!(root.replace(r"c:\").as_deref(), Some(r"E:\"));
    assert_eq!(
        root.replace(r"C:\Games\Demo").as_deref(),
        Some(r"E:\Games\Demo")
    );
    for bad in [
        "",
        "D:",
        r"D:Games",
        r"\\server\share",
        r"\\?\D:\Games",
        r"D:\Games\..\other",
        r"D:\Games\NUL.txt",
        r"D:\a.txt:stream",
        r"D:\folder. ",
        r"D:\dir\\name",
        r"D:\*\a",
    ] {
        assert!(PathChange::new(r"C:\Games", bad).is_err(), "{bad}");
    }
    assert!(PathChange::new(r"C:\Games", r"c:/games/").is_err());
}
