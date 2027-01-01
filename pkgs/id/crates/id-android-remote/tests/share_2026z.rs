//! Integration tests for `id_android_remote::share`.
//!
//! Verifies `ShareKind` code/scope mappings, `share_frame` validation and
//! overflow protection, `shared_capability` decoding, and `parse_session_update`
//! handling of `invite` and nonfatal `delegation_failed` replies.

use id_android_remote::share::{
    MAX_FRIEND_NAME_CHARS, MAX_SHARE_HOURS, ShareKind, SharedCapability, share_frame,
    shared_capability,
};
use id_android_remote::{RemoteInputRefusal, RemoteSessionUpdate, parse_session_update};
use serde_json::json;

#[test]
fn share_kind_codes_and_scopes_match_contract() {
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
fn share_frame_validates_name_lifetime_and_expiry_overflow() {
    let max_name = "å".repeat(MAX_FRIEND_NAME_CHARS);
    let ok_min = share_frame(ShareKind::Watch, &format!("  {max_name}  "), 1, 500);
    assert_eq!(
        ok_min.ok(),
        Some(json!({
            "type": "attenuate",
            "name": max_name,
            "scopes": ["join"],
            "expires_at": 500 + 3_600_000_u64,
        }))
    );

    let ok_max = share_frame(ShareKind::PlayAndChat, "Grace", MAX_SHARE_HOURS, 0);
    assert_eq!(
        ok_max.ok(),
        Some(json!({
            "type": "attenuate",
            "name": "Grace",
            "scopes": ["join", "chat", "input"],
            "expires_at": MAX_SHARE_HOURS * 3_600_000_u64,
        }))
    );

    // Invalid names, zero/excess hours, and u64::MAX expiry overflow all fail locally.
    assert!(share_frame(ShareKind::Watch, "", 1, 0).is_err());
    assert!(share_frame(ShareKind::Watch, "   ", 1, 0).is_err());
    assert!(share_frame(ShareKind::Watch, "Ad\r\na", 1, 0).is_err());
    assert!(share_frame(ShareKind::Watch, "Ada\0", 1, 0).is_err());
    assert!(
        share_frame(
            ShareKind::Watch,
            &"x".repeat(MAX_FRIEND_NAME_CHARS + 1),
            1,
            0
        )
        .is_err()
    );
    assert!(share_frame(ShareKind::Watch, "Ada", 0, 0).is_err());
    assert!(share_frame(ShareKind::Watch, "Ada", MAX_SHARE_HOURS + 1, 0).is_err());
    assert!(share_frame(ShareKind::Watch, "Ada", 1, u64::MAX).is_err());
}

#[test]
fn shared_capability_and_nonfatal_delegation_failed_parse_cleanly() {
    let invite = json!({
        "type": "invite",
        "capability": "secret-token-123",
        "display_name": "Grace",
        "participant_id": 7
    });

    let parsed = shared_capability(&invite);
    assert_eq!(
        parsed.ok(),
        Some(SharedCapability {
            capability: "secret-token-123".to_owned(),
            display_name: "Grace".to_owned(),
        })
    );

    assert!(shared_capability(&json!({ "type": "view" })).is_err());
    assert!(
        shared_capability(&json!({ "type": "invite", "capability": "", "display_name": "A" }))
            .is_err()
    );
    assert!(shared_capability(&json!({ "type": "invite", "capability": "tok" })).is_err());

    let err_frame = json!({
        "type": "error",
        "code": "delegation_failed",
        "message": "session lacks delegate scope"
    });
    assert_eq!(
        parse_session_update(&err_frame).ok().flatten(),
        Some(RemoteSessionUpdate::InputRefused(RemoteInputRefusal {
            event: "share".to_owned(),
            reason: "session lacks delegate scope".to_owned(),
        }))
    );
}
