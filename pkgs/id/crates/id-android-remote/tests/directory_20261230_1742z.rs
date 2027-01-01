//! Integration tests for `id_android_remote::directory` covering host world
//! directory shaping, default-world marking, control-character and length
//! filtering, `MAX_LISTED_WORLDS` truncation, `more` flag accuracy, and JSON
//! serialization contract for the Android shell.
//!
//! Refs #32081, Refs #15022, Refs #812.

use id_android_remote::directory::{HostDirectory, ListedWorld, MAX_LISTED_WORLDS, host_directory};

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn host_directory_preserves_order_and_marks_default_world() {
    let entries = vec![
        ("lobby".to_owned(), true, 12),
        ("workshop".to_owned(), false, 0),
        ("arcade".to_owned(), true, 4),
    ];
    let dir = host_directory("workshop".to_owned(), entries);
    assert_eq!(dir.default, "workshop");
    assert!(!dir.more);
    assert_eq!(
        dir.worlds,
        vec![
            ListedWorld {
                name: "lobby".to_owned(),
                open: true,
                presence: 12,
                default: false,
            },
            ListedWorld {
                name: "workshop".to_owned(),
                open: false,
                presence: 0,
                default: true,
            },
            ListedWorld {
                name: "arcade".to_owned(),
                open: true,
                presence: 4,
                default: false,
            },
        ]
    );
}

#[test]
fn host_directory_filters_blank_control_and_overlong_names_and_sets_more() {
    let exact_64 = "a".repeat(64);
    let over_64 = "b".repeat(65);
    let unicode_64 = "\u{00e9}".repeat(64);
    let entries = vec![
        ("".to_owned(), true, 1),
        ("   \t ".to_owned(), true, 2),
        ("line1\nline2".to_owned(), true, 3),
        ("bad\0null".to_owned(), false, 0),
        (over_64, true, 5),
        (exact_64.clone(), true, 7),
        (unicode_64.clone(), false, 9),
    ];
    let dir = host_directory(exact_64.clone(), entries);
    assert!(dir.more);
    assert_eq!(dir.worlds.len(), 2);
    assert_eq!(dir.worlds[0].name, exact_64);
    assert!(dir.worlds[0].default);
    assert_eq!(dir.worlds[1].name, unicode_64);
    assert!(!dir.worlds[1].default);
}

#[test]
fn host_directory_truncates_at_max_listed_worlds() {
    let entries: Vec<(String, bool, usize)> = (0..=MAX_LISTED_WORLDS)
        .map(|i| (format!("world-{i:03}"), i % 2 == 0, i))
        .collect();
    let dir = host_directory("world-000".to_owned(), entries);
    assert_eq!(dir.worlds.len(), MAX_LISTED_WORLDS);
    assert!(dir.more);
    assert_eq!(dir.worlds[0].name, "world-000");
    assert!(dir.worlds[0].default);
    assert_eq!(
        dir.worlds[MAX_LISTED_WORLDS - 1].name,
        format!("world-{:03}", MAX_LISTED_WORLDS - 1)
    );
}

#[test]
fn host_directory_empty_and_json_shape() -> TestResult {
    let empty: HostDirectory = host_directory("main".to_owned(), Vec::new());
    assert!(empty.worlds.is_empty());
    assert!(!empty.more);
    assert_eq!(empty.default, "main");

    let json = serde_json::to_value(&empty)?;
    assert_eq!(
        json.get("default").and_then(serde_json::Value::as_str),
        Some("main")
    );
    assert_eq!(
        json.get("more").and_then(serde_json::Value::as_bool),
        Some(false)
    );
    let worlds = json
        .get("worlds")
        .and_then(serde_json::Value::as_array)
        .ok_or("missing worlds array")?;
    assert!(worlds.is_empty());
    Ok(())
}
