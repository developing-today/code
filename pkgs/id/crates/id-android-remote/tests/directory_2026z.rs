//! Integration tests for `id_android_remote::directory`.
//!
//! Verifies host world-directory shaping (`host_directory`), default-world
//! matching, single-line name filtering, `MAX_LISTED_WORLDS` truncation,
//! `more` flag accuracy, and JSON serialization shape for the Android shell.

use id_android_remote::directory::{
    HostDirectory, ListedWorld, MAX_LISTED_WORLDS, host_directory,
};
use serde_json::json;

#[test]
fn empty_and_valid_directories_preserve_order_default_and_json_shape() {
    let empty = host_directory("main".to_owned(), Vec::new());
    assert_eq!(empty.default, "main");
    assert!(empty.worlds.is_empty());
    assert!(!empty.more);

    let dir = host_directory(
        "hub".to_owned(),
        vec![
            ("alpha".to_owned(), true, 4),
            ("hub".to_owned(), true, 12),
            ("beta".to_owned(), false, 0),
        ],
    );
    assert_eq!(dir.default, "hub");
    assert!(!dir.more);
    assert_eq!(
        dir.worlds,
        vec![
            ListedWorld {
                name: "alpha".to_owned(),
                open: true,
                presence: 4,
                default: false,
            },
            ListedWorld {
                name: "hub".to_owned(),
                open: true,
                presence: 12,
                default: true,
            },
            ListedWorld {
                name: "beta".to_owned(),
                open: false,
                presence: 0,
                default: false,
            },
        ]
    );

    let serialized = serde_json::to_value(&dir);
    assert_eq!(
        serialized.ok(),
        Some(json!({
            "default": "hub",
            "more": false,
            "worlds": [
                { "name": "alpha", "open": true, "presence": 4, "default": false },
                { "name": "hub", "open": true, "presence": 12, "default": true },
                { "name": "beta", "open": false, "presence": 0, "default": false }
            ]
        }))
    );
}

#[test]
fn filters_invalid_names_sets_more_and_caps_at_max_listed_worlds() {
    // 64-character Unicode name is accepted; 65-character name is dropped.
    let exact_64 = "é".repeat(64);
    let too_long_65 = "é".repeat(65);

    let dir = host_directory(
        exact_64.clone(),
        vec![
            ("   ".to_owned(), true, 1),
            ("line1\nline2".to_owned(), true, 2),
            ("tab\tname".to_owned(), false, 0),
            (too_long_65, true, 5),
            (exact_64.clone(), true, 3),
        ],
    );
    assert_eq!(dir.worlds.len(), 1);
    assert_eq!(dir.worlds[0].name, exact_64);
    assert!(dir.worlds[0].default);
    assert!(dir.more);

    // Exactly MAX_LISTED_WORLDS valid entries sets `more = false`.
    let exact_cap_entries: Vec<(String, bool, usize)> = (0..MAX_LISTED_WORLDS)
        .map(|i| (format!("world-{i}"), i % 2 == 0, i))
        .collect();
    let exact_cap: HostDirectory = host_directory("world-0".to_owned(), exact_cap_entries);
    assert_eq!(exact_cap.worlds.len(), MAX_LISTED_WORLDS);
    assert!(!exact_cap.more);
    assert!(exact_cap.worlds[0].default);

    // One entry past MAX_LISTED_WORLDS truncates and sets `more = true`.
    let over_cap_entries: Vec<(String, bool, usize)> = (0..=MAX_LISTED_WORLDS)
        .map(|i| (format!("world-{i}"), false, 0))
        .collect();
    let over_cap = host_directory("world-0".to_owned(), over_cap_entries);
    assert_eq!(over_cap.worlds.len(), MAX_LISTED_WORLDS);
    assert!(over_cap.more);
}
