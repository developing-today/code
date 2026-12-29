//! Integration regression tests for `id_android_remote::provider` (Refs #31492).

use anyhow::Result;
use id_android_remote::file_read::CLIENT_FILE_READ;
use id_android_remote::provider::{
    CLIENT_NOTIFY, HINTS_PER_MINUTE, NotifyHint, NotifyProvider, REFUSAL_CONTENT_FORBIDDEN,
    REFUSAL_EXPIRED, REFUSAL_INVALID_HEAD, REFUSAL_MALFORMED, REFUSAL_NOT_GRANTED,
    REFUSAL_RATE_LIMITED, REFUSAL_REVOKED, REFUSAL_UNAVAILABLE, needs_resync, offer_frame,
    offer_providers_frame,
};
use serde_json::json;

#[test]
fn offer_frames_encode_active_providers_cleanly() -> Result<()> {
    let none = offer_frame(false)?;
    assert_eq!(none["type"], "provider_offer");
    assert_eq!(none["providers"], json!([]));

    let notify_only = offer_frame(true)?;
    assert_eq!(notify_only["providers"], json!([CLIENT_NOTIFY]));

    let both = offer_providers_frame(true, true)?;
    assert_eq!(both["providers"], json!([CLIENT_NOTIFY, CLIENT_FILE_READ]));

    let file_only = offer_providers_frame(false, true)?;
    assert_eq!(file_only["providers"], json!([CLIENT_FILE_READ]));
    Ok(())
}

#[test]
fn notify_provider_enforces_grant_revocation_validation_and_rate_limit() {
    let mut provider = NotifyProvider::default();
    assert!(!provider.allowed());

    // Malformed, expired, unavailable, and not-granted refusals.
    let (reply, hint) = provider.answer(&json!({"nonce": "", "provider": CLIENT_NOTIFY}), 1_000);
    assert_eq!(reply["error"], REFUSAL_MALFORMED);
    assert!(hint.is_none());

    let (reply, hint) = provider.answer(
        &json!({"nonce": "n1", "provider": CLIENT_NOTIFY, "deadline_ms": 0}),
        1_000,
    );
    assert_eq!(reply["error"], REFUSAL_EXPIRED);
    assert!(hint.is_none());

    let (reply, hint) = provider.answer(
        &json!({"nonce": "n2", "provider": "client.other", "deadline_ms": 5_000}),
        1_000,
    );
    assert_eq!(reply["error"], REFUSAL_UNAVAILABLE);
    assert!(hint.is_none());

    let (reply, hint) = provider.answer(
        &json!({"nonce": "n3", "provider": CLIENT_NOTIFY, "deadline_ms": 5_000, "args": {}}),
        1_000,
    );
    assert_eq!(reply["error"], REFUSAL_NOT_GRANTED);
    assert!(hint.is_none());

    // Granting allows valid hints and refuses content-bearing or invalid-head payloads.
    provider.set_allowed(true);
    assert!(provider.allowed());

    let (reply, hint) = provider.answer(
        &json!({
            "nonce": "n4",
            "provider": CLIENT_NOTIFY,
            "deadline_ms": 5_000,
            "args": {"head": 42}
        }),
        2_000,
    );
    assert_eq!(reply["ok"], true);
    assert_eq!(hint, Some(NotifyHint { head: Some(42) }));

    let (reply, hint) = provider.answer(
        &json!({
            "nonce": "n5",
            "provider": CLIENT_NOTIFY,
            "deadline_ms": 5_000,
            "args": {"message": "forbidden text"}
        }),
        2_001,
    );
    assert_eq!(reply["error"], REFUSAL_CONTENT_FORBIDDEN);
    assert!(hint.is_none());

    let (reply, hint) = provider.answer(
        &json!({
            "nonce": "n6",
            "provider": CLIENT_NOTIFY,
            "deadline_ms": 5_000,
            "args": {"head": "not-a-u64"}
        }),
        2_002,
    );
    assert_eq!(reply["error"], REFUSAL_INVALID_HEAD);
    assert!(hint.is_none());

    // Exhaust the 1-minute rate window (already used 3 slots in this window).
    for i in 3..HINTS_PER_MINUTE {
        let (ok_reply, ok_hint) = provider.answer(
            &json!({
                "nonce": format!("rl-{i}"),
                "provider": CLIENT_NOTIFY,
                "deadline_ms": 5_000,
                "args": {}
            }),
            2_010 + u64::from(i),
        );
        assert_eq!(ok_reply["ok"], true);
        assert_eq!(ok_hint, Some(NotifyHint { head: None }));
    }
    let (limited, hint) = provider.answer(
        &json!({
            "nonce": "rl-over",
            "provider": CLIENT_NOTIFY,
            "deadline_ms": 5_000,
            "args": {}
        }),
        3_000,
    );
    assert_eq!(limited["error"], REFUSAL_RATE_LIMITED);
    assert!(hint.is_none());

    // Window resets after 60_000 ms.
    let (after_window, hint) = provider.answer(
        &json!({
            "nonce": "rl-reset",
            "provider": CLIENT_NOTIFY,
            "deadline_ms": 5_000,
            "args": {"head": 99}
        }),
        62_500,
    );
    assert_eq!(after_window["ok"], true);
    assert_eq!(hint, Some(NotifyHint { head: Some(99) }));

    // Revoking after granting reports REFUSAL_REVOKED.
    provider.set_allowed(false);
    let (revoked, hint) = provider.answer(
        &json!({
            "nonce": "rev-1",
            "provider": CLIENT_NOTIFY,
            "deadline_ms": 5_000,
            "args": {}
        }),
        63_000,
    );
    assert_eq!(revoked["error"], REFUSAL_REVOKED);
    assert!(hint.is_none());
}

#[test]
fn needs_resync_matches_local_vs_hint_head_rules() {
    assert!(needs_resync(None, None));
    assert!(needs_resync(None, Some(5)));
    assert!(needs_resync(Some(5), None));
    assert!(needs_resync(Some(5), Some(6)));
    assert!(!needs_resync(Some(5), Some(5)));
    assert!(!needs_resync(Some(6), Some(5)));
}
