//! Cross-platform parity tests for `id_android_remote::directory` and
//! Android tap pointer frame contract validation (#32081, #15022, #1831, #25105).

use anyhow::Result;
use id_android_remote::directory::{HostDirectory, ListedWorld, MAX_LISTED_WORLDS, host_directory};
use id_android_remote::{TAP_CLICK_THRESHOLD_MS, check_client_frame, tap_pointer_frames};

#[test]
fn host_directory_preserves_order_marks_default_and_tracks_truncation() {
    let exact = host_directory(
        "hub".to_owned(),
        vec![
            ("alpha".to_owned(), false, 0),
            ("hub".to_owned(), true, 4),
            ("zeta".to_owned(), true, 2),
        ],
    );
    assert_eq!(
        exact,
        HostDirectory {
            default: "hub".to_owned(),
            more: false,
            worlds: vec![
                ListedWorld {
                    name: "alpha".to_owned(),
                    open: false,
                    presence: 0,
                    default: false,
                },
                ListedWorld {
                    name: "hub".to_owned(),
                    open: true,
                    presence: 4,
                    default: true,
                },
                ListedWorld {
                    name: "zeta".to_owned(),
                    open: true,
                    presence: 2,
                    default: false,
                },
            ],
        }
    );

    // Invalid entries (blank, control char, >64 chars) are dropped and set `more = true`.
    let filtered = host_directory(
        "missing-default".to_owned(),
        vec![
            ("   ".to_owned(), true, 1),
            ("bad\tname".to_owned(), true, 1),
            ("x".repeat(65), true, 1),
            ("valid-world".to_owned(), false, 0),
        ],
    );
    assert!(filtered.more);
    assert_eq!(filtered.worlds.len(), 1);
    assert_eq!(filtered.worlds[0].name, "valid-world");
    assert!(!filtered.worlds[0].default);

    // Entries past MAX_LISTED_WORLDS are capped and set `more = true`.
    let entries: Vec<(String, bool, usize)> = (0..(MAX_LISTED_WORLDS + 10))
        .map(|i| (format!("world-{i:03}"), i % 2 == 0, i))
        .collect();
    let capped = host_directory("world-000".to_owned(), entries);
    assert_eq!(capped.worlds.len(), MAX_LISTED_WORLDS);
    assert!(capped.more);
    assert!(capped.worlds[0].default);
}

#[test]
fn tap_pointer_frames_match_shell_contract_and_click_threshold() -> Result<()> {
    let quick_tap = tap_pointer_frames(12, 7, TAP_CLICK_THRESHOLD_MS - 1);
    assert_eq!(quick_tap.len(), 2);
    assert_eq!(quick_tap[0]["event"], "press");
    assert_eq!(quick_tap[1]["event"], "release");
    assert_eq!(quick_tap[1]["is_click"], true);
    for frame in &quick_tap {
        assert_eq!(check_client_frame(frame)?, "pointer");
    }

    let long_press = tap_pointer_frames(12, 7, TAP_CLICK_THRESHOLD_MS);
    assert_eq!(long_press.len(), 2);
    assert_eq!(long_press[1]["is_click"], false);
    for frame in &long_press {
        assert_eq!(check_client_frame(frame)?, "pointer");
    }
    Ok(())
}
