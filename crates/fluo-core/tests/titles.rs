use fluo_core::titles::{clean_folder_name, normalize, similarity};

#[test]
fn remove_release_tags_but_do_not_erase_a_title() {
    assert_eq!(
        clean_folder_name("【Studio】SummerTime v1.2 ENG [patch]"),
        "Summer Time"
    );
    assert_eq!(
        clean_folder_name("Яркое_Лето (Steam) - Демо"),
        "Яркое Лето Демо"
    );
    assert_eq!(clean_folder_name("English"), "English");
    assert_eq!(normalize("  Café  旅  ２ "), "cafe 旅 2");
}

#[test]
fn matching_accounts_for_word_order_typos_and_sequels() {
    for (a, b, score) in [
        ("Résumé", "resume", 1.),
        ("MoonLite", "Moon Lite", 0.99),
        ("Sea Blue", "Blue Sea", 0.95),
        ("Game", "Game 2", 0.76),
        ("abcdef", "abxdef", 5. / 6.),
        ("夏", "", 0.),
    ] {
        assert!((similarity(a, b) - score).abs() < 1e-10, "{a}, {b}");
        assert_eq!(similarity(a, b), similarity(b, a));
    }
    assert!(similarity("Novel", "Novel II") < similarity("Novel", "Novel AA"));
}
