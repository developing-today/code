//! Integration contract tests for `id_android_remote::share`.
//!
//! Pins the Android share-sheet capability attenuation contract (Refs #32141):
//! `MAX_FRIEND_NAME_CHARS`, `MAX_SHARE_HOURS`, `ShareKind` codes and scopes,
//! `share_frame` trimming, bounds, and overflow handling, and
//! `shared_capability` invite reply parsing.

use id_android_remote::share::{
    MAX_FRIEND_NAME_CHARS, MAX_SHARE_HOURS, ShareKind, SharedCapability, share_frame,
    shared_capability,
};
use serde_json::json;

#[test]
fn share_constants_and_kind_mapping_are_pinned() {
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
fn share_frame_trims_name_and_honors_boundary_values() -> Result<(), anyhow::Error> {
    let min_frame = share_frame(ShareKind::Watch, " A ", 1, 500)?;
    assert_eq!(
        min_frame,
        json!({
            "type": "attenuate",
            "name": "A",
            "scopes": ["join"],
            "expires_at": 500 + 3_600_000,
        })
    );

    let max_name = "n".repeat(MAX_FRIEND_NAME_CHARS);
    let max_frame = share_frame(ShareKind::PlayAndChat, &max_name, MAX_SHARE_HOURS, 1_000)?;
    assert_eq!(
        max_frame,
        json!({
            "type": "attenuate",
            "name": max_name,
            "scopes": ["join", "chat", "input"],
            "expires_at": 1_000 + MAX_SHARE_HOURS * 3_600_000,
        })
    );
    Ok(())
}

#[test]
fn share_frame_rejects_invalid_names_lifetimes_and_overflow() {
    assert!(share_frame(ShareKind::Watch, "", 1, 0).is_err());
    assert!(share_frame(ShareKind::Watch, "   ", 1, 0).is_err());
    assert!(share_frame(ShareKind::Watch, "Ada\nLovelace", 1, 0).is_err());
    assert!(share_frame(ShareKind::Watch, "Ada\tLovelace", 1, 0).is_err());
    assert!(
        share_frame(
            ShareKind::Watch,
            &"x".repeat(MAX_FRIEND_NAME_CHARS + 1),
            1,
            0
        )
        .is_err()
    );
    assert!(share_frame(ShareKind::Play, "Ada", 0, 0).is_err());
    assert!(share_frame(ShareKind::Play, "Ada", MAX_SHARE_HOURS + 1, 0).is_err());
    assert!(share_frame(ShareKind::Play, "Ada", 1, u64::MAX).is_err());
}

#[test]
fn shared_capability_parses_invite_and_rejects_malformed_frames() -> Result<(), anyhow::Error> {
    let invite = json!({
        "type": "invite",
        "capability": "cap-secret-1",
        "participant_id": 7,
        "display_name": "Grace",
    });
    assert_eq!(
        shared_capability(&invite)?,
        SharedCapability {
            capability: "cap-secret-1".to_owned(),
            display_name: "Grace".to_owned(),
        }
    );

    assert!(shared_capability(&json!({"type": "pong"})).is_err());
    assert!(
        shared_capability(&json!({"type": "invite", "capability": "", "display_name": "G"}))
            .is_err()
    );
    assert!(shared_capability(&json!({"type": "invite", "capability": "cap"})).is_err());
    Ok(())
}
