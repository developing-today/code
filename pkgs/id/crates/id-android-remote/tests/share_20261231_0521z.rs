//! Contract tests for `id_android_remote::share` (#32141).

use anyhow::Result;
use id_android_remote::share::{
    MAX_FRIEND_NAME_CHARS, MAX_SHARE_HOURS, ShareKind, SharedCapability, share_frame,
    shared_capability,
};
use serde_json::json;

#[test]
fn share_kind_codes_and_scopes_match_contract() {
    assert_eq!(ShareKind::from_code(0), Some(ShareKind::Watch));
    assert_eq!(ShareKind::from_code(1), Some(ShareKind::Play));
    assert_eq!(ShareKind::from_code(2), Some(ShareKind::PlayAndChat));
    assert_eq!(ShareKind::from_code(-1), None);
    assert_eq!(ShareKind::from_code(3), None);
    assert_eq!(ShareKind::from_code(i32::MAX), None);

    assert_eq!(ShareKind::Watch.scopes(), &["join"]);
    assert_eq!(ShareKind::Play.scopes(), &["join", "input"]);
    assert_eq!(ShareKind::PlayAndChat.scopes(), &["join", "chat", "input"]);
}

#[test]
fn share_frame_accepts_boundary_inputs_and_trims_name() -> Result<()> {
    let min_frame = share_frame(ShareKind::Watch, "  Ada  ", 1, 1_000)?;
    assert_eq!(
        min_frame,
        json!({
            "type": "attenuate",
            "name": "Ada",
            "scopes": ["join"],
            "expires_at": 1_000 + 3_600_000,
        })
    );

    let max_name = "é".repeat(MAX_FRIEND_NAME_CHARS);
    let max_frame = share_frame(ShareKind::PlayAndChat, &max_name, MAX_SHARE_HOURS, 500)?;
    assert_eq!(
        max_frame,
        json!({
            "type": "attenuate",
            "name": max_name,
            "scopes": ["join", "chat", "input"],
            "expires_at": 500 + MAX_SHARE_HOURS * 3_600_000,
        })
    );
    Ok(())
}

#[test]
fn share_frame_rejects_invalid_names_lifetimes_and_overflow() {
    assert!(share_frame(ShareKind::Watch, "", 24, 0).is_err());
    assert!(share_frame(ShareKind::Watch, "   \t  ", 24, 0).is_err());
    assert!(share_frame(ShareKind::Play, "Ada\nBob", 24, 0).is_err());
    assert!(share_frame(ShareKind::Play, "Ada\rBob", 24, 0).is_err());
    assert!(share_frame(ShareKind::Play, "Ada\0Bob", 24, 0).is_err());

    let too_long = "a".repeat(MAX_FRIEND_NAME_CHARS + 1);
    assert!(share_frame(ShareKind::Play, &too_long, 24, 0).is_err());

    assert!(share_frame(ShareKind::Watch, "Ada", 0, 1_000).is_err());
    assert!(share_frame(ShareKind::Watch, "Ada", MAX_SHARE_HOURS + 1, 1_000).is_err());
    assert!(share_frame(ShareKind::Watch, "Ada", 1, u64::MAX).is_err());
}

#[test]
fn shared_capability_parses_invite_and_rejects_malformed_frames() -> Result<()> {
    let invite = json!({
        "type": "invite",
        "capability": "cap-secret-token",
        "display_name": "Ada",
        "participant_id": 7,
    });
    let parsed = shared_capability(&invite)?;
    assert_eq!(
        parsed,
        SharedCapability {
            capability: String::from("cap-secret-token"),
            display_name: String::from("Ada"),
        }
    );

    assert!(
        shared_capability(&json!({"type": "view", "capability": "x", "display_name": "Ada"}))
            .is_err()
    );
    assert!(
        shared_capability(&json!({"type": "invite", "capability": "", "display_name": "Ada"}))
            .is_err()
    );
    assert!(shared_capability(&json!({"type": "invite", "display_name": "Ada"})).is_err());
    assert!(shared_capability(&json!({"type": "invite", "capability": "x"})).is_err());
    assert!(
        shared_capability(&json!({"type": "invite", "capability": 123, "display_name": "Ada"}))
            .is_err()
    );
    Ok(())
}
