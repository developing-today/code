//! Contract tests for `id_android_remote::directory` (Refs #32081).
//!
//! Covers `host_directory` host-order preservation, default-world marking,
//! single-line/control-character and 64-character Unicode scalar filtering,
//! `MAX_LISTED_WORLDS` capping, `more` flag semantics, and JSON serialization.

use id_android_remote::directory::{HostDirectory, ListedWorld, MAX_LISTED_WORLDS, host_directory};

#[test]
fn empty_and_basic_host_directory_preserve_order_and_default_flag() {
    assert_eq!(MAX_LISTED_WORLDS, 200);

    let empty = host_directory("lobby".to_owned(), Vec::new());
    assert_eq!(empty.default, "lobby");
    assert!(empty.worlds.is_empty());
    assert!(!empty.more);

    let dir = host_directory(
        "lobby".to_owned(),
        vec![
            ("workshop".to_owned(), true, 4),
            ("lobby".to_owned(), true, 12),
            ("archive".to_owned(), false, 0),
        ],
    );
    assert_eq!(dir.default, "lobby");
    assert!(!dir.more);
    assert_eq!(
        dir.worlds,
        vec![
            ListedWorld {
                name: "workshop".to_owned(),
                open: true,
                presence: 4,
                default: false,
            },
            ListedWorld {
                name: "lobby".to_owned(),
                open: true,
                presence: 12,
                default: true,
            },
            ListedWorld {
                name: "archive".to_owned(),
                open: false,
                presence: 0,
                default: false,
            },
        ]
    );

    // When the host's default world is not present in the listing, no entry is marked default.
    let missing_default = host_directory(
        "missing".to_owned(),
        vec![("alpha".to_owned(), false, 1)],
    );
    assert_eq!(missing_default.worlds.len(), 1);
    assert!(!missing_default.worlds[0].default);
}

#[test]
fn filters_whitespace_control_chars_and_overlong_names_while_allowing_64_unicode_chars() {
    let exact_64_unicode = "é".repeat(64);
    let over_64_unicode = "é".repeat(65);

    let dir = host_directory(
        exact_64_unicode.clone(),
        vec![
            ("".to_owned(), true, 1),
            ("   ".to_owned(), true, 1),
            ("line\nbreak".to_owned(), true, 1),
            ("tab\tname".to_owned(), true, 1),
            ("esc\x1bseq".to_owned(), true, 1),
            ("nul\0byte".to_owned(), true, 1),
            (over_64_unicode, true, 1),
            (exact_64_unicode.clone(), true, 7),
        ],
    );

    assert_eq!(dir.worlds.len(), 1);
    assert_eq!(dir.worlds[0].name, exact_64_unicode);
    assert!(dir.worlds[0].default);
    assert_eq!(dir.worlds[0].presence, 7);
    assert!(dir.more);
}

#[test]
fn capping_at_max_listed_worlds_sets_more_flag_precisely() {
    let exact_cap: Vec<(String, bool, usize)> = (0..MAX_LISTED_WORLDS)
        .map(|i| (format!("world-{i}"), i % 2 == 0, i))
        .collect();
    let dir_exact = host_directory("world-0".to_owned(), exact_cap);
    assert_eq!(dir_exact.worlds.len(), MAX_LISTED_WORLDS);
    assert!(!dir_exact.more);
    assert!(dir_exact.worlds[0].default);

    let over_cap: Vec<(String, bool, usize)> = (0..=MAX_LISTED_WORLDS)
        .map(|i| (format!("world-{i}"), false, i))
        .collect();
    let dir_over = host_directory("world-0".to_owned(), over_cap);
    assert_eq!(dir_over.worlds.len(), MAX_LISTED_WORLDS);
    assert!(dir_over.more);
    assert_eq!(dir_over.worlds[MAX_LISTED_WORLDS - 1].name, "world-199");
}

#[test]
fn host_directory_serializes_expected_json_shape() {
    let dir: HostDirectory = host_directory(
        "main".to_owned(),
        vec![("main".to_owned(), true, 2)],
    );
    let serialized = serde_json::to_value(&dir);
    assert!(serialized.is_ok());
    if let Ok(json) = serialized {
        assert_eq!(json["default"], "main");
        assert_eq!(json["more"], false);
        assert_eq!(json["worlds"][0]["name"], "main");
        assert_eq!(json["worlds"][0]["open"], true);
        assert_eq!(json["worlds"][0]["presence"], 2);
        assert_eq!(json["worlds"][0]["default"], true);
    }
}
