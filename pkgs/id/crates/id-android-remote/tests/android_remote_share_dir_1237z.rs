//! Contract tests for Android remote world sharing and public host directory shaping.
//!
//! Covers `id_android_remote::share` (`ShareKind`, `share_frame`, `shared_capability`)
//! and `id_android_remote::directory` (`host_directory`, `MAX_LISTED_WORLDS`,
//! `ListedWorld`, `HostDirectory`) without requiring network sockets or Android JNI.

use id_android_remote::directory::{HostDirectory, ListedWorld, MAX_LISTED_WORLDS, host_directory};
use id_android_remote::share::{
    MAX_FRIEND_NAME_CHARS, MAX_SHARE_HOURS, ShareKind, SharedCapability, share_frame,
    shared_capability,
};
use serde_json::json;

#[test]
fn share_kind_code_mapping_and_scopes_are_exact() {
    assert_eq!(ShareKind::from_code(-1), None);
    assert_eq!(ShareKind::from_code(0), Some(ShareKind::Watch));
    assert_eq!(ShareKind::from_code(1), Some(ShareKind::Play));
    assert_eq!(ShareKind::from_code(2), Some(ShareKind::PlayAndChat));
    assert_eq!(ShareKind::from_code(3), None);
    assert_eq!(ShareKind::from_code(i32::MAX), None);

    assert_eq!(ShareKind::Watch.scopes(), &["join"]);
    assert_eq!(ShareKind::Play.scopes(), &["join", "input"]);
    assert_eq!(ShareKind::PlayAndChat.scopes(), &["join", "chat", "input"]);
}

#[test]
fn share_frame_accepts_unicode_length_and_lifetime_boundaries() {
    // 64 multi-byte Unicode scalar values with surrounding whitespace should trim and pass.
    let exact_unicode = format!("  {}  ", "é".repeat(MAX_FRIEND_NAME_CHARS));
    let min_frame = share_frame(ShareKind::Watch, &exact_unicode, 1, 500);
    assert!(min_frame.is_ok());
    if let Ok(frame) = min_frame {
        assert_eq!(frame["type"], json!("attenuate"));
        assert_eq!(frame["name"], json!("é".repeat(MAX_FRIEND_NAME_CHARS)));
        assert_eq!(frame["scopes"], json!(["join"]));
        assert_eq!(frame["expires_at"], json!(500 + 3_600_000));
    }

    // Maximum lifetime boundary (168 hours) with PlayAndChat scopes.
    let max_frame = share_frame(ShareKind::PlayAndChat, "Ada Lovelace", MAX_SHARE_HOURS, 0);
    assert!(max_frame.is_ok());
    if let Ok(frame) = max_frame {
        assert_eq!(frame["type"], json!("attenuate"));
        assert_eq!(frame["name"], json!("Ada Lovelace"));
        assert_eq!(frame["scopes"], json!(["join", "chat", "input"]));
        assert_eq!(frame["expires_at"], json!(MAX_SHARE_HOURS * 3_600_000));
    }
}

#[test]
fn share_frame_rejects_control_chars_oversize_names_invalid_hours_and_overflow() {
    // Empty / whitespace-only
    assert!(share_frame(ShareKind::Play, "", 1, 0).is_err());
    assert!(share_frame(ShareKind::Play, "   \t  ", 1, 0).is_err());

    // Control characters inside friend name
    assert!(share_frame(ShareKind::Play, "Ada\nLovelace", 1, 0).is_err());
    assert!(share_frame(ShareKind::Play, "Ada\rLovelace", 1, 0).is_err());
    assert!(share_frame(ShareKind::Play, "Ada\tLovelace", 1, 0).is_err());
    assert!(share_frame(ShareKind::Play, "Ada\0Lovelace", 1, 0).is_err());

    // 65 Unicode characters exceeds MAX_FRIEND_NAME_CHARS
    let too_long = "é".repeat(MAX_FRIEND_NAME_CHARS + 1);
    assert!(share_frame(ShareKind::Watch, &too_long, 1, 0).is_err());

    // Out-of-range hours
    assert!(share_frame(ShareKind::Watch, "Ada", 0, 0).is_err());
    assert!(share_frame(ShareKind::Watch, "Ada", MAX_SHARE_HOURS + 1, 0).is_err());

    // Timestamp overflow on expires_at calculation
    assert!(share_frame(ShareKind::Watch, "Ada", 1, u64::MAX).is_err());
}

#[test]
fn shared_capability_validates_invite_frame_fields() {
    let valid = json!({
        "type": "invite",
        "capability": "cap-secret-123",
        "display_name": "Ada",
        "participant_id": 7
    });
    assert_eq!(
        shared_capability(&valid).ok(),
        Some(SharedCapability {
            capability: "cap-secret-123".to_owned(),
            display_name: "Ada".to_owned(),
        })
    );

    // Wrong frame type
    assert!(
        shared_capability(&json!({
            "type": "attenuate",
            "capability": "cap-secret-123",
            "display_name": "Ada"
        }))
        .is_err()
    );

    // Empty or missing capability
    assert!(
        shared_capability(&json!({
            "type": "invite",
            "capability": "",
            "display_name": "Ada"
        }))
        .is_err()
    );
    assert!(
        shared_capability(&json!({
            "type": "invite",
            "display_name": "Ada"
        }))
        .is_err()
    );

    // Missing or non-string display_name
    assert!(
        shared_capability(&json!({
            "type": "invite",
            "capability": "cap-secret-123"
        }))
        .is_err()
    );
    assert!(
        shared_capability(&json!({
            "type": "invite",
            "capability": "cap-secret-123",
            "display_name": 42
        }))
        .is_err()
    );
}

#[test]
fn host_directory_handles_empty_missing_default_and_name_filtering() {
    let empty = host_directory("lobby".to_owned(), Vec::new());
    assert_eq!(
        empty,
        HostDirectory {
            default: "lobby".to_owned(),
            worlds: Vec::new(),
            more: false,
        }
    );

    let unicode_64 = "ü".repeat(64);
    let unicode_65 = "ü".repeat(65);
    let entries = vec![
        ("   ".to_owned(), true, 1),
        ("ctrl\tname".to_owned(), true, 2),
        ("line1\nline2".to_owned(), true, 3),
        (unicode_65, true, 4),
        (unicode_64.clone(), true, 5),
        ("workshop".to_owned(), false, 0),
    ];
    let dir = host_directory("nonexistent".to_owned(), entries);
    assert_eq!(dir.default, "nonexistent");
    assert!(dir.more);
    assert_eq!(
        dir.worlds,
        vec![
            ListedWorld {
                name: unicode_64,
                open: true,
                presence: 5,
                default: false,
            },
            ListedWorld {
                name: "workshop".to_owned(),
                open: false,
                presence: 0,
                default: false,
            },
        ]
    );
}

#[test]
fn host_directory_enforces_exact_max_listed_worlds_cap_and_serializes() {
    // Exactly MAX_LISTED_WORLDS valid entries -> more == false.
    let exact_entries: Vec<(String, bool, usize)> = (0..MAX_LISTED_WORLDS)
        .map(|i| (format!("world-{i:03}"), i % 2 == 0, i))
        .collect();
    let exact_dir = host_directory("world-199".to_owned(), exact_entries);
    assert_eq!(exact_dir.worlds.len(), MAX_LISTED_WORLDS);
    assert!(!exact_dir.more);
    assert!(exact_dir.worlds[MAX_LISTED_WORLDS - 1].default);
    assert!(!exact_dir.worlds[0].default);

    // MAX_LISTED_WORLDS + 1 valid entries -> truncated to MAX_LISTED_WORLDS with more == true.
    let overflow_entries: Vec<(String, bool, usize)> = (0..=MAX_LISTED_WORLDS)
        .map(|i| (format!("world-{i:03}"), false, i))
        .collect();
    let overflow_dir = host_directory("world-000".to_owned(), overflow_entries);
    assert_eq!(overflow_dir.worlds.len(), MAX_LISTED_WORLDS);
    assert!(overflow_dir.more);
    assert_eq!(overflow_dir.worlds[0].name, "world-000");
    assert!(overflow_dir.worlds[0].default);

    // JSON serialization preserves the exact contract keys.
    let serialized = serde_json::to_value(&exact_dir);
    assert!(serialized.is_ok());
    if let Ok(val) = serialized {
        assert_eq!(val["default"], json!("world-199"));
        assert_eq!(val["more"], json!(false));
        assert_eq!(val["worlds"][0]["name"], json!("world-000"));
        assert_eq!(val["worlds"][0]["open"], json!(true));
        assert_eq!(val["worlds"][0]["presence"], json!(0));
        assert_eq!(val["worlds"][0]["default"], json!(false));
    }
}
