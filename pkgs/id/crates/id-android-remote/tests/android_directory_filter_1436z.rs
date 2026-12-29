//! Integration contract tests for `id_android_remote::directory`.
//!
//! Covers world-name filtering (whitespace, control characters, 64-char Unicode
//! limit), `MAX_LISTED_WORLDS` capping, `default` flag matching, `more` flag
//! precision, host-order preservation, and JSON serialization.

use id_android_remote::directory::{HostDirectory, ListedWorld, MAX_LISTED_WORLDS, host_directory};

#[test]
fn empty_directory_sets_more_false_and_preserves_default() {
    let dir = host_directory("lobby".to_owned(), Vec::new());
    assert_eq!(dir.default, "lobby");
    assert!(dir.worlds.is_empty());
    assert!(!dir.more);
}

#[test]
fn exact_64_char_unicode_name_is_kept_and_65_char_is_dropped() {
    let exact_64: String = std::iter::repeat_n('é', 64).collect();
    let too_long_65: String = std::iter::repeat_n('é', 65).collect();
    assert_eq!(exact_64.chars().count(), 64);
    assert_eq!(too_long_65.chars().count(), 65);

    let dir = host_directory(
        exact_64.clone(),
        vec![
            (exact_64.clone(), true, 4),
            (too_long_65, true, 9),
        ],
    );

    assert_eq!(dir.worlds.len(), 1);
    assert_eq!(dir.worlds[0].name, exact_64);
    assert!(dir.worlds[0].default);
    assert!(dir.worlds[0].open);
    assert_eq!(dir.worlds[0].presence, 4);
    assert!(dir.more);
}

#[test]
fn control_characters_and_blank_names_are_filtered_out() {
    let entries = vec![
        (String::new(), true, 1),
        ("   \t  ".to_owned(), true, 1),
        ("   ".to_owned(), false, 0),
        ("line1\nline2".to_owned(), true, 2),
        ("car\rret".to_owned(), true, 2),
        ("tab\tname".to_owned(), true, 2),
        ("nul\0byte".to_owned(), true, 2),
        ("del\u{007f}char".to_owned(), true, 2),
        ("valid-world".to_owned(), true, 7),
        (" another valid ".to_owned(), false, 0),
    ];

    let dir = host_directory("valid-world".to_owned(), entries);
    assert_eq!(dir.worlds.len(), 2);
    assert_eq!(
        dir.worlds,
        vec![
            ListedWorld {
                name: "valid-world".to_owned(),
                open: true,
                presence: 7,
                default: true,
            },
            ListedWorld {
                name: " another valid ".to_owned(),
                open: false,
                presence: 0,
                default: false,
            },
        ]
    );
    assert!(dir.more);
}

#[test]
fn exact_max_listed_worlds_boundary_toggles_more_flag() {
    let exact: Vec<(String, bool, usize)> = (0..MAX_LISTED_WORLDS)
        .map(|i| (format!("world-{i:03}"), i % 2 == 0, i))
        .collect();
    let exact_dir = host_directory("world-199".to_owned(), exact);
    assert_eq!(exact_dir.worlds.len(), MAX_LISTED_WORLDS);
    assert!(!exact_dir.more);
    assert!(exact_dir.worlds[MAX_LISTED_WORLDS - 1].default);
    assert_eq!(
        exact_dir.worlds[MAX_LISTED_WORLDS - 1].presence,
        u64::try_from(MAX_LISTED_WORLDS - 1).unwrap_or(u64::MAX)
    );

    let overflow: Vec<(String, bool, usize)> = (0..=MAX_LISTED_WORLDS)
        .map(|i| (format!("world-{i:03}"), false, 0))
        .collect();
    let overflow_dir = host_directory("world-200".to_owned(), overflow);
    assert_eq!(overflow_dir.worlds.len(), MAX_LISTED_WORLDS);
    assert!(overflow_dir.more);
    assert!(!overflow_dir.worlds.iter().any(|w| w.default));
}

#[test]
fn default_missing_or_dropped_leaves_no_world_marked_default() {
    let dir = host_directory(
        "bad\ndefault".to_owned(),
        vec![
            ("bad\ndefault".to_owned(), true, 1),
            ("alpha".to_owned(), false, 0),
            ("beta".to_owned(), true, 2),
        ],
    );

    assert_eq!(dir.default, "bad\ndefault");
    assert_eq!(dir.worlds.len(), 2);
    assert!(!dir.worlds.iter().any(|w| w.default));
    assert!(dir.more);
}

#[test]
fn host_directory_serializes_expected_json_schema() -> Result<(), Box<dyn std::error::Error>> {
    let dir: HostDirectory = host_directory(
        "main".to_owned(),
        vec![
            ("main".to_owned(), true, 12),
            ("sandbox".to_owned(), false, 0),
        ],
    );

    let value = serde_json::to_value(&dir)?;
    assert_eq!(value["default"], "main");
    assert_eq!(value["more"], false);
    assert_eq!(value["worlds"][0]["name"], "main");
    assert_eq!(value["worlds"][0]["open"], true);
    assert_eq!(value["worlds"][0]["presence"], 12);
    assert_eq!(value["worlds"][0]["default"], true);
    assert_eq!(value["worlds"][1]["name"], "sandbox");
    assert_eq!(value["worlds"][1]["open"], false);
    assert_eq!(value["worlds"][1]["presence"], 0);
    assert_eq!(value["worlds"][1]["default"], false);
    Ok(())
}
