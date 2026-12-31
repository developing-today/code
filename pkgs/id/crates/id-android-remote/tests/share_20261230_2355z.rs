//! Integration tests for `id_android_remote::share` (Refs #32141).

use anyhow::Result;
use id_android_remote::share::{
    MAX_FRIEND_NAME_CHARS, MAX_SHARE_HOURS, ShareKind, SharedCapability, share_frame,
    shared_capability,
};
use serde_json::json;

#[test]
fn share_kind_codes_and_scopes_match_android_contract() {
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
fn share_frame_validates_name_lifetime_overflow_and_trims_whitespace() -> Result<()> {
    let now_ms = 1_700_000_000_000_u64;
    let frame = share_frame(ShareKind::PlayAndChat, "  Alex  ", 2, now_ms)?;
    assert_eq!(
        frame,
        json!({
            "type": "attenuate",
            "name": "Alex",
            "scopes": ["join", "chat", "input"],
            "expires_at": now_ms + 2 * 3_600_000,
        })
    );

    // Exact boundary: 64 multi-byte Unicode characters and MAX_SHARE_HOURS (168h).
    let max_name = "\u{00e9}".repeat(MAX_FRIEND_NAME_CHARS);
    let max_frame = share_frame(ShareKind::Watch, &max_name, MAX_SHARE_HOURS, now_ms)?;
    assert_eq!(max_frame["name"].as_str(), Some(max_name.as_str()));
    assert_eq!(
        max_frame["expires_at"].as_u64(),
        Some(now_ms + MAX_SHARE_HOURS * 3_600_000)
    );

    // Rejected inputs: blank, control chars, >64 chars, 0h, >168h, expiry overflow.
    assert!(share_frame(ShareKind::Watch, "   ", 1, now_ms).is_err());
    assert!(share_frame(ShareKind::Watch, "Alex\nBob", 1, now_ms).is_err());
    assert!(share_frame(ShareKind::Watch, "Alex\rBob", 1, now_ms).is_err());
    let over_name = "x".repeat(MAX_FRIEND_NAME_CHARS + 1);
    assert!(share_frame(ShareKind::Play, &over_name, 1, now_ms).is_err());
    assert!(share_frame(ShareKind::Play, "Alex", 0, now_ms).is_err());
    assert!(share_frame(ShareKind::Play, "Alex", MAX_SHARE_HOURS + 1, now_ms).is_err());
    assert!(share_frame(ShareKind::Play, "Alex", 1, u64::MAX).is_err());
    Ok(())
}

#[test]
fn shared_capability_parses_valid_invite_and_rejects_malformed_frames() -> Result<()> {
    let valid = json!({
        "type": "invite",
        "capability": "cap-secret-token-123",
        "display_name": "Alex",
    });
    assert_eq!(
        shared_capability(&valid)?,
        SharedCapability {
            capability: "cap-secret-token-123".to_owned(),
            display_name: "Alex".to_owned(),
        }
    );

    // Wrong frame type.
    assert!(
        shared_capability(&json!({
            "type": "attenuate",
            "capability": "cap-secret",
            "display_name": "Alex",
        }))
        .is_err()
    );
    // Empty or missing capability.
    assert!(
        shared_capability(&json!({
            "type": "invite",
            "capability": "",
            "display_name": "Alex",
        }))
        .is_err()
    );
    assert!(
        shared_capability(&json!({
            "type": "invite",
            "display_name": "Alex",
        }))
        .is_err()
    );
    // Missing display_name.
    assert!(
        shared_capability(&json!({
            "type": "invite",
            "capability": "cap-secret",
        }))
        .is_err()
    );
    Ok(())
}
