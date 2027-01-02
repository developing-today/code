//! Integration contract tests for `id_android_remote::directory`.
//!
//! Refs #32081

use id_android_remote::directory::{ListedWorld, MAX_LISTED_WORLDS, host_directory};

#[test]
fn preserves_host_order_and_marks_default_world() {
    let dir = host_directory(
        "main".to_owned(),
        vec![
            ("alpha".to_owned(), false, 0),
            ("main".to_owned(), true, 4),
            ("beta".to_owned(), true, 1),
        ],
    );
    assert_eq!(dir.default, "main");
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
                name: "main".to_owned(),
                open: true,
                presence: 4,
                default: true,
            },
            ListedWorld {
                name: "beta".to_owned(),
                open: true,
                presence: 1,
                default: false,
            },
        ]
    );
}

#[test]
fn drops_blank_control_and_overlong_names_and_sets_more() {
    let entries = vec![
        ("   ".to_owned(), true, 1),
        ("bad\nline".to_owned(), true, 2),
        ("bad\tctrl".to_owned(), true, 3),
        ("x".repeat(65), true, 4),
        ("y".repeat(64), true, 5),
    ];
    let dir = host_directory("".to_owned(), entries);
    assert!(dir.more);
    assert_eq!(dir.worlds.len(), 1);
    assert_eq!(dir.worlds[0].name.chars().count(), 64);
    assert_eq!(dir.worlds[0].presence, 5);
    assert!(!dir.worlds[0].default);
}

#[test]
fn caps_listed_worlds_at_max_listed_worlds() {
    let entries: Vec<(String, bool, usize)> = (0..MAX_LISTED_WORLDS + 10)
        .map(|i| (format!("world-{i}"), i % 2 == 0, i))
        .collect();
    let dir = host_directory("world-0".to_owned(), entries);
    assert_eq!(dir.worlds.len(), MAX_LISTED_WORLDS);
    assert!(dir.more);
    assert!(dir.worlds[0].default);
    assert_eq!(
        dir.worlds[MAX_LISTED_WORLDS - 1].name,
        format!("world-{}", MAX_LISTED_WORLDS - 1)
    );
}
