//! Contract tests for `id_android_remote::provider` (#31492).

use anyhow::Result;
use id_android_remote::check_client_frame;
use id_android_remote::provider::{
    CLIENT_NOTIFY, HINTS_PER_MINUTE, NotifyHint, NotifyProvider, REFUSAL_CONTENT_FORBIDDEN,
    REFUSAL_EXPIRED, REFUSAL_INVALID_HEAD, REFUSAL_MALFORMED, REFUSAL_NOT_GRANTED,
    REFUSAL_RATE_LIMITED, REFUSAL_REVOKED, REFUSAL_UNAVAILABLE, needs_resync, offer_frame,
    offer_providers_frame,
};
use serde_json::{Value, json};

fn notify_request(nonce: &str, args: Value, deadline_ms: u64) -> Value {
    json!({
        "type": "provider_request",
        "nonce": nonce,
        "provider": CLIENT_NOTIFY,
        "args": args,
        "deadline_ms": deadline_ms,
    })
}

#[test]
fn offer_frames_enumerate_enabled_providers_and_pass_contract() -> Result<()> {
    assert_eq!(
        offer_frame(false)?,
        json!({ "type": "provider_offer", "providers": [] })
    );
    assert_eq!(
        offer_frame(true)?,
        json!({ "type": "provider_offer", "providers": ["client.notify"] })
    );
    assert_eq!(
        offer_providers_frame(false, true)?,
        json!({ "type": "provider_offer", "providers": ["client.file.read"] })
    );
    assert_eq!(
        offer_providers_frame(true, true)?,
        json!({ "type": "provider_offer", "providers": ["client.notify", "client.file.read"] })
    );
    Ok(())
}

#[test]
fn grant_revoke_and_regrant_lifecycle_emits_contract_valid_replies() -> Result<()> {
    let mut provider = NotifyProvider::default();
    assert!(!provider.allowed());

    // Before first grant -> provider_not_granted.
    let (reply, hint) = provider.answer(&notify_request("n1", json!({}), 5_000), 1_000);
    assert_eq!(reply["ok"], false);
    assert_eq!(reply["error"], REFUSAL_NOT_GRANTED);
    assert_eq!(hint, None);
    assert_eq!(check_client_frame(&reply)?, "provider_reply");

    // Grant -> accepts headless and head-bearing hints.
    provider.set_allowed(true);
    assert!(provider.allowed());
    let (ok_null, hint_null) =
        provider.answer(&notify_request("n2", json!({ "head": null }), 5_000), 1_001);
    assert_eq!(ok_null["ok"], true);
    assert_eq!(ok_null["result_hex"], "");
    assert_eq!(hint_null, Some(NotifyHint { head: None }));
    assert_eq!(check_client_frame(&ok_null)?, "provider_reply");

    let (ok_head, hint_head) =
        provider.answer(&notify_request("n3", json!({ "head": 42 }), 5_000), 1_002);
    assert_eq!(ok_head["ok"], true);
    assert_eq!(hint_head, Some(NotifyHint { head: Some(42) }));

    // Revoke -> provider_revoked.
    provider.set_allowed(false);
    assert!(!provider.allowed());
    let (revoked, hint_revoked) =
        provider.answer(&notify_request("n4", json!({ "head": 43 }), 5_000), 1_003);
    assert_eq!(revoked["ok"], false);
    assert_eq!(revoked["error"], REFUSAL_REVOKED);
    assert_eq!(hint_revoked, None);
    assert_eq!(check_client_frame(&revoked)?, "provider_reply");

    // Re-grant -> accepts again.
    provider.set_allowed(true);
    let (regranted, hint_regranted) =
        provider.answer(&notify_request("n5", json!({ "head": 44 }), 5_000), 1_004);
    assert_eq!(regranted["ok"], true);
    assert_eq!(hint_regranted, Some(NotifyHint { head: Some(44) }));
    Ok(())
}

#[test]
fn refusal_codes_cover_malformed_expired_unavailable_content_and_invalid_head() {
    let mut provider = NotifyProvider::default();
    provider.set_allowed(true);

    let (malformed_nonce, _) = provider.answer(
        &json!({ "type": "provider_request", "nonce": "", "provider": CLIENT_NOTIFY, "args": {}, "deadline_ms": 100 }),
        10,
    );
    assert_eq!(malformed_nonce["error"], REFUSAL_MALFORMED);

    let (malformed_provider, _) = provider.answer(
        &json!({ "type": "provider_request", "nonce": "n1", "provider": "", "args": {}, "deadline_ms": 100 }),
        11,
    );
    assert_eq!(malformed_provider["error"], REFUSAL_MALFORMED);

    let (expired, _) = provider.answer(&notify_request("n2", json!({}), 0), 12);
    assert_eq!(expired["error"], REFUSAL_EXPIRED);

    let (unavailable, _) = provider.answer(
        &json!({ "type": "provider_request", "nonce": "n3", "provider": "client.camera", "args": {}, "deadline_ms": 100 }),
        13,
    );
    assert_eq!(unavailable["error"], REFUSAL_UNAVAILABLE);

    for key in ["text", "content", "body", "data", "message"] {
        let (forbidden, hint) =
            provider.answer(&notify_request("n4", json!({ key: "secret" }), 5_000), 14);
        assert_eq!(forbidden["error"], REFUSAL_CONTENT_FORBIDDEN);
        assert_eq!(hint, None);
    }

    let (bad_head, hint) =
        provider.answer(&notify_request("n5", json!({ "head": "not-a-number" }), 5_000), 15);
    assert_eq!(bad_head["error"], REFUSAL_INVALID_HEAD);
    assert_eq!(hint, None);
}

#[test]
fn rate_limit_window_enforces_hints_per_minute_and_resets_after_sixty_seconds() {
    let mut provider = NotifyProvider::default();
    provider.set_allowed(true);

    let start_ms = 10_000;
    for i in 0..HINTS_PER_MINUTE {
        let (reply, hint) =
            provider.answer(&notify_request("rate", json!({ "head": i }), 5_000), start_ms + u64::from(i));
        assert_eq!(reply["ok"], true);
        assert_eq!(hint, Some(NotifyHint { head: Some(u64::from(i)) }));
    }

    let (limited, hint) =
        provider.answer(&notify_request("rate-over", json!({}), 5_000), start_ms + 59_999);
    assert_eq!(limited["ok"], false);
    assert_eq!(limited["error"], REFUSAL_RATE_LIMITED);
    assert_eq!(hint, None);

    let (reset_ok, hint_after) =
        provider.answer(&notify_request("rate-reset", json!({ "head": 99 }), 5_000), start_ms + 60_000);
    assert_eq!(reset_ok["ok"], true);
    assert_eq!(hint_after, Some(NotifyHint { head: Some(99) }));
}

#[test]
fn needs_resync_matrix_matches_local_and_hint_sequences() {
    assert!(needs_resync(None, None));
    assert!(needs_resync(None, Some(0)));
    assert!(needs_resync(Some(10), None));
    assert!(needs_resync(Some(10), Some(11)));
    assert!(!needs_resync(Some(10), Some(10)));
    assert!(!needs_resync(Some(10), Some(9)));
}
