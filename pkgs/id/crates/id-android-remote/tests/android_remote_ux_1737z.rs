//! Integration tests for Android remote-shell share-sheet attenuation and text/key UX parity.

use id_android_remote::share::{
    MAX_FRIEND_NAME_CHARS, MAX_SHARE_HOURS, ShareKind, SharedCapability, share_frame,
    shared_capability,
};
use id_android_remote::text_input::{
    MAX_GRID_COLUMNS, MAX_GRID_ROWS, MAX_TEXT_BYTES, RemoteKey, key_frame, resize_frame, text_frame,
};
use serde_json::json;

#[test]
fn share_kind_codes_and_scopes_match_contract() {
    assert_eq!(ShareKind::from_code(0), Some(ShareKind::Watch));
    assert_eq!(ShareKind::from_code(1), Some(ShareKind::Play));
    assert_eq!(ShareKind::from_code(2), Some(ShareKind::PlayAndChat));
    assert_eq!(ShareKind::from_code(-1), None);
    assert_eq!(ShareKind::from_code(3), None);

    assert_eq!(ShareKind::Watch.scopes(), &["join"]);
    assert_eq!(ShareKind::Play.scopes(), &["join", "input"]);
    assert_eq!(ShareKind::PlayAndChat.scopes(), &["join", "chat", "input"]);
}

#[test]
fn share_frame_enforces_name_lifetime_and_overflow_bounds() -> Result<(), Box<dyn std::error::Error>>
{
    let min_frame = share_frame(ShareKind::Watch, "  Ada  ", 1, 5_000)?;
    assert_eq!(min_frame["type"], "attenuate");
    assert_eq!(min_frame["name"], "Ada");
    assert_eq!(min_frame["scopes"], json!(["join"]));
    assert_eq!(min_frame["expires_at"], 5_000 + 3_600_000);

    let max_name = "a".repeat(MAX_FRIEND_NAME_CHARS);
    let max_frame = share_frame(ShareKind::PlayAndChat, &max_name, MAX_SHARE_HOURS, 0)?;
    assert_eq!(max_frame["name"], max_name);
    assert_eq!(max_frame["expires_at"], MAX_SHARE_HOURS * 3_600_000);

    assert!(share_frame(ShareKind::Watch, "   ", 1, 0).is_err());
    assert!(
        share_frame(
            ShareKind::Watch,
            "line1
line2",
            1,
            0
        )
        .is_err()
    );
    assert!(
        share_frame(
            ShareKind::Watch,
            &"x".repeat(MAX_FRIEND_NAME_CHARS + 1),
            1,
            0
        )
        .is_err()
    );
    assert!(share_frame(ShareKind::Play, "Ada", 0, 0).is_err());
    assert!(share_frame(ShareKind::Play, "Ada", MAX_SHARE_HOURS + 1, 0).is_err());
    assert!(share_frame(ShareKind::Play, "Ada", 1, u64::MAX).is_err());
    Ok(())
}

#[test]
fn shared_capability_reads_valid_invite_and_rejects_malformed_frames()
-> Result<(), Box<dyn std::error::Error>> {
    let valid = json!({
        "type": "invite",
        "capability": "cap-secret-token",
        "display_name": "Grace"
    });
    assert_eq!(
        shared_capability(&valid)?,
        SharedCapability {
            capability: "cap-secret-token".to_owned(),
            display_name: "Grace".to_owned(),
        }
    );

    assert!(
        shared_capability(&json!({"type": "view", "capability": "c", "display_name": "G"}))
            .is_err()
    );
    assert!(
        shared_capability(&json!({"type": "invite", "capability": "", "display_name": "G"}))
            .is_err()
    );
    assert!(shared_capability(&json!({"type": "invite", "capability": "c"})).is_err());
    Ok(())
}

#[test]
fn remote_key_text_and_resize_frames_enforce_contract_bounds()
-> Result<(), Box<dyn std::error::Error>> {
    let expected_keys = [
        (0, RemoteKey::Enter, b"\r".as_slice(), "0d"),
        (1, RemoteKey::Backspace, &[0x7f][..], "7f"),
        (2, RemoteKey::Tab, b"	".as_slice(), "09"),
        (3, RemoteKey::Escape, &[0x1b][..], "1b"),
        (4, RemoteKey::ArrowUp, b"\x1b[A".as_slice(), "1b5b41"),
        (5, RemoteKey::ArrowDown, b"\x1b[B".as_slice(), "1b5b42"),
        (6, RemoteKey::ArrowRight, b"\x1b[C".as_slice(), "1b5b43"),
        (7, RemoteKey::ArrowLeft, b"\x1b[D".as_slice(), "1b5b44"),
    ];
    for (code, key, bytes, hex) in expected_keys {
        assert_eq!(RemoteKey::from_code(code), Some(key));
        assert_eq!(key.bytes(), bytes);
        let frame = key_frame(key)?;
        assert_eq!(frame["type"], "input");
        assert_eq!(frame["data_hex"], hex);
    }
    assert_eq!(RemoteKey::from_code(-1), None);
    assert_eq!(RemoteKey::from_code(8), None);

    let max_text = "z".repeat(MAX_TEXT_BYTES);
    assert_eq!(text_frame(&max_text)?["type"], "paste");
    assert!(text_frame("").is_err());
    assert!(text_frame(&"z".repeat(MAX_TEXT_BYTES + 1)).is_err());

    assert_eq!(resize_frame(1, 1)?["width"], 1);
    assert_eq!(
        resize_frame(MAX_GRID_COLUMNS, MAX_GRID_ROWS)?["height"],
        MAX_GRID_ROWS
    );
    assert!(resize_frame(0, 10).is_err());
    assert!(resize_frame(10, 0).is_err());
    assert!(resize_frame(MAX_GRID_COLUMNS + 1, 10).is_err());
    assert!(resize_frame(10, MAX_GRID_ROWS + 1).is_err());
    Ok(())
}
