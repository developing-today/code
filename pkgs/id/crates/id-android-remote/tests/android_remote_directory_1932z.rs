//! Integration tests for `id_android_remote::directory` (#32081, #15022, #1831):
//! host world directory ordering, default marking, single-line sanitization,
//! and 200-world cap truncation.

use id_android_remote::directory::{HostDirectory, ListedWorld, MAX_LISTED_WORLDS, host_directory};

#[test]
fn host_directory_preserves_order_and_marks_default_world() {
    let dir = host_directory(
        "home".to_owned(),
        vec![
            ("arcade".to_owned(), true, 4),
            ("home".to_owned(), true, 1),
            ("drafts".to_owned(), false, 0),
        ],
    );
    assert_eq!(
        dir,
        HostDirectory {
            default: "home".to_owned(),
            more: false,
            worlds: vec![
                ListedWorld {
                    name: "arcade".to_owned(),
                    open: true,
                    presence: 4,
                    default: false,
                },
                ListedWorld {
                    name: "home".to_owned(),
                    open: true,
                    presence: 1,
                    default: true,
                },
                ListedWorld {
                    name: "drafts".to_owned(),
                    open: false,
                    presence: 0,
                    default: false,
                },
            ],
        }
    );
}

#[test]
fn host_directory_drops_blank_control_and_overlong_names_and_sets_more() {
    let valid_64 = "a".repeat(64);
    let too_long_65 = "b".repeat(65);
    let dir = host_directory(
        valid_64.clone(),
        vec![
            ("   ".to_owned(), true, 1),
            ("line1\nline2".to_owned(), true, 2),
            ("tab\there".to_owned(), false, 0),
            (too_long_65, true, 3),
            (valid_64.clone(), true, 5),
        ],
    );

    assert!(dir.more);
    assert_eq!(dir.worlds.len(), 1);
    assert_eq!(dir.worlds[0].name, valid_64);
    assert!(dir.worlds[0].default);
    assert_eq!(dir.worlds[0].presence, 5);
}

#[test]
fn host_directory_caps_at_max_listed_worlds() {
    let entries: Vec<(String, bool, usize)> = (0..MAX_LISTED_WORLDS + 10)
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
