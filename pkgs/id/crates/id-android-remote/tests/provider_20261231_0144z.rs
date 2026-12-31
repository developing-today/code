#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Integration tests for `id_android_remote::provider` offer frames,
//! `NotifyProvider` lifecycle/rate-limit/content guards, and `needs_resync`
//! (Refs #31492).

use id_android_remote::provider::{
    CLIENT_NOTIFY, HINTS_PER_MINUTE, NotifyHint, NotifyProvider, REFUSAL_CONTENT_FORBIDDEN,
    REFUSAL_EXPIRED, REFUSAL_INVALID_HEAD, REFUSAL_MALFORMED, REFUSAL_NOT_GRANTED,
    REFUSAL_RATE_LIMITED, REFUSAL_REVOKED, REFUSAL_UNAVAILABLE, needs_resync, offer_frame,
    offer_providers_frame,
};
use serde_json::{Value, json};

fn notify_req(nonce: &str, deadline_ms: u64, args: Value) -> Value {
    json!({
        "type": "provider_request",
        "nonce": nonce,
        "provider": CLIENT_NOTIFY,
        "deadline_ms": deadline_ms,
        "args": args
    })
}

#[test]
fn offer_frames_advertise_requested_providers_and_pass_contract() {
    let none = offer_frame(false).unwrap();
    assert_eq!(none["type"], "provider_offer");
    assert_eq!(none["providers"], json!([]));

    let notify_only = offer_frame(true).unwrap();
    assert_eq!(notify_only["providers"], json!([CLIENT_NOTIFY]));

    let file_only = offer_providers_frame(false, true).unwrap();
    assert_eq!(file_only["providers"], json!(["client.file.read"]));

    let both = offer_providers_frame(true, true).unwrap();
    assert_eq!(
        both["providers"],
        json!([CLIENT_NOTIFY, "client.file.read"])
    );
}

#[test]
fn notify_provider_enforces_malformed_expired_unavailable_grant_and_revoke() {
    let mut provider = NotifyProvider::default();
    assert!(!provider.allowed());

    // Malformed: missing nonce or provider.
    let (reply, hint) = provider.answer(
        &json!({"nonce": "", "provider": CLIENT_NOTIFY, "deadline_ms": 1000, "args": {}}),
        100,
    );
    assert_eq!(reply["ok"], false);
    assert_eq!(reply["error"], REFUSAL_MALFORMED);
    assert!(hint.is_none());

    let (reply, hint) = provider.answer(
        &json!({"nonce": "n1", "provider": "", "deadline_ms": 1000, "args": {}}),
        100,
    );
    assert_eq!(reply["error"], REFUSAL_MALFORMED);
    assert!(hint.is_none());

    // Expired deadline (0 or absent).
    let (reply, hint) = provider.answer(&notify_req("n2", 0, json!({})), 100);
    assert_eq!(reply["error"], REFUSAL_EXPIRED);
    assert!(hint.is_none());

    // Unavailable provider name.
    let (reply, hint) = provider.answer(
        &json!({"nonce": "n3", "provider": "client.clipboard", "deadline_ms": 5000, "args": {}}),
        100,
    );
    assert_eq!(reply["error"], REFUSAL_UNAVAILABLE);
    assert!(hint.is_none());

    // Not yet granted.
    let (reply, hint) = provider.answer(&notify_req("n4", 5000, json!({"head": 1})), 100);
    assert_eq!(reply["error"], REFUSAL_NOT_GRANTED);
    assert!(hint.is_none());

    // Grant -> accepts.
    provider.set_allowed(true);
    assert!(provider.allowed());
    let (reply, hint) = provider.answer(&notify_req("n5", 5000, json!({"head": 7})), 100);
    assert_eq!(reply["ok"], true);
    assert_eq!(reply["nonce"], "n5");
    assert_eq!(reply["result_hex"], "");
    assert_eq!(hint, Some(NotifyHint { head: Some(7) }));

    // Revoke after grant -> REFUSAL_REVOKED (not REFUSAL_NOT_GRANTED).
    provider.set_allowed(false);
    assert!(!provider.allowed());
    let (reply, hint) = provider.answer(&notify_req("n6", 5000, json!({"head": 8})), 200);
    assert_eq!(reply["error"], REFUSAL_REVOKED);
    assert!(hint.is_none());

    // Re-grant clears revoked state.
    provider.set_allowed(true);
    let (reply, hint) = provider.answer(&notify_req("n7", 5000, json!({})), 300);
    assert_eq!(reply["ok"], true);
    assert_eq!(hint, Some(NotifyHint { head: None }));
}

#[test]
fn notify_provider_rejects_content_bearing_fields_and_invalid_head() {
    let mut provider = NotifyProvider::default();
    provider.set_allowed(true);

    for forbidden in ["text", "content", "body", "data", "message"] {
        let mut args = serde_json::Map::new();
        args.insert(forbidden.to_owned(), json!("secret"));
        let (reply, hint) = provider.answer(&notify_req("c1", 5000, Value::Object(args)), 1_000);
        assert_eq!(reply["ok"], false);
        assert_eq!(reply["error"], REFUSAL_CONTENT_FORBIDDEN);
        assert!(hint.is_none());
    }

    // Explicit null on a forbidden field and null head are permitted.
    let (reply, hint) = provider.answer(
        &notify_req("c2", 5000, json!({"text": null, "head": null})),
        1_000,
    );
    assert_eq!(reply["ok"], true);
    assert_eq!(hint, Some(NotifyHint { head: None }));

    // Non-u64 heads are refused.
    for bad_head in [json!(-1), json!("42"), json!(true), json!(1.5)] {
        let (reply, hint) =
            provider.answer(&notify_req("h1", 5000, json!({"head": bad_head})), 1_000);
        assert_eq!(reply["ok"], false);
        assert_eq!(reply["error"], REFUSAL_INVALID_HEAD);
        assert!(hint.is_none());
    }
}

#[test]
fn notify_provider_rate_limits_within_minute_and_resets_after_window() {
    let mut provider = NotifyProvider::default();
    provider.set_allowed(true);

    let start_ms = 10_000;
    for i in 0..HINTS_PER_MINUTE {
        let (reply, hint) = provider.answer(
            &notify_req(&format!("r-{i}"), 5000, json!({"head": u64::from(i)})),
            start_ms + u64::from(i),
        );
        assert_eq!(reply["ok"], true);
        assert_eq!(
            hint,
            Some(NotifyHint {
                head: Some(u64::from(i))
            })
        );
    }

    // Still inside the 60_000 ms window -> rate-limited.
    let (reply, hint) = provider.answer(
        &notify_req("r-over", 5000, json!({"head": 99})),
        start_ms + 59_999,
    );
    assert_eq!(reply["ok"], false);
    assert_eq!(reply["error"], REFUSAL_RATE_LIMITED);
    assert!(hint.is_none());

    // Exactly 60_000 ms later -> window resets and accepts again.
    let (reply, hint) = provider.answer(
        &notify_req("r-reset", 5000, json!({"head": 100})),
        start_ms + 60_000,
    );
    assert_eq!(reply["ok"], true);
    assert_eq!(hint, Some(NotifyHint { head: Some(100) }));
}

#[test]
fn needs_resync_covers_none_behind_equal_and_ahead_heads() {
    assert!(needs_resync(None, None));
    assert!(needs_resync(None, Some(0)));
    assert!(needs_resync(Some(10), None));
    assert!(needs_resync(Some(10), Some(11)));
    assert!(!needs_resync(Some(10), Some(10)));
    assert!(!needs_resync(Some(10), Some(9)));
}
