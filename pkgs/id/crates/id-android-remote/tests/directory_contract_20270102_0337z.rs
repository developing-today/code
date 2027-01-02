//! Contract tests for `id_android_remote::directory` (Android shell public
//! world directory shaping, filtering, capping, Unicode char counting, and JSON
//! serialization).
//!
//! Refs #32081.
//! Refs #1831.

use id_android_remote::directory::{HostDirectory, ListedWorld, MAX_LISTED_WORLDS, host_directory};

#[test]
fn directory_filters_blank_control_and_overlong_names_while_preserving_order() {
    let exactly_64_chars = "a".repeat(64);
    let unicode_64_chars = "é".repeat(64);
    let too_long_65_chars = "b".repeat(65);

    let dir = host_directory(
        exactly_64_chars.clone(),
        vec![
            ("".to_owned(), true, 1),
            ("   \t  ".to_owned(), true, 2),
            ("line1\nline2".to_owned(), true, 3),
            ("has\0nul".to_owned(), true, 4),
            ("bell\x07world".to_owned(), true, 5),
            (too_long_65_chars, true, 6),
            (unicode_64_chars.clone(), false, 0),
            (exactly_64_chars.clone(), true, 7),
        ],
    );

    assert!(dir.more);
    assert_eq!(dir.default, exactly_64_chars);
    assert_eq!(dir.worlds.len(), 2);
    assert_eq!(
        dir.worlds[0],
        ListedWorld {
            name: unicode_64_chars,
            open: false,
            presence: 0,
            default: false,
        }
    );
    assert_eq!(
        dir.worlds[1],
        ListedWorld {
            name: exactly_64_chars,
            open: true,
            presence: 7,
            default: true,
        }
    );
}

#[test]
fn directory_cap_boundary_sets_more_only_when_entries_are_omitted() {
    let exact_entries: Vec<(String, bool, usize)> = (0..MAX_LISTED_WORLDS)
        .map(|i| (format!("world-{i}"), i % 2 == 0, i))
        .collect();
    let exact = host_directory("world-0".to_owned(), exact_entries);
    assert_eq!(exact.worlds.len(), MAX_LISTED_WORLDS);
    assert!(!exact.more);
    assert!(exact.worlds[0].default);
    assert!(!exact.worlds[1].default);

    let over_entries: Vec<(String, bool, usize)> = (0..=MAX_LISTED_WORLDS)
        .map(|i| (format!("world-{i}"), false, 0))
        .collect();
    let capped = host_directory("missing-default".to_owned(), over_entries);
    assert_eq!(capped.worlds.len(), MAX_LISTED_WORLDS);
    assert!(capped.more);
    assert!(capped.worlds.iter().all(|w| !w.default));
}

#[test]
fn directory_serializes_expected_json_shape_for_android_bridge() -> Result<(), serde_json::Error> {
    let dir: HostDirectory = host_directory(
        "lobby".to_owned(),
        vec![
            ("lobby".to_owned(), true, 4),
            ("studio".to_owned(), false, 0),
        ],
    );
    let value = serde_json::to_value(&dir)?;
    assert_eq!(value.get("default"), Some(&serde_json::json!("lobby")));
    assert_eq!(value.get("more"), Some(&serde_json::json!(false)));
    assert_eq!(
        value.get("worlds"),
        Some(&serde_json::json!([
            {"name": "lobby", "open": true, "presence": 4, "default": true},
            {"name": "studio", "open": false, "presence": 0, "default": false}
        ]))
    );
    Ok(())
}
