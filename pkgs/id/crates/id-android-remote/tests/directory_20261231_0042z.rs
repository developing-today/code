//! Integration tests for `id_android_remote::directory` (Refs #32081).

use id_android_remote::directory::{
    HostDirectory, ListedWorld, MAX_LISTED_WORLDS, host_directory,
};

#[test]
fn host_directory_preserves_order_and_marks_default_world() {
    let dir = host_directory(
        "lobby".to_owned(),
        vec![
            ("alpha".to_owned(), false, 0),
            ("lobby".to_owned(), true, 4),
            ("studio".to_owned(), true, 12),
        ],
    );
    assert_eq!(
        dir,
        HostDirectory {
            default: "lobby".to_owned(),
            worlds: vec![
                ListedWorld {
                    name: "alpha".to_owned(),
                    open: false,
                    presence: 0,
                    default: false,
                },
                ListedWorld {
                    name: "lobby".to_owned(),
                    open: true,
                    presence: 4,
                    default: true,
                },
                ListedWorld {
                    name: "studio".to_owned(),
                    open: true,
                    presence: 12,
                    default: false,
                },
            ],
            more: false,
        }
    );

    let empty = host_directory("default".to_owned(), Vec::new());
    assert!(empty.worlds.is_empty());
    assert!(!empty.more);
}

#[test]
fn host_directory_filters_blank_control_and_overlong_names_and_sets_more() {
    let exact_64 = "\u{00e9}".repeat(64);
    let over_65 = "\u{00e9}".repeat(65);
    let dir = host_directory(
        exact_64.clone(),
        vec![
            ("   ".to_owned(), true, 1),
            ("line1\nline2".to_owned(), true, 2),
            ("tab\tname".to_owned(), false, 0),
            (over_65, true, 3),
            (exact_64.clone(), true, 5),
            ("clean".to_owned(), false, 1),
        ],
    );
    assert!(dir.more);
    assert_eq!(dir.worlds.len(), 2);
    assert_eq!(dir.worlds[0].name, exact_64);
    assert!(dir.worlds[0].default);
    assert_eq!(dir.worlds[0].presence, 5);
    assert_eq!(dir.worlds[1].name, "clean");
    assert!(!dir.worlds[1].default);
}

#[test]
fn host_directory_truncates_past_max_listed_worlds_and_sets_more() {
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
