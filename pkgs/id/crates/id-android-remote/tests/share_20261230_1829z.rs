//! Integration tests for `id_android_remote::share` covering `ShareKind`
//! code/scope mappings, `share_frame` validation and expiry arithmetic, and
//! `shared_capability` invite-reply parsing for the Android shell.
//!
//! Refs #32141.

use id_android_remote::share::{
    MAX_FRIEND_NAME_CHARS, MAX_SHARE_HOURS, ShareKind, SharedCapability, share_frame,
    shared_capability,
};
use serde_json::{Value, json};

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn share_kind_code_and_scope_mappings() {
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
fn share_frame_builds_trimmed_attenuate_with_exact_expiry() -> TestResult {
    let now_ms = 1_700_000_000_000_u64;
    let frame = share_frame(ShareKind::PlayAndChat, "  Sam  ", 2, now_ms)?;
    assert_eq!(frame.get("type").and_then(Value::as_str), Some("attenuate"));
    assert_eq!(frame.get("name").and_then(Value::as_str), Some("Sam"));
    assert_eq!(
        frame.get("expires_at").and_then(Value::as_u64),
        Some(now_ms + 2 * 3_600_000)
    );
    let scopes: Vec<&str> = frame
        .get("scopes")
        .and_then(Value::as_array)
        .ok_or("missing scopes array")?
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert_eq!(scopes, vec!["join", "chat", "input"]);

    // Boundary: exact MAX_FRIEND_NAME_CHARS and MAX_SHARE_HOURS succeed.
    let max_name = "x".repeat(MAX_FRIEND_NAME_CHARS);
    let max_frame = share_frame(ShareKind::Watch, &max_name, MAX_SHARE_HOURS, 1000)?;
    assert_eq!(
        max_frame.get("expires_at").and_then(Value::as_u64),
        Some(1000 + MAX_SHARE_HOURS * 3_600_000)
    );
    Ok(())
}

#[test]
fn share_frame_rejects_invalid_names_hours_and_overflow() {
    assert!(share_frame(ShareKind::Watch, "", 1, 1000).is_err());
    assert!(share_frame(ShareKind::Watch, "   ", 1, 1000).is_err());
    assert!(share_frame(ShareKind::Watch, "line1\nline2", 1, 1000).is_err());
    let too_long = "a".repeat(MAX_FRIEND_NAME_CHARS + 1);
    assert!(share_frame(ShareKind::Watch, &too_long, 1, 1000).is_err());
    assert!(share_frame(ShareKind::Play, "Sam", 0, 1000).is_err());
    assert!(share_frame(ShareKind::Play, "Sam", MAX_SHARE_HOURS + 1, 1000).is_err());
    assert!(share_frame(ShareKind::Play, "Sam", 1, u64::MAX).is_err());
}

#[test]
fn shared_capability_parses_invite_and_rejects_malformed_replies() -> TestResult {
    let valid = json!({
        "type": "invite",
        "capability": "cap-secret-token",
        "display_name": "Sam"
    });
    let cap = shared_capability(&valid)?;
    assert_eq!(
        cap,
        SharedCapability {
            capability: "cap-secret-token".to_owned(),
            display_name: "Sam".to_owned(),
        }
    );

    let serialized = serde_json::to_value(&cap)?;
    assert_eq!(
        serialized.get("capability").and_then(Value::as_str),
        Some("cap-secret-token")
    );
    assert_eq!(
        serialized.get("display_name").and_then(Value::as_str),
        Some("Sam")
    );

    assert!(
        shared_capability(&json!({"type": "attenuate", "capability": "c", "display_name": "n"}))
            .is_err()
    );
    assert!(
        shared_capability(&json!({"type": "invite", "capability": "", "display_name": "n"}))
            .is_err()
    );
    assert!(shared_capability(&json!({"type": "invite", "display_name": "n"})).is_err());
    assert!(shared_capability(&json!({"type": "invite", "capability": "c"})).is_err());
    Ok(())
}
