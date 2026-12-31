//! Integration contract tests for `id-android-remote` `share` and `text_input`
//! modules: delegated invite attenuation bounds, `ShareKind` codes/scopes,
//! `paste`/`input`/`resize` shell-contract parity, and surface grid clamping.
//!
//! Refs #32141, #29615.

use id_android_remote::share::{
    MAX_FRIEND_NAME_CHARS, MAX_SHARE_HOURS, ShareKind, SharedCapability, share_frame,
    shared_capability,
};
use id_android_remote::text_input::{
    MAX_GRID_COLUMNS, MAX_GRID_ROWS, MAX_TEXT_BYTES, RemoteKey, grid_for_surface, key_frame,
    resize_frame, text_frame,
};
use serde_json::json;

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn share_kind_codes_scopes_and_frame_boundaries() -> TestResult {
    assert_eq!(ShareKind::from_code(0), Some(ShareKind::Watch));
    assert_eq!(ShareKind::from_code(1), Some(ShareKind::Play));
    assert_eq!(ShareKind::from_code(2), Some(ShareKind::PlayAndChat));
    assert_eq!(ShareKind::from_code(-1), None);
    assert_eq!(ShareKind::from_code(3), None);

    assert_eq!(ShareKind::Watch.scopes(), &["join"]);
    assert_eq!(ShareKind::Play.scopes(), &["join", "input"]);
    assert_eq!(ShareKind::PlayAndChat.scopes(), &["join", "chat", "input"]);

    // Exact char-count boundary with multi-byte UTF-8 characters (64 chars passes, 65 fails).
    let max_unicode_name = "é".repeat(MAX_FRIEND_NAME_CHARS);
    let padded_name = format!("  {max_unicode_name}  ");
    let frame = share_frame(ShareKind::PlayAndChat, &padded_name, MAX_SHARE_HOURS, 10_000)?;
    assert_eq!(frame["type"], "attenuate");
    assert_eq!(frame["name"], max_unicode_name);
    assert_eq!(frame["scopes"], json!(["join", "chat", "input"]));
    assert_eq!(
        frame["expires_at"].as_u64(),
        Some(10_000 + MAX_SHARE_HOURS * 3_600_000)
    );

    let min_frame = share_frame(ShareKind::Watch, "Ada", 1, 0)?;
    assert_eq!(min_frame["expires_at"].as_u64(), Some(3_600_000));

    // Reject empty, control characters, over-length names, out-of-range hours, and u64 overflow.
    assert!(share_frame(ShareKind::Watch, "   ", 1, 0).is_err());
    assert!(share_frame(ShareKind::Watch, "Ada\nLovelace", 1, 0).is_err());
    assert!(share_frame(ShareKind::Watch, "Ada\r", 1, 0).is_err());
    assert!(share_frame(ShareKind::Watch, "Ada\t", 1, 0).is_err());
    assert!(share_frame(ShareKind::Watch, &"é".repeat(MAX_FRIEND_NAME_CHARS + 1), 1, 0).is_err());
    assert!(share_frame(ShareKind::Play, "Ada", 0, 0).is_err());
    assert!(share_frame(ShareKind::Play, "Ada", MAX_SHARE_HOURS + 1, 0).is_err());
    assert!(share_frame(ShareKind::Play, "Ada", 1, u64::MAX).is_err());
    Ok(())
}

#[test]
fn shared_capability_validates_invite_reply_structure() -> TestResult {
    let valid = json!({
        "type": "invite",
        "capability": "cap-secret-token",
        "display_name": "Grace",
        "participant_id": 7
    });
    assert_eq!(
        shared_capability(&valid)?,
        SharedCapability {
            capability: "cap-secret-token".to_owned(),
            display_name: "Grace".to_owned(),
        }
    );

    assert!(shared_capability(&json!({"type": "ack", "capability": "c", "display_name": "G"})).is_err());
    assert!(shared_capability(&json!({"type": "invite", "capability": "", "display_name": "G"})).is_err());
    assert!(shared_capability(&json!({"type": "invite", "display_name": "G"})).is_err());
    assert!(shared_capability(&json!({"type": "invite", "capability": "c"})).is_err());
    Ok(())
}

#[test]
fn text_input_paste_keys_resize_and_surface_grid_parity() -> TestResult {
    let at_max = "é".repeat(MAX_TEXT_BYTES / 2);
    assert_eq!(at_max.len(), MAX_TEXT_BYTES);
    let paste = text_frame(&at_max)?;
    assert_eq!(paste["type"], "paste");
    assert_eq!(paste["text"], at_max);

    assert!(text_frame("").is_err());
    assert!(text_frame(&format!("{at_max}a")).is_err());

    let expected_keys = [
        (0, RemoteKey::Enter, "0d"),
        (1, RemoteKey::Backspace, "7f"),
        (2, RemoteKey::Tab, "09"),
        (3, RemoteKey::Escape, "1b"),
        (4, RemoteKey::ArrowUp, "1b5b41"),
        (5, RemoteKey::ArrowDown, "1b5b42"),
        (6, RemoteKey::ArrowRight, "1b5b43"),
        (7, RemoteKey::ArrowLeft, "1b5b44"),
    ];
    for (code, expected_key, expected_hex) in expected_keys {
        assert_eq!(RemoteKey::from_code(code), Some(expected_key));
        let frame = key_frame(expected_key)?;
        assert_eq!(frame["type"], "input");
        assert_eq!(frame["data_hex"], expected_hex);
    }
    assert_eq!(RemoteKey::from_code(-1), None);
    assert_eq!(RemoteKey::from_code(8), None);

    let min_resize = resize_frame(1, 1)?;
    assert_eq!(min_resize["type"], "resize");
    assert_eq!(min_resize["width"].as_u64(), Some(1));
    assert_eq!(min_resize["height"].as_u64(), Some(1));

    let max_resize = resize_frame(MAX_GRID_COLUMNS, MAX_GRID_ROWS)?;
    assert_eq!(max_resize["width"].as_u64(), Some(u64::from(MAX_GRID_COLUMNS)));
    assert_eq!(max_resize["height"].as_u64(), Some(u64::from(MAX_GRID_ROWS)));

    assert!(resize_frame(0, 1).is_err());
    assert!(resize_frame(1, 0).is_err());
    assert!(resize_frame(MAX_GRID_COLUMNS + 1, 1).is_err());
    assert!(resize_frame(1, MAX_GRID_ROWS + 1).is_err());

    assert_eq!(grid_for_surface(1080.0, 1500.0, 22.5, 50.0), Some((48, 30)));
    assert_eq!(grid_for_surface(5.0, 5.0, 25.0, 25.0), Some((1, 1)));
    assert_eq!(
        grid_for_surface(1e9, 1e9, 1.0, 1.0),
        Some((MAX_GRID_COLUMNS, MAX_GRID_ROWS))
    );
    for invalid in [0.0_f32, -10.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert_eq!(grid_for_surface(invalid, 100.0, 10.0, 10.0), None);
        assert_eq!(grid_for_surface(100.0, invalid, 10.0, 10.0), None);
        assert_eq!(grid_for_surface(100.0, 100.0, invalid, 10.0), None);
        assert_eq!(grid_for_surface(100.0, 100.0, 10.0, invalid), None);
    }
    Ok(())
}
