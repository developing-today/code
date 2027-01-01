//! Integration contract tests for [`id_android_remote::share`] attenuate frame
//! validation, share-kind scope mapping, and invite reply parsing (#32141).

use anyhow::Result;
use id_android_remote::share::{
    MAX_FRIEND_NAME_CHARS, MAX_SHARE_HOURS, ShareKind, SharedCapability, share_frame,
    shared_capability,
};
use serde_json::json;

#[test]
fn share_kind_codes_and_scopes_match_android_bridge_contract() {
    assert_eq!(ShareKind::from_code(-1), None);
    assert_eq!(ShareKind::from_code(0), Some(ShareKind::Watch));
    assert_eq!(ShareKind::from_code(1), Some(ShareKind::Play));
    assert_eq!(ShareKind::from_code(2), Some(ShareKind::PlayAndChat));
    assert_eq!(ShareKind::from_code(3), None);

    assert_eq!(ShareKind::Watch.scopes(), &["join"]);
    assert_eq!(ShareKind::Play.scopes(), &["join", "input"]);
    assert_eq!(ShareKind::PlayAndChat.scopes(), &["join", "chat", "input"]);
}

#[test]
fn share_frame_validates_name_bounds_lifetime_and_overflow() -> Result<()> {
    let max_name = "a".repeat(MAX_FRIEND_NAME_CHARS);
    let min_frame = share_frame(ShareKind::Watch, &format!("  {max_name}  "), 1, 5_000)?;
    assert_eq!(
        min_frame,
        json!({
            "type": "attenuate",
            "name": max_name,
            "scopes": ["join"],
            "expires_at": 5_000_u64 + 3_600_000_u64,
        })
    );

    let max_frame = share_frame(ShareKind::PlayAndChat, "Grace", MAX_SHARE_HOURS, 10_000)?;
    assert_eq!(
        max_frame,
        json!({
            "type": "attenuate",
            "name": "Grace",
            "scopes": ["join", "chat", "input"],
            "expires_at": 10_000_u64 + MAX_SHARE_HOURS * 3_600_000_u64,
        })
    );

    assert!(share_frame(ShareKind::Play, "", 1, 0).is_err());
    assert!(share_frame(ShareKind::Play, "   ", 1, 0).is_err());
    assert!(share_frame(ShareKind::Play, "Ada\nLovelace", 1, 0).is_err());
    assert!(share_frame(ShareKind::Play, "Ada\tLovelace", 1, 0).is_err());
    assert!(
        share_frame(
            ShareKind::Play,
            &"b".repeat(MAX_FRIEND_NAME_CHARS + 1),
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
fn shared_capability_parses_invite_replies_and_rejects_malformed_frames() -> Result<()> {
    let valid = json!({
        "type": "invite",
        "capability": "cap-demo-01",
        "display_name": "Grace",
        "participant_id": 7,
    });
    let parsed = shared_capability(&valid)?;
    assert_eq!(
        parsed,
        SharedCapability {
            capability: String::from("cap-demo-01"),
            display_name: String::from("Grace"),
        }
    );
    assert_eq!(
        serde_json::to_value(&parsed)?,
        json!({
            "capability": "cap-demo-01",
            "display_name": "Grace",
        })
    );

    assert!(
        shared_capability(&json!({"type": "pong", "capability": "c", "display_name": "Ada"}))
            .is_err()
    );
    assert!(
        shared_capability(&json!({"type": "invite", "capability": "", "display_name": "Ada"}))
            .is_err()
    );
    assert!(shared_capability(&json!({"type": "invite", "display_name": "Ada"})).is_err());
    assert!(shared_capability(&json!({"type": "invite", "capability": "c"})).is_err());
    Ok(())
}
