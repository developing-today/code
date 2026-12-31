#![forbid(unsafe_code)]
//! Integration tests for `id_android_remote::directory` (#32081).
//!
//! Covers `host_directory` order preservation, default-world tagging, empty
//! directory handling, single-line / Unicode length filtering (`64` chars),
//! `MAX_LISTED_WORLDS` capping, `more` flag accuracy, and JSON serialization.

use id_android_remote::directory::{
    HostDirectory, ListedWorld, MAX_LISTED_WORLDS, host_directory,
};
use serde_json::json;

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn host_directory_handles_empty_list_preserves_order_and_serializes() -> TestResult {
    let empty = host_directory("lobby".to_string(), Vec::new());
    assert_eq!(
        empty,
        HostDirectory {
            default: "lobby".to_string(),
            worlds: Vec::new(),
            more: false,
        }
    );

    let dir = host_directory(
        "main".to_string(),
        vec![
            ("zeta".to_string(), false, 0),
            ("main".to_string(), true, 12),
            ("alpha".to_string(), true, 3),
        ],
    );
    assert!(!dir.more);
    assert_eq!(
        dir.worlds,
        vec![
            ListedWorld {
                name: "zeta".to_string(),
                open: false,
                presence: 0,
                default: false,
            },
            ListedWorld {
                name: "main".to_string(),
                open: true,
                presence: 12,
                default: true,
            },
            ListedWorld {
                name: "alpha".to_string(),
                open: true,
                presence: 3,
                default: false,
            },
        ]
    );

    let encoded = serde_json::to_value(&dir)?;
    assert_eq!(encoded["default"], json!("main"));
    assert_eq!(encoded["more"], json!(false));
    assert_eq!(encoded["worlds"][1]["default"], json!(true));
    Ok(())
}

#[test]
fn host_directory_filters_blank_control_and_overlong_unicode_names() {
    let exact_64 = "é".repeat(64);
    let over_65 = "é".repeat(65);
    let dir = host_directory(
        exact_64.clone(),
        vec![
            ("".to_string(), true, 1),
            ("   ".to_string(), true, 1),
            ("bad\nline".to_string(), true, 1),
            ("bad\rline".to_string(), true, 1),
            ("bad\tline".to_string(), true, 1),
            ("bad\0line".to_string(), true, 1),
            (over_65, true, 1),
            (exact_64.clone(), true, 4),
        ],
    );

    assert!(dir.more);
    assert_eq!(dir.worlds.len(), 1);
    assert_eq!(dir.worlds[0].name, exact_64);
    assert!(dir.worlds[0].default);
    assert_eq!(dir.worlds[0].presence, 4);
}

#[test]
fn host_directory_caps_at_max_listed_worlds_and_marks_more_strictly_past_cap() {
    let exact_entries: Vec<(String, bool, usize)> = (0..MAX_LISTED_WORLDS)
        .map(|i| (format!("world-{i}"), i % 2 == 0, i))
        .collect();
    let exact_dir = host_directory("world-0".to_string(), exact_entries);
    assert_eq!(exact_dir.worlds.len(), MAX_LISTED_WORLDS);
    assert!(!exact_dir.more);
    assert!(exact_dir.worlds[0].default);
    assert_eq!(
        exact_dir.worlds[MAX_LISTED_WORLDS - 1].name,
        format!("world-{}", MAX_LISTED_WORLDS - 1)
    );

    let over_entries: Vec<(String, bool, usize)> = (0..=MAX_LISTED_WORLDS)
        .map(|i| (format!("world-{i}"), false, i))
        .collect();
    let capped_dir = host_directory("world-0".to_string(), over_entries);
    assert_eq!(capped_dir.worlds.len(), MAX_LISTED_WORLDS);
    assert!(capped_dir.more);
    assert_eq!(capped_dir.worlds[0].name, "world-0");
    assert_eq!(
        capped_dir.worlds[MAX_LISTED_WORLDS - 1].name,
        format!("world-{}", MAX_LISTED_WORLDS - 1)
    );
}
