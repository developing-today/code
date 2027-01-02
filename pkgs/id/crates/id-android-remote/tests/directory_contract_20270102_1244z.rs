//! Contract tests for `id_android_remote::directory` host directory shaping (Refs #32081).

use id_android_remote::directory::{
    HostDirectory, ListedWorld, MAX_LISTED_WORLDS, host_directory,
};
use serde_json::json;

#[test]
fn empty_and_ordered_directories_mark_default_accurately() {
    assert_eq!(MAX_LISTED_WORLDS, 200);

    let empty = host_directory("lobby".to_owned(), Vec::new());
    assert_eq!(
        empty,
        HostDirectory {
            default: "lobby".to_owned(),
            worlds: Vec::new(),
            more: false,
        }
    );

    let dir = host_directory(
        "studio".to_owned(),
        vec![
            ("alpha".to_owned(), false, 0),
            ("studio".to_owned(), true, 4),
            ("zeta".to_owned(), true, 1),
        ],
    );
    assert_eq!(dir.default, "studio");
    assert!(!dir.more);
    assert_eq!(
        dir.worlds,
        vec![
            ListedWorld {
                name: "alpha".to_owned(),
                open: false,
                presence: 0,
                default: false,
            },
            ListedWorld {
                name: "studio".to_owned(),
                open: true,
                presence: 4,
                default: true,
            },
            ListedWorld {
                name: "zeta".to_owned(),
                open: true,
                presence: 1,
                default: false,
            },
        ]
    );

    let missing_default = host_directory(
        "unlisted".to_owned(),
        vec![("alpha".to_owned(), true, 2)],
    );
    assert!(!missing_default.more);
    assert!(!missing_default.worlds[0].default);
}

#[test]
fn directory_filters_invalid_names_and_respects_char_limit() {
    let max_ascii = "a".repeat(64);
    let over_ascii = "a".repeat(65);
    let max_utf8 = "é".repeat(64);
    let over_utf8 = "é".repeat(65);

    let dir = host_directory(
        max_utf8.clone(),
        vec![
            ("".to_owned(), true, 1),
            ("   ".to_owned(), true, 1),
            ("has\nnewline".to_owned(), true, 1),
            ("has\rcarriage".to_owned(), true, 1),
            ("has\ttab".to_owned(), true, 1),
            ("has\0nul".to_owned(), true, 1),
            ("has\u{1b}esc".to_owned(), true, 1),
            (over_ascii, true, 1),
            (over_utf8, true, 1),
            (max_ascii.clone(), false, 0),
            (max_utf8.clone(), true, 5),
        ],
    );

    assert!(dir.more);
    assert_eq!(dir.worlds.len(), 2);
    assert_eq!(dir.worlds[0].name, max_ascii);
    assert!(!dir.worlds[0].default);
    assert_eq!(dir.worlds[1].name, max_utf8);
    assert!(dir.worlds[1].default);
    assert_eq!(dir.worlds[1].presence, 5);
}

#[test]
fn directory_caps_at_max_listed_worlds_and_serializes_expected_json() {
    let exact_entries: Vec<(String, bool, usize)> = (0..MAX_LISTED_WORLDS)
        .map(|i| (format!("world-{i}"), i % 2 == 0, i))
        .collect();
    let exact = host_directory("world-0".to_owned(), exact_entries);
    assert_eq!(exact.worlds.len(), MAX_LISTED_WORLDS);
    assert!(!exact.more);
    assert!(exact.worlds[0].default);

    let overflow_entries: Vec<(String, bool, usize)> = (0..=MAX_LISTED_WORLDS)
        .map(|i| (format!("world-{i}"), false, 0))
        .collect();
    let overflow = host_directory("world-0".to_owned(), overflow_entries);
    assert_eq!(overflow.worlds.len(), MAX_LISTED_WORLDS);
    assert!(overflow.more);

    let small = host_directory("home".to_owned(), vec![("home".to_owned(), true, 2)]);
    let Ok(val) = serde_json::to_value(&small) else {
        assert!(false, "HostDirectory must serialize to JSON");
        return;
    };
    assert_eq!(
        val,
        json!({
            "default": "home",
            "worlds": [
                {
                    "name": "home",
                    "open": true,
                    "presence": 2,
                    "default": true
                }
            ],
            "more": false
        })
    );
}
