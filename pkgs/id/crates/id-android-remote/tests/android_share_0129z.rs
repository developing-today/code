//! Integration tests for `id_android_remote::share` (#32141).

use serde_json::json;

use id_android_remote::share::{
    MAX_FRIEND_NAME_CHARS, MAX_SHARE_HOURS, ShareKind, SharedCapability, share_frame,
    shared_capability,
};

#[test]
fn share_kind_codes_and_scopes_match_android_contract() {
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
fn share_frame_validates_unicode_length_bounds_and_expiry_math() -> anyhow::Result<()> {
    assert_eq!(MAX_FRIEND_NAME_CHARS, 64);
    assert_eq!(MAX_SHARE_HOURS, 168);

    // 64 multi-byte Unicode characters (more than 64 UTF-8 bytes) are valid.
    let unicode_64 = "é".repeat(MAX_FRIEND_NAME_CHARS);
    let padded = format!("  {unicode_64}  ");
    let f_min = share_frame(ShareKind::Watch, &padded, 1, 10_000)?;
    assert_eq!(f_min["type"], "attenuate");
    assert_eq!(f_min["name"], unicode_64);
    assert_eq!(f_min["scopes"], json!(["join"]));
    assert_eq!(f_min["expires_at"], 10_000 + 3_600_000);

    // Exact MAX_SHARE_HOURS succeeds.
    let f_max = share_frame(ShareKind::PlayAndChat, "Grace", MAX_SHARE_HOURS, 500)?;
    assert_eq!(f_max["scopes"], json!(["join", "chat", "input"]));
    assert_eq!(f_max["expires_at"], 500 + MAX_SHARE_HOURS * 3_600_000);

    // Invalid names: empty, whitespace, control characters, or 65 chars.
    assert!(share_frame(ShareKind::Watch, "", 1, 0).is_err());
    assert!(share_frame(ShareKind::Watch, "   ", 1, 0).is_err());
    assert!(share_frame(ShareKind::Watch, "Ada\nLovelace", 1, 0).is_err());
    assert!(share_frame(ShareKind::Watch, "Ada\rLovelace", 1, 0).is_err());
    assert!(share_frame(ShareKind::Watch, "Ada\tLovelace", 1, 0).is_err());
    assert!(share_frame(ShareKind::Watch, "Ada\0", 1, 0).is_err());
    assert!(
        share_frame(
            ShareKind::Watch,
            &"é".repeat(MAX_FRIEND_NAME_CHARS + 1),
            1,
            0
        )
        .is_err()
    );

    // Invalid lifetimes and u64 expiry overflow.
    assert!(share_frame(ShareKind::Play, "Ada", 0, 0).is_err());
    assert!(share_frame(ShareKind::Play, "Ada", MAX_SHARE_HOURS + 1, 0).is_err());
    assert!(share_frame(ShareKind::Play, "Ada", 1, u64::MAX).is_err());
    Ok(())
}

#[test]
fn shared_capability_parses_invite_and_rejects_incomplete_replies() -> anyhow::Result<()> {
    let invite = json!({
        "type": "invite",
        "capability": "cap-secret-123",
        "display_name": "Grace",
        "participant_id": 7,
    });
    let cap = shared_capability(&invite)?;
    assert_eq!(
        cap,
        SharedCapability {
            capability: "cap-secret-123".to_owned(),
            display_name: "Grace".to_owned(),
        }
    );
    let serialized = serde_json::to_value(&cap)?;
    assert_eq!(serialized["display_name"], "Grace");

    let bad_replies = [
        json!({"type": "welcome", "capability": "c", "display_name": "Grace"}),
        json!({"type": "invite", "capability": "", "display_name": "Grace"}),
        json!({"type": "invite", "display_name": "Grace"}),
        json!({"type": "invite", "capability": "c"}),
    ];
    for frame in bad_replies {
        assert!(shared_capability(&frame).is_err());
    }
    Ok(())
}
