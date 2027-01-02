//! Contract tests for `id_android_remote::share` attenuated invite frames (Refs #32141).

use id_android_remote::share::{
    MAX_FRIEND_NAME_CHARS, MAX_SHARE_HOURS, ShareKind, SharedCapability, share_frame,
    shared_capability,
};
use serde_json::json;

#[test]
fn share_kind_codes_and_scopes_match_android_bridge_contract() {
    assert_eq!(ShareKind::from_code(0), Some(ShareKind::Watch));
    assert_eq!(ShareKind::from_code(1), Some(ShareKind::Play));
    assert_eq!(ShareKind::from_code(2), Some(ShareKind::PlayAndChat));
    for invalid in [-1, 3, 99, i32::MIN, i32::MAX] {
        assert_eq!(ShareKind::from_code(invalid), None);
    }

    assert_eq!(ShareKind::Watch.scopes(), &["join"]);
    assert_eq!(ShareKind::Play.scopes(), &["join", "input"]);
    assert_eq!(ShareKind::PlayAndChat.scopes(), &["join", "chat", "input"]);
}

#[test]
fn share_frame_trims_name_computes_expiry_and_accepts_bounds() -> anyhow::Result<()> {
    let min_frame = share_frame(ShareKind::Watch, "  Ada  ", 1, 5_000)?;
    assert_eq!(
        min_frame,
        json!({
            "type": "attenuate",
            "name": "Ada",
            "scopes": ["join"],
            "expires_at": 5_000 + 3_600_000,
        })
    );

    let max_name = "a".repeat(MAX_FRIEND_NAME_CHARS);
    let max_frame = share_frame(ShareKind::PlayAndChat, &max_name, MAX_SHARE_HOURS, 10)?;
    assert_eq!(max_frame["type"], "attenuate");
    assert_eq!(max_frame["name"], max_name);
    assert_eq!(max_frame["scopes"], json!(["join", "chat", "input"]));
    assert_eq!(max_frame["expires_at"], 10 + MAX_SHARE_HOURS * 3_600_000);
    Ok(())
}

#[test]
fn share_frame_rejects_empty_control_oversize_lifetime_and_overflow() {
    assert!(share_frame(ShareKind::Play, "", 1, 0).is_err());
    assert!(share_frame(ShareKind::Play, "   \t ", 1, 0).is_err());
    assert!(share_frame(ShareKind::Play, "Ada\nLovelace", 1, 0).is_err());
    assert!(share_frame(ShareKind::Play, "Ada\0", 1, 0).is_err());

    let too_long = "z".repeat(MAX_FRIEND_NAME_CHARS + 1);
    assert!(share_frame(ShareKind::Play, &too_long, 1, 0).is_err());

    assert!(share_frame(ShareKind::Watch, "Ada", 0, 1_000).is_err());
    assert!(share_frame(ShareKind::Watch, "Ada", MAX_SHARE_HOURS + 1, 1_000).is_err());
    assert!(share_frame(ShareKind::Watch, "Ada", 1, u64::MAX).is_err());
}

#[test]
fn shared_capability_parses_invite_serializes_and_rejects_malformed_frames() -> anyhow::Result<()> {
    let invite = json!({
        "type": "invite",
        "capability": "cap-secret-token",
        "display_name": "Grace",
        "participant_id": 7,
    });
    let parsed = shared_capability(&invite)?;
    assert_eq!(
        parsed,
        SharedCapability {
            capability: "cap-secret-token".to_owned(),
            display_name: "Grace".to_owned(),
        }
    );
    let serialized = serde_json::to_value(&parsed)?;
    assert_eq!(
        serialized,
        json!({
            "capability": "cap-secret-token",
            "display_name": "Grace",
        })
    );

    for invalid in [
        json!({ "type": "attenuate", "capability": "c", "display_name": "Grace" }),
        json!({ "type": "invite", "capability": "", "display_name": "Grace" }),
        json!({ "type": "invite", "display_name": "Grace" }),
        json!({ "type": "invite", "capability": "c" }),
        json!({ "type": "invite", "capability": 42, "display_name": "Grace" }),
        json!({ "type": "invite", "capability": "c", "display_name": 42 }),
    ] {
        assert!(
            shared_capability(&invalid).is_err(),
            "expected error for invalid invite frame: {invalid}"
        );
    }
    Ok(())
}
