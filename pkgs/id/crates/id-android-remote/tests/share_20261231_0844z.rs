#![forbid(unsafe_code)]
//! Integration tests for `id_android_remote::share` (#32141).
//!
//! Covers `ShareKind` code/scope mappings, `share_frame` trimming, exact
//! character/hour boundary acceptance, input/control/overflow rejection, and
//! `shared_capability` invite frame parsing and validation.

use id_android_remote::share::{
    MAX_FRIEND_NAME_CHARS, MAX_SHARE_HOURS, ShareKind, SharedCapability, share_frame,
    shared_capability,
};
use serde_json::json;

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn share_kind_codes_and_scopes_are_complete_and_bounded() {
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
fn share_frame_accepts_trimmed_unicode_boundaries_and_exact_hour_limits() -> TestResult {
    let max_name = "é".repeat(MAX_FRIEND_NAME_CHARS);
    let padded = format!("  {max_name}  ");
    let min_frame = share_frame(ShareKind::Watch, &padded, 1, 10_000)?;
    assert_eq!(
        min_frame,
        json!({
            "type": "attenuate",
            "name": max_name,
            "scopes": ["join"],
            "expires_at": 10_000 + 3_600_000,
        })
    );

    let max_frame = share_frame(ShareKind::PlayAndChat, "Grace", MAX_SHARE_HOURS, 5_000)?;
    assert_eq!(
        max_frame,
        json!({
            "type": "attenuate",
            "name": "Grace",
            "scopes": ["join", "chat", "input"],
            "expires_at": 5_000 + MAX_SHARE_HOURS * 3_600_000,
        })
    );
    Ok(())
}

#[test]
fn share_frame_rejects_invalid_names_control_bytes_hours_and_expiry_overflow() {
    assert!(share_frame(ShareKind::Watch, "", 1, 0).is_err());
    assert!(share_frame(ShareKind::Watch, "   \t  ", 1, 0).is_err());
    assert!(share_frame(ShareKind::Play, "Ada\nLovelace", 1, 0).is_err());
    assert!(share_frame(ShareKind::Play, "Ada\rLovelace", 1, 0).is_err());
    assert!(share_frame(ShareKind::Play, "Ada\tLovelace", 1, 0).is_err());
    assert!(share_frame(ShareKind::Play, "Ada\0Lovelace", 1, 0).is_err());

    let too_long = "a".repeat(MAX_FRIEND_NAME_CHARS + 1);
    assert!(share_frame(ShareKind::Watch, &too_long, 1, 0).is_err());

    assert!(share_frame(ShareKind::Watch, "Ada", 0, 0).is_err());
    assert!(share_frame(ShareKind::Watch, "Ada", MAX_SHARE_HOURS + 1, 0).is_err());
    assert!(share_frame(ShareKind::Watch, "Ada", 1, u64::MAX).is_err());
}

#[test]
fn shared_capability_extracts_valid_invite_and_rejects_malformed_replies() -> TestResult {
    let valid = json!({
        "type": "invite",
        "capability": "cap-secret-token",
        "display_name": "Grace",
        "participant_id": 7
    });
    let parsed = shared_capability(&valid)?;
    assert_eq!(
        parsed,
        SharedCapability {
            capability: "cap-secret-token".to_string(),
            display_name: "Grace".to_string(),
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

    assert!(
        shared_capability(&json!({"type": "ack", "capability": "c", "display_name": "A"})).is_err()
    );
    assert!(
        shared_capability(&json!({"type": "invite", "capability": "", "display_name": "A"}))
            .is_err()
    );
    assert!(shared_capability(&json!({"type": "invite", "display_name": "A"})).is_err());
    assert!(
        shared_capability(&json!({"type": "invite", "capability": 123, "display_name": "A"}))
            .is_err()
    );
    assert!(shared_capability(&json!({"type": "invite", "capability": "c"})).is_err());
    assert!(
        shared_capability(&json!({"type": "invite", "capability": "c", "display_name": 42}))
            .is_err()
    );
    Ok(())
}
