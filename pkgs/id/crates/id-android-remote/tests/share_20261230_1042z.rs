//! Integration tests for `id_android_remote::share` world-sharing frame
//! construction, input bounds, and invite reply parsing (Refs #32141).

use id_android_remote::share::{
    MAX_FRIEND_NAME_CHARS, MAX_SHARE_HOURS, ShareKind, SharedCapability, share_frame,
    shared_capability,
};
use serde_json::json;

#[test]
fn share_kind_codes_and_scopes_cover_all_variants() {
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
fn share_frame_trims_name_computes_expiry_and_passes_contract()
-> Result<(), Box<dyn std::error::Error>> {
    let now_ms = 1_700_000_000_000_u64;
    let frame = share_frame(ShareKind::PlayAndChat, "  Ada Lovelace  ", 24, now_ms)?;

    assert_eq!(frame["type"], "attenuate");
    assert_eq!(frame["name"], "Ada Lovelace");
    assert_eq!(frame["scopes"], json!(["join", "chat", "input"]));
    assert_eq!(frame["expires_at"], json!(now_ms + 24 * 3_600_000));

    let exact_max_name = "a".repeat(MAX_FRIEND_NAME_CHARS);
    let max_frame = share_frame(ShareKind::Watch, &exact_max_name, MAX_SHARE_HOURS, now_ms)?;
    assert_eq!(max_frame["name"], exact_max_name);
    assert_eq!(
        max_frame["expires_at"],
        json!(now_ms + MAX_SHARE_HOURS * 3_600_000)
    );
    Ok(())
}

#[test]
fn share_frame_rejects_invalid_names_durations_and_overflow() {
    let now_ms = 1_700_000_000_000_u64;
    assert!(share_frame(ShareKind::Watch, "   ", 1, now_ms).is_err());
    assert!(
        share_frame(
            ShareKind::Play,
            "Ada
Lovelace",
            1,
            now_ms
        )
        .is_err()
    );
    assert!(share_frame(ShareKind::Play, "Ada	Lovelace", 1, now_ms).is_err());

    let too_long = "x".repeat(MAX_FRIEND_NAME_CHARS + 1);
    assert!(share_frame(ShareKind::Watch, &too_long, 1, now_ms).is_err());

    assert!(share_frame(ShareKind::Watch, "Ada", 0, now_ms).is_err());
    assert!(share_frame(ShareKind::Watch, "Ada", MAX_SHARE_HOURS + 1, now_ms).is_err());
    assert!(share_frame(ShareKind::Watch, "Ada", 1, u64::MAX).is_err());
}

#[test]
fn shared_capability_parses_valid_invite_and_rejects_malformed_frames()
-> Result<(), Box<dyn std::error::Error>> {
    let invite = json!({
        "type": "invite",
        "capability": "cap-secret-token-01",
        "display_name": "Ada",
    });
    let parsed = shared_capability(&invite)?;
    assert_eq!(
        parsed,
        SharedCapability {
            capability: String::from("cap-secret-token-01"),
            display_name: String::from("Ada"),
        }
    );

    assert!(
        shared_capability(&json!({
            "type": "error",
            "capability": "cap-secret-token-01",
            "display_name": "Ada",
        }))
        .is_err()
    );
    assert!(
        shared_capability(&json!({
            "type": "invite",
            "capability": "",
            "display_name": "Ada",
        }))
        .is_err()
    );
    assert!(
        shared_capability(&json!({
            "type": "invite",
            "capability": "cap-secret-token-01",
        }))
        .is_err()
    );
    Ok(())
}
