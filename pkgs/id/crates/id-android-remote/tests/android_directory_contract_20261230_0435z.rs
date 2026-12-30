//! Integration contract tests for [`id_android_remote::directory`] world list
//! shaping, name sanitization, cap enforcement, and JSON serialization (#32081).

use anyhow::Result;
use id_android_remote::directory::{
    HostDirectory, ListedWorld, MAX_LISTED_WORLDS, host_directory,
};
use serde_json::json;

#[test]
fn empty_and_ordered_directories_preserve_default_marking_and_serialization() -> Result<()> {
    let empty = host_directory(String::from("lobby"), Vec::new());
    assert_eq!(
        empty,
        HostDirectory {
            default: String::from("lobby"),
            worlds: Vec::new(),
            more: false,
        }
    );

    let dir = host_directory(
        String::from("workshop"),
        vec![
            (String::from("lobby"), true, 4),
            (String::from("workshop"), false, 0),
        ],
    );
    assert!(!dir.more);
    assert_eq!(
        dir.worlds,
        vec![
            ListedWorld {
                name: String::from("lobby"),
                open: true,
                presence: 4,
                default: false,
            },
            ListedWorld {
                name: String::from("workshop"),
                open: false,
                presence: 0,
                default: true,
            },
        ]
    );
    assert_eq!(
        serde_json::to_value(&dir)?,
        json!({
            "default": "workshop",
            "worlds": [
                {"name": "lobby", "open": true, "presence": 4, "default": false},
                {"name": "workshop", "open": false, "presence": 0, "default": true},
            ],
            "more": false,
        })
    );
    Ok(())
}

#[test]
fn invalid_names_and_multibyte_char_limits_set_more_flag() {
    let exact_64_unicode = "é".repeat(64);
    let over_64_unicode = "é".repeat(65);
    let dir = host_directory(
        exact_64_unicode.clone(),
        vec![
            (String::from("   "), true, 1),
            (String::from("line1\nline2"), true, 2),
            (String::from("tab\tname"), true, 3),
            (over_64_unicode, true, 4),
            (exact_64_unicode.clone(), true, 5),
        ],
    );

    assert!(dir.more);
    assert_eq!(dir.worlds.len(), 1);
    assert_eq!(dir.worlds[0].name, exact_64_unicode);
    assert!(dir.worlds[0].default);
    assert_eq!(dir.worlds[0].presence, 5);
}

#[test]
fn max_listed_worlds_boundary_toggles_more_flag_precisely() {
    let exact_entries: Vec<(String, bool, usize)> = (0..MAX_LISTED_WORLDS)
        .map(|i| (format!("world-{i}"), i % 2 == 0, i))
        .collect();
    let exact_dir = host_directory(String::from("world-0"), exact_entries);
    assert_eq!(exact_dir.worlds.len(), MAX_LISTED_WORLDS);
    assert!(!exact_dir.more);
    assert!(exact_dir.worlds[0].default);

    let overflow_entries: Vec<(String, bool, usize)> = (0..=MAX_LISTED_WORLDS)
        .map(|i| (format!("world-{i}"), false, i))
        .collect();
    let overflow_dir = host_directory(String::from("missing-default"), overflow_entries);
    assert_eq!(overflow_dir.worlds.len(), MAX_LISTED_WORLDS);
    assert!(overflow_dir.more);
    assert!(overflow_dir.worlds.iter().all(|w| !w.default));
}
