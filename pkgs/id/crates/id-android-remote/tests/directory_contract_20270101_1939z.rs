//! Contract tests for `id_android_remote::directory` public shaping and bounds rules.
//!
//! Refs #32081.

use id_android_remote::directory::{HostDirectory, ListedWorld, MAX_LISTED_WORLDS, host_directory};

#[test]
fn preserves_host_order_and_marks_default() {
    let dir = host_directory(
        "main".to_owned(),
        vec![
            ("alpha".to_owned(), false, 0),
            ("main".to_owned(), true, 4),
            ("beta".to_owned(), true, 1),
        ],
    );
    assert_eq!(
        dir,
        HostDirectory {
            default: "main".to_owned(),
            worlds: vec![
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
            ],
            more: false,
        }
    );
}

#[test]
fn drops_blank_control_and_overlong_names_and_sets_more() {
    let overlong = "a".repeat(65);
    let exact_limit = "b".repeat(64);
    let dir = host_directory(
        "ok".to_owned(),
        vec![
            ("   ".to_owned(), true, 1),
            ("bad\tname".to_owned(), true, 2),
            ("bad\nname".to_owned(), true, 3),
            (overlong, true, 4),
            (exact_limit.clone(), false, 0),
            ("ok".to_owned(), true, 2),
        ],
    );
    assert!(dir.more);
    assert_eq!(dir.worlds.len(), 2);
    assert_eq!(dir.worlds[0].name, exact_limit);
    assert_eq!(dir.worlds[1].name, "ok");
    assert!(dir.worlds[1].default);
}

#[test]
fn caps_listed_worlds_at_max_listed_worlds() {
    assert_eq!(MAX_LISTED_WORLDS, 200);
    let entries: Vec<(String, bool, usize)> = (0..=MAX_LISTED_WORLDS)
        .map(|i| (format!("world-{i}"), i % 2 == 0, i))
        .collect();
    let dir = host_directory("world-0".to_owned(), entries);
    assert_eq!(dir.worlds.len(), MAX_LISTED_WORLDS);
    assert!(dir.more);
    assert_eq!(dir.worlds[0].name, "world-0");
    assert!(dir.worlds[0].default);
}
