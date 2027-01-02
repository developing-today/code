//! Additive integration tests for `id_android_remote::directory` (#32081, #15022),
//! Refs #1831.

use anyhow::Result;
use id_android_remote::directory::{MAX_LISTED_WORLDS, host_directory};
use serde_json::json;

#[test]
fn host_directory_filters_invalid_names_marks_default_and_preserves_order() -> Result<()> {
    let exact_64 = "w".repeat(64);
    let over_64 = "w".repeat(65);
    let entries = vec![
        ("lobby".to_owned(), true, 3),
        ("   ".to_owned(), true, 1),
        ("bad\nname".to_owned(), false, 0),
        ("bad\tname".to_owned(), false, 0),
        ("bad\x1bname".to_owned(), false, 0),
        (over_64, true, 2),
        (exact_64.clone(), false, 0),
        ("archive".to_owned(), true, 12),
    ];

    let dir = host_directory("lobby".to_owned(), entries);
    assert_eq!(dir.default, "lobby");
    assert!(dir.more);
    assert_eq!(dir.worlds.len(), 3);

    assert_eq!(dir.worlds[0].name, "lobby");
    assert!(dir.worlds[0].open);
    assert_eq!(dir.worlds[0].presence, 3);
    assert!(dir.worlds[0].default);

    assert_eq!(dir.worlds[1].name, exact_64);
    assert!(!dir.worlds[1].open);
    assert_eq!(dir.worlds[1].presence, 0);
    assert!(!dir.worlds[1].default);

    assert_eq!(dir.worlds[2].name, "archive");
    assert!(dir.worlds[2].open);
    assert_eq!(dir.worlds[2].presence, 12);
    assert!(!dir.worlds[2].default);

    let serialized = serde_json::to_value(&dir)?;
    assert_eq!(serialized["default"], json!("lobby"));
    assert_eq!(serialized["more"], json!(true));
    assert_eq!(serialized["worlds"][0]["default"], json!(true));
    Ok(())
}

#[test]
fn host_directory_caps_at_max_listed_worlds_and_reports_more() {
    let exact_entries: Vec<(String, bool, usize)> = (0..MAX_LISTED_WORLDS)
        .map(|i| (format!("world-{i:03}"), i % 2 == 0, i))
        .collect();
    let exact = host_directory("world-000".to_owned(), exact_entries);
    assert_eq!(exact.worlds.len(), MAX_LISTED_WORLDS);
    assert!(!exact.more);
    assert!(exact.worlds[0].default);
    assert!(!exact.worlds[1].default);

    let overflow_entries: Vec<(String, bool, usize)> = (0..(MAX_LISTED_WORLDS + 3))
        .map(|i| (format!("world-{i:03}"), true, 1))
        .collect();
    let overflow = host_directory("missing".to_owned(), overflow_entries);
    assert_eq!(overflow.worlds.len(), MAX_LISTED_WORLDS);
    assert!(overflow.more);
    assert!(overflow.worlds.iter().all(|w| !w.default));

    let empty = host_directory("lobby".to_owned(), Vec::new());
    assert!(empty.worlds.is_empty());
    assert!(!empty.more);
}
