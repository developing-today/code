//! Integration tests for `id_android_remote::provider` (Refs #31492, Refs #32203).
//!
//! Verifies `offer_frame` and `offer_providers_frame`, `NotifyProvider` grant /
//! revoke / re-allow state transitions, all refusal codes, 60-second rate-limit
//! window reset semantics, and `needs_resync` comparison rules.

use id_android_remote::file_read::CLIENT_FILE_READ;
use id_android_remote::provider::{
    CLIENT_NOTIFY, HINTS_PER_MINUTE, NotifyHint, NotifyProvider, REFUSAL_CONTENT_FORBIDDEN,
    REFUSAL_EXPIRED, REFUSAL_INVALID_HEAD, REFUSAL_MALFORMED, REFUSAL_NOT_GRANTED,
    REFUSAL_RATE_LIMITED, REFUSAL_REVOKED, REFUSAL_UNAVAILABLE, needs_resync, offer_frame,
    offer_providers_frame,
};
use serde_json::{Value, json};

fn notify_request(nonce: &str, provider: &str, args: Value, deadline_ms: u64) -> Value {
    json!({
        "type": "provider_request",
        "nonce": nonce,
        "provider": provider,
        "args": args,
        "deadline_ms": deadline_ms,
    })
}

#[test]
fn offer_frames_enumerate_active_providers_in_order() {
    match offer_frame(false) {
        Ok(frame) => assert_eq!(frame, json!({"type": "provider_offer", "providers": []})),
        Err(err) => assert!(false, "offer_frame(false) failed: {err}"),
    }
    match offer_frame(true) {
        Ok(frame) => assert_eq!(
            frame,
            json!({"type": "provider_offer", "providers": [CLIENT_NOTIFY]})
        ),
        Err(err) => assert!(false, "offer_frame(true) failed: {err}"),
    }
    match offer_providers_frame(true, true) {
        Ok(frame) => assert_eq!(
            frame,
            json!({
                "type": "provider_offer",
                "providers": [CLIENT_NOTIFY, CLIENT_FILE_READ]
            })
        ),
        Err(err) => assert!(false, "offer_providers_frame(true, true) failed: {err}"),
    }
    match offer_providers_frame(false, true) {
        Ok(frame) => assert_eq!(
            frame,
            json!({
                "type": "provider_offer",
                "providers": [CLIENT_FILE_READ]
            })
        ),
        Err(err) => assert!(false, "offer_providers_frame(false, true) failed: {err}"),
    }
}

#[test]
fn provider_grant_revoke_and_reallow_transitions() {
    let mut provider = NotifyProvider::default();
    assert!(!provider.allowed());

    // Never granted -> provider_not_granted.
    let (reply, hint) = provider.answer(&notify_request("n1", CLIENT_NOTIFY, json!({}), 5000), 100);
    assert_eq!(reply["ok"], json!(false));
    assert_eq!(reply["error"], json!(REFUSAL_NOT_GRANTED));
    assert_eq!(hint, None);

    // Turning off while never granted keeps it as not_granted (not revoked).
    provider.set_allowed(false);
    let (reply, _) = provider.answer(&notify_request("n2", CLIENT_NOTIFY, json!({}), 5000), 200);
    assert_eq!(reply["error"], json!(REFUSAL_NOT_GRANTED));

    // Grant -> accepts headless and numeric head hints.
    provider.set_allowed(true);
    assert!(provider.allowed());
    let (reply, hint) = provider.answer(
        &notify_request("n3", CLIENT_NOTIFY, json!({"head": null}), 5000),
        300,
    );
    assert_eq!(reply["ok"], json!(true));
    assert_eq!(hint, Some(NotifyHint { head: None }));

    // Revoke after grant -> provider_revoked.
    provider.set_allowed(false);
    assert!(!provider.allowed());
    let (reply, hint) = provider.answer(&notify_request("n4", CLIENT_NOTIFY, json!({}), 5000), 400);
    assert_eq!(reply["error"], json!(REFUSAL_REVOKED));
    assert_eq!(hint, None);

    // Re-allow clears revoked state and resumes acceptance.
    provider.set_allowed(true);
    let (reply, hint) = provider.answer(
        &notify_request("n5", CLIENT_NOTIFY, json!({"head": 42}), 5000),
        500,
    );
    assert_eq!(reply["ok"], json!(true));
    assert_eq!(hint, Some(NotifyHint { head: Some(42) }));
}

#[test]
fn malformed_expired_unavailable_and_forbidden_content_refusals() {
    let mut provider = NotifyProvider::default();
    provider.set_allowed(true);

    let cases = [
        (
            notify_request("", CLIENT_NOTIFY, json!({}), 5000),
            REFUSAL_MALFORMED,
        ),
        (notify_request("n1", "", json!({}), 5000), REFUSAL_MALFORMED),
        (
            notify_request("n2", CLIENT_NOTIFY, json!({}), 0),
            REFUSAL_EXPIRED,
        ),
        (
            notify_request("n3", "client.unknown", json!({}), 5000),
            REFUSAL_UNAVAILABLE,
        ),
        (
            notify_request("n4", CLIENT_NOTIFY, json!({"text": "hello"}), 5000),
            REFUSAL_CONTENT_FORBIDDEN,
        ),
        (
            notify_request("n5", CLIENT_NOTIFY, json!({"content": "secret"}), 5000),
            REFUSAL_CONTENT_FORBIDDEN,
        ),
        (
            notify_request("n6", CLIENT_NOTIFY, json!({"body": "payload"}), 5000),
            REFUSAL_CONTENT_FORBIDDEN,
        ),
        (
            notify_request("n7", CLIENT_NOTIFY, json!({"data": [1, 2]}), 5000),
            REFUSAL_CONTENT_FORBIDDEN,
        ),
        (
            notify_request("n8", CLIENT_NOTIFY, json!({"message": "ping"}), 5000),
            REFUSAL_CONTENT_FORBIDDEN,
        ),
        (
            notify_request("n9", CLIENT_NOTIFY, json!({"head": "not-a-u64"}), 5000),
            REFUSAL_INVALID_HEAD,
        ),
        (
            notify_request("n10", CLIENT_NOTIFY, json!({"head": -5}), 5000),
            REFUSAL_INVALID_HEAD,
        ),
    ];

    for (req, expected_error) in cases {
        let (reply, hint) = provider.answer(&req, 10_000);
        assert_eq!(reply["ok"], json!(false), "req={req}");
        assert_eq!(reply["error"], json!(expected_error), "req={req}");
        assert_eq!(hint, None, "req={req}");
    }
}

#[test]
fn rate_limit_enforces_per_minute_bound_and_resets_after_window() {
    let mut provider = NotifyProvider::default();
    provider.set_allowed(true);

    let start_ms = 1_000_000_u64;
    for i in 0..HINTS_PER_MINUTE {
        let (reply, hint) = provider.answer(
            &notify_request("ok", CLIENT_NOTIFY, json!({"head": i}), 5000),
            start_ms + u64::from(i),
        );
        assert_eq!(reply["ok"], json!(true));
        assert_eq!(
            hint,
            Some(NotifyHint {
                head: Some(u64::from(i))
            })
        );
    }

    // Next hint within the 60-second window is rate-limited.
    let (reply, hint) = provider.answer(
        &notify_request("limited", CLIENT_NOTIFY, json!({"head": 99}), 5000),
        start_ms + 59_999,
    );
    assert_eq!(reply["ok"], json!(false));
    assert_eq!(reply["error"], json!(REFUSAL_RATE_LIMITED));
    assert_eq!(hint, None);

    // At exactly +60,000 ms, the window resets and hints succeed again.
    let (reply, hint) = provider.answer(
        &notify_request("reset", CLIENT_NOTIFY, json!({"head": 100}), 5000),
        start_ms + 60_000,
    );
    assert_eq!(reply["ok"], json!(true));
    assert_eq!(hint, Some(NotifyHint { head: Some(100) }));
}

#[test]
fn needs_resync_matrix_covers_headless_and_ordered_heads() {
    assert!(needs_resync(None, None));
    assert!(needs_resync(None, Some(0)));
    assert!(needs_resync(Some(10), None));
    assert!(needs_resync(Some(10), Some(11)));
    assert!(!needs_resync(Some(10), Some(10)));
    assert!(!needs_resync(Some(12), Some(10)));
}
