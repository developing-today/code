//! Integration tests for `id_android_remote::share` (Refs #32141).

use std::error::Error;

use id_android_remote::share::{
    MAX_FRIEND_NAME_CHARS, MAX_SHARE_HOURS, ShareKind, SharedCapability, share_frame,
    shared_capability,
};
use serde_json::json;

#[test]
fn share_kind_codes_and_scopes_match_contract() {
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
fn share_frame_trims_validates_bounds_and_checks_expiry_overflow() -> Result<(), Box<dyn Error>> {
    let now_ms = 1_700_000_000_000u64;
    let frame = share_frame(ShareKind::PlayAndChat, "  Grace Hopper  ", 1, now_ms)?;
    assert_eq!(
        frame,
        json!({
            "type": "attenuate",
            "name": "Grace Hopper",
            "scopes": ["join", "chat", "input"],
            "expires_at": now_ms + 3_600_000,
        })
    );

    let max_len_name = "é".repeat(MAX_FRIEND_NAME_CHARS);
    let max_frame = share_frame(ShareKind::Watch, &max_len_name, MAX_SHARE_HOURS, 0)?;
    assert_eq!(
        max_frame.get("expires_at"),
        Some(&json!(MAX_SHARE_HOURS * 3_600_000))
    );

    let over_max_name = "é".repeat(MAX_FRIEND_NAME_CHARS + 1);
    assert!(share_frame(ShareKind::Watch, &over_max_name, 1, 0).is_err());

    assert!(share_frame(ShareKind::Watch, "", 1, 0).is_err());
    assert!(share_frame(ShareKind::Watch, "   \t  ", 1, 0).is_err());
    assert!(share_frame(ShareKind::Play, "line1\nline2", 1, 0).is_err());
    assert!(share_frame(ShareKind::Play, "bad\tname", 1, 0).is_err());
    assert!(share_frame(ShareKind::Play, "nul\0byte", 1, 0).is_err());

    assert!(share_frame(ShareKind::Play, "Ada", 0, now_ms).is_err());
    assert!(share_frame(ShareKind::Play, "Ada", MAX_SHARE_HOURS + 1, now_ms).is_err());
    assert!(share_frame(ShareKind::Play, "Ada", 1, u64::MAX).is_err());

    Ok(())
}

#[test]
fn shared_capability_extracts_invite_and_rejects_invalid_frames() -> Result<(), Box<dyn Error>> {
    let valid = json!({
        "type": "invite",
        "capability": "cap-secret-token-123",
        "display_name": "Grace",
        "participant_id": 7,
    });
    let parsed = shared_capability(&valid)?;
    assert_eq!(
        parsed,
        SharedCapability {
            capability: String::from("cap-secret-token-123"),
            display_name: String::from("Grace"),
        }
    );

    let serialized = serde_json::to_value(&parsed)?;
    assert_eq!(
        serialized,
        json!({
            "capability": "cap-secret-token-123",
            "display_name": "Grace",
        })
    );

    assert!(
        shared_capability(&json!({"type": "welcome", "capability": "x", "display_name": "A"}))
            .is_err()
    );
    assert!(
        shared_capability(&json!({"type": "invite", "capability": "", "display_name": "A"}))
            .is_err()
    );
    assert!(shared_capability(&json!({"type": "invite", "display_name": "A"})).is_err());
    assert!(shared_capability(&json!({"type": "invite", "capability": "x"})).is_err());

    Ok(())
}
