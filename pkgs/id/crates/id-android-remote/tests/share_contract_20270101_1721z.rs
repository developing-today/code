//! Contract tests for `id_android_remote::share` (Refs #32141).
//!
//! Pins `MAX_FRIEND_NAME_CHARS`, `MAX_SHARE_HOURS`, `ShareKind`
//! code/scope mapping, `share_frame` validation and expiry math,
//! and `shared_capability` invite parsing.

use id_android_remote::share::{
    MAX_FRIEND_NAME_CHARS, MAX_SHARE_HOURS, ShareKind, SharedCapability, share_frame,
    shared_capability,
};
use serde_json::json;

#[test]
fn share_constants_and_kind_mapping_contract() {
    assert_eq!(MAX_FRIEND_NAME_CHARS, 64);
    assert_eq!(MAX_SHARE_HOURS, 168);
    assert_eq!(ShareKind::from_code(0), Some(ShareKind::Watch));
    assert_eq!(ShareKind::from_code(1), Some(ShareKind::Play));
    assert_eq!(ShareKind::from_code(2), Some(ShareKind::PlayAndChat));
    assert_eq!(ShareKind::from_code(-1), None);
    assert_eq!(ShareKind::from_code(3), None);
    assert_eq!(ShareKind::Watch.scopes(), ["join"]);
    assert_eq!(ShareKind::Play.scopes(), ["join", "input"]);
    assert_eq!(ShareKind::PlayAndChat.scopes(), ["join", "chat", "input"]);
}

#[test]
fn share_frame_trims_name_and_computes_expiry() {
    let frame = share_frame(ShareKind::PlayAndChat, "  Grace  ", 12, 5_000);
    assert!(frame.is_ok());
    if let Ok(frame) = frame {
        assert_eq!(
            frame,
            json!({
                "type": "attenuate",
                "name": "Grace",
                "scopes": ["join", "chat", "input"],
                "expires_at": 5_000 + 12 * 3_600_000,
            })
        );
    }
}

#[test]
fn share_frame_rejects_invalid_name_hours_and_overflow() {
    assert!(share_frame(ShareKind::Watch, "", 1, 0).is_err());
    assert!(share_frame(ShareKind::Watch, "   ", 1, 0).is_err());
    assert!(share_frame(ShareKind::Watch, "a\nb", 1, 0).is_err());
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
fn shared_capability_parses_invite_and_rejects_bad_replies() {
    let ok = shared_capability(&json!({
        "type": "invite",
        "capability": "cap-secret",
        "display_name": "Grace",
    }));
    assert!(ok.is_ok());
    if let Ok(cap) = ok {
        assert_eq!(
            cap,
            SharedCapability {
                capability: "cap-secret".to_owned(),
                display_name: "Grace".to_owned(),
            }
        );
    }
    assert!(shared_capability(&json!({"type": "error"})).is_err());
    assert!(
        shared_capability(&json!({"type": "invite", "capability": "", "display_name": "A"}))
            .is_err()
    );
    assert!(shared_capability(&json!({"type": "invite", "capability": "c"})).is_err());
}
