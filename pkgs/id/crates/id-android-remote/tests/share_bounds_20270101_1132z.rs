//! Contract and bounds tests for `id_android_remote::share`.
//!
//! Covers `ShareKind` code/scope mappings, `share_frame` validation (blank,
//! control chars, exact 64-char cap, 1..=168 hour bounds, expiry overflow),
//! and `shared_capability` parsing/rejection rules.

use id_android_remote::share::{
    MAX_FRIEND_NAME_CHARS, MAX_SHARE_HOURS, ShareKind, SharedCapability, share_frame,
    shared_capability,
};
use serde_json::json;

#[test]
fn share_kind_codes_and_scopes() {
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
fn share_frame_bounds_and_overflow_rejection() {
    assert_eq!(MAX_FRIEND_NAME_CHARS, 64);
    assert_eq!(MAX_SHARE_HOURS, 168);

    // Exact lower and upper valid boundaries.
    let exact_name = "a".repeat(MAX_FRIEND_NAME_CHARS);
    let min_frame = match share_frame(ShareKind::Watch, &format!(" {exact_name} "), 1, 100) {
        Ok(f) => f,
        Err(err) => {
            assert!(err.to_string().is_empty(), "unexpected error: {err:#}");
            return;
        }
    };
    assert_eq!(
        min_frame,
        json!({
            "type": "attenuate",
            "name": exact_name,
            "scopes": ["join"],
            "expires_at": 100 + 3_600_000,
        })
    );

    let max_frame = match share_frame(ShareKind::PlayAndChat, "Sam", MAX_SHARE_HOURS, 0) {
        Ok(f) => f,
        Err(err) => {
            assert!(err.to_string().is_empty(), "unexpected error: {err:#}");
            return;
        }
    };
    assert_eq!(
        max_frame["expires_at"].as_u64(),
        Some(MAX_SHARE_HOURS * 3_600_000)
    );

    // Reject blank, control characters, >64 chars, 0 hours, >168 hours, and overflow.
    assert!(share_frame(ShareKind::Watch, "", 1, 0).is_err());
    assert!(share_frame(ShareKind::Watch, " ", 1, 0).is_err());
    assert!(share_frame(ShareKind::Watch, "Ada\nLovelace", 1, 0).is_err());
    assert!(share_frame(ShareKind::Watch, "Ada\t", 1, 0).is_err());
    assert!(share_frame(ShareKind::Watch, &"x".repeat(MAX_FRIEND_NAME_CHARS + 1), 1, 0).is_err());
    assert!(share_frame(ShareKind::Watch, "Ada", 0, 0).is_err());
    assert!(share_frame(ShareKind::Watch, "Ada", MAX_SHARE_HOURS + 1, 0).is_err());
    assert!(share_frame(ShareKind::Watch, "Ada", 1, u64::MAX).is_err());
}

#[test]
fn shared_capability_parsing_and_serialization() {
    let valid = json!({
        "type": "invite",
        "capability": "cap-secret-token",
        "display_name": "Ada",
    });
    let parsed = match shared_capability(&valid) {
        Ok(c) => c,
        Err(err) => {
            assert!(err.to_string().is_empty(), "unexpected error: {err:#}");
            return;
        }
    };
    assert_eq!(
        parsed,
        SharedCapability {
            capability: "cap-secret-token".to_string(),
            display_name: "Ada".to_string(),
        }
    );
    let serialized = match serde_json::to_value(&parsed) {
        Ok(v) => v,
        Err(err) => {
            assert!(err.to_string().is_empty(), "unexpected json error: {err}");
            return;
        }
    };
    assert_eq!(
        serialized,
        json!({
            "capability": "cap-secret-token",
            "display_name": "Ada",
        })
    );

    // Reject wrong type, empty/missing capability, missing display_name.
    assert!(shared_capability(&json!({"type": "error", "capability": "c", "display_name": "Ada"})).is_err());
    assert!(shared_capability(&json!({"type": "invite", "capability": "", "display_name": "Ada"})).is_err());
    assert!(shared_capability(&json!({"type": "invite", "display_name": "Ada"})).is_err());
    assert!(shared_capability(&json!({"type": "invite", "capability": "c"})).is_err());
}
