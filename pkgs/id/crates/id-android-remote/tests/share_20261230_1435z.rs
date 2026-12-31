//! Integration tests for `id_android_remote::share` (#32141).

use id_android_remote::check_client_frame;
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

    assert_eq!(ShareKind::Watch.scopes(), &["join"]);
    assert_eq!(ShareKind::Play.scopes(), &["join", "input"]);
    assert_eq!(ShareKind::PlayAndChat.scopes(), &["join", "chat", "input"]);
}

#[test]
fn share_frame_builds_contract_valid_attenuate_and_trims_name() {
    let now_ms = 1_700_000_000_000u64;
    let built = share_frame(ShareKind::PlayAndChat, "  Alice  ", 2, now_ms);
    assert!(built.is_ok());
    if let Ok(frame) = built {
        assert_eq!(frame["type"], "attenuate");
        assert_eq!(frame["name"], "Alice");
        assert_eq!(frame["scopes"], json!(["join", "chat", "input"]));
        assert_eq!(frame["expires_at"], now_ms + 2 * 3_600_000);
        assert_eq!(
            check_client_frame(&frame).ok().as_deref(),
            Some("attenuate")
        );
    }

    let max_name = "a".repeat(MAX_FRIEND_NAME_CHARS);
    assert!(share_frame(ShareKind::Watch, &max_name, MAX_SHARE_HOURS, 1_000).is_ok());
}

#[test]
fn share_frame_rejects_invalid_name_hours_and_overflow() {
    assert!(share_frame(ShareKind::Watch, "", 1, 1_000).is_err());
    assert!(share_frame(ShareKind::Watch, "   ", 1, 1_000).is_err());
    assert!(share_frame(ShareKind::Play, "line1\nline2", 1, 1_000).is_err());

    let too_long = "b".repeat(MAX_FRIEND_NAME_CHARS + 1);
    assert!(share_frame(ShareKind::Watch, &too_long, 1, 1_000).is_err());

    assert!(share_frame(ShareKind::Watch, "Bob", 0, 1_000).is_err());
    assert!(share_frame(ShareKind::Watch, "Bob", MAX_SHARE_HOURS + 1, 1_000).is_err());
    assert!(share_frame(ShareKind::Watch, "Bob", 1, u64::MAX).is_err());
}

#[test]
fn shared_capability_parses_invite_and_rejects_malformed() {
    let valid = json!({
        "type": "invite",
        "capability": "cap-secret-123",
        "display_name": "Alice",
    });
    assert_eq!(
        shared_capability(&valid).ok(),
        Some(SharedCapability {
            capability: "cap-secret-123".to_owned(),
            display_name: "Alice".to_owned(),
        })
    );

    assert!(
        shared_capability(&json!({
            "type": "view",
            "capability": "cap-secret-123",
            "display_name": "Alice",
        }))
        .is_err()
    );

    assert!(
        shared_capability(&json!({
            "type": "invite",
            "capability": "",
            "display_name": "Alice",
        }))
        .is_err()
    );

    assert!(
        shared_capability(&json!({
            "type": "invite",
            "capability": "cap-secret-123",
        }))
        .is_err()
    );
}
