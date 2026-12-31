//! Integration tests for `id_android_remote::share` covering `ShareKind`
//! code/scope mappings, `share_frame` Unicode/boundary/overflow validation,
//! and `shared_capability` invite parsing and serialization.
//!
//! Refs #32141.

use id_android_remote::share::{
    MAX_FRIEND_NAME_CHARS, MAX_SHARE_HOURS, ShareKind, SharedCapability, share_frame,
    shared_capability,
};
use serde_json::{Value, json};

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn share_kind_codes_and_scopes_cover_all_variants_and_extremes() {
    assert_eq!(ShareKind::from_code(0), Some(ShareKind::Watch));
    assert_eq!(ShareKind::from_code(1), Some(ShareKind::Play));
    assert_eq!(ShareKind::from_code(2), Some(ShareKind::PlayAndChat));

    for invalid in [i32::MIN, -2, -1, 3, 42, i32::MAX] {
        assert_eq!(ShareKind::from_code(invalid), None);
    }

    assert_eq!(ShareKind::Watch.scopes(), &["join"]);
    assert_eq!(ShareKind::Play.scopes(), &["join", "input"]);
    assert_eq!(ShareKind::PlayAndChat.scopes(), &["join", "chat", "input"]);
}

#[test]
fn share_frame_accepts_unicode_and_exact_boundary_values() -> TestResult {
    // 64 multi-byte Unicode characters (within MAX_FRIEND_NAME_CHARS by char count).
    let unicode_name = "\u{00E9}".repeat(MAX_FRIEND_NAME_CHARS);
    let padded = format!("  {unicode_name}  ");
    let frame = share_frame(ShareKind::Watch, &padded, 1, 0)?;
    assert_eq!(frame.get("type").and_then(Value::as_str), Some("attenuate"));
    assert_eq!(
        frame.get("name").and_then(Value::as_str),
        Some(unicode_name.as_str())
    );
    assert_eq!(frame.get("scopes"), Some(&json!(["join"])));
    assert_eq!(
        frame.get("expires_at").and_then(Value::as_u64),
        Some(3_600_000)
    );

    // Exact maximum lifetime MAX_SHARE_HOURS (168h) with PlayAndChat scopes.
    let now_ms = 1_750_000_000_000_u64;
    let max_frame = share_frame(ShareKind::PlayAndChat, "Jordan", MAX_SHARE_HOURS, now_ms)?;
    assert_eq!(
        max_frame.get("scopes"),
        Some(&json!(["join", "chat", "input"]))
    );
    assert_eq!(
        max_frame.get("expires_at").and_then(Value::as_u64),
        Some(now_ms + MAX_SHARE_HOURS * 3_600_000)
    );
    Ok(())
}

#[test]
fn share_frame_rejects_control_chars_length_hours_and_overflow() {
    // Empty or whitespace-only names.
    assert!(share_frame(ShareKind::Play, "", 2, 100).is_err());
    assert!(share_frame(ShareKind::Play, "   \t  ", 2, 100).is_err());

    // Embedded control characters inside an otherwise valid name.
    for bad_name in [
        "Ada\nLovelace",
        "Ada\rLovelace",
        "Ada\tLovelace",
        "Ada\u{0007}",
    ] {
        assert!(share_frame(ShareKind::Watch, bad_name, 1, 100).is_err());
    }

    // One character past MAX_FRIEND_NAME_CHARS.
    let too_long = "a".repeat(MAX_FRIEND_NAME_CHARS + 1);
    assert!(share_frame(ShareKind::Watch, &too_long, 1, 100).is_err());

    // Out-of-range share durations.
    assert!(share_frame(ShareKind::Play, "Ada", 0, 100).is_err());
    assert!(share_frame(ShareKind::Play, "Ada", MAX_SHARE_HOURS + 1, 100).is_err());

    // Expiry timestamp overflow at u64::MAX.
    assert!(share_frame(ShareKind::Watch, "Ada", 1, u64::MAX).is_err());
    assert!(share_frame(ShareKind::Watch, "Ada", 1, u64::MAX - 10).is_err());
}

#[test]
fn shared_capability_parses_invite_and_serializes_cleanly() -> TestResult {
    let invite = json!({
        "type": "invite",
        "capability": "cap-attenuated-secret-token",
        "display_name": "Sam",
        "participant_id": 9,
        "extra_ignored": true
    });
    let parsed = shared_capability(&invite)?;
    assert_eq!(
        parsed,
        SharedCapability {
            capability: "cap-attenuated-secret-token".to_owned(),
            display_name: "Sam".to_owned(),
        }
    );

    let serialized = serde_json::to_value(&parsed)?;
    assert_eq!(
        serialized,
        json!({
            "capability": "cap-attenuated-secret-token",
            "display_name": "Sam"
        })
    );
    Ok(())
}

#[test]
fn shared_capability_rejects_malformed_or_incomplete_frames() {
    let invalid_frames = [
        json!({"type": "screen", "capability": "cap", "display_name": "Sam"}),
        json!({"capability": "cap", "display_name": "Sam"}),
        json!({"type": "invite", "display_name": "Sam"}),
        json!({"type": "invite", "capability": "", "display_name": "Sam"}),
        json!({"type": "invite", "capability": 12345, "display_name": "Sam"}),
        json!({"type": "invite", "capability": "cap"}),
        json!({"type": "invite", "capability": "cap", "display_name": 42}),
    ];

    for frame in invalid_frames {
        assert!(shared_capability(&frame).is_err());
    }
}
