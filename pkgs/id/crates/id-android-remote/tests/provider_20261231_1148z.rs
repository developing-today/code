//! Integration regression tests for `id_android_remote::provider` (`Refs #31492`, `Refs #32203`).
//!
//! Covers `offer_frame` and `offer_providers_frame` contract compliance,
//! `NotifyProvider` grant/revocation/re-grant transitions, malformed/expired/
//! unavailable/content-forbidden/invalid-head refusals, rolling 60 s rate limits,
//! and `needs_resync` ordering semantics.

use id_android_remote::check_client_frame;
use id_android_remote::file_read::CLIENT_FILE_READ;
use id_android_remote::provider::{
    CLIENT_NOTIFY, HINTS_PER_MINUTE, NotifyHint, NotifyProvider, REFUSAL_CONTENT_FORBIDDEN,
    REFUSAL_EXPIRED, REFUSAL_INVALID_HEAD, REFUSAL_MALFORMED, REFUSAL_NOT_GRANTED,
    REFUSAL_RATE_LIMITED, REFUSAL_REVOKED, REFUSAL_UNAVAILABLE, needs_resync, offer_frame,
    offer_providers_frame,
};
use serde_json::{Value, json};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn make_request(nonce: &str, provider: &str, args: Value, deadline_ms: u64) -> Value {
    json!({
        "type": "provider_request",
        "nonce": nonce,
        "provider": provider,
        "args": args,
        "deadline_ms": deadline_ms,
    })
}

#[test]
fn offer_frames_enumerate_active_providers_and_pass_contract() -> TestResult {
    let none = offer_frame(false)?;
    assert_eq!(none, json!({"type": "provider_offer", "providers": []}));
    assert_eq!(check_client_frame(&none)?, "provider_offer");

    let notify_only = offer_frame(true)?;
    assert_eq!(
        notify_only,
        json!({"type": "provider_offer", "providers": [CLIENT_NOTIFY]})
    );

    let file_only = offer_providers_frame(false, true)?;
    assert_eq!(
        file_only,
        json!({"type": "provider_offer", "providers": [CLIENT_FILE_READ]})
    );

    let both = offer_providers_frame(true, true)?;
    assert_eq!(
        both,
        json!({"type": "provider_offer", "providers": [CLIENT_NOTIFY, CLIENT_FILE_READ]})
    );
    assert_eq!(check_client_frame(&both)?, "provider_offer");
    Ok(())
}

#[test]
fn grant_revocation_and_regrant_lifecycle_transitions_cleanly() -> TestResult {
    let mut provider = NotifyProvider::default();
    assert!(!provider.allowed());

    let req = make_request("n1", CLIENT_NOTIFY, json!({"head": 42}), 5_000);
    let (reply, hint) = provider.answer(&req, 100);
    assert_eq!(reply["ok"], false);
    assert_eq!(reply["error"], REFUSAL_NOT_GRANTED);
    assert_eq!(hint, None);
    check_client_frame(&reply)?;

    provider.set_allowed(true);
    assert!(provider.allowed());
    let (reply, hint) = provider.answer(&req, 200);
    assert_eq!(
        reply,
        json!({"type": "provider_reply", "nonce": "n1", "ok": true, "result_hex": ""})
    );
    assert_eq!(hint, Some(NotifyHint { head: Some(42) }));
    check_client_frame(&reply)?;

    provider.set_allowed(false);
    assert!(!provider.allowed());
    let (reply, hint) = provider.answer(&req, 300);
    assert_eq!(reply["ok"], false);
    assert_eq!(reply["error"], REFUSAL_REVOKED);
    assert_eq!(hint, None);
    check_client_frame(&reply)?;

    // Re-granting clears the revoked state and accepts headless hints too.
    provider.set_allowed(true);
    let headless = make_request("n2", CLIENT_NOTIFY, json!({"head": null}), 5_000);
    let (reply, hint) = provider.answer(&headless, 400);
    assert_eq!(reply["ok"], true);
    assert_eq!(hint, Some(NotifyHint { head: None }));
    Ok(())
}

#[test]
fn refusal_matrix_blocks_malformed_expired_unknown_content_and_bad_head() -> TestResult {
    let mut provider = NotifyProvider::default();
    provider.set_allowed(true);

    let cases = [
        (
            make_request("", CLIENT_NOTIFY, json!({}), 5_000),
            REFUSAL_MALFORMED,
        ),
        (
            make_request("n1", "", json!({}), 5_000),
            REFUSAL_MALFORMED,
        ),
        (
            make_request("n2", CLIENT_NOTIFY, json!({}), 0),
            REFUSAL_EXPIRED,
        ),
        (
            make_request("n3", CLIENT_FILE_READ, json!({}), 5_000),
            REFUSAL_UNAVAILABLE,
        ),
        (
            make_request("n4", CLIENT_NOTIFY, json!({"text": "secret"}), 5_000),
            REFUSAL_CONTENT_FORBIDDEN,
        ),
        (
            make_request("n5", CLIENT_NOTIFY, json!({"content": "secret"}), 5_000),
            REFUSAL_CONTENT_FORBIDDEN,
        ),
        (
            make_request("n6", CLIENT_NOTIFY, json!({"body": "secret"}), 5_000),
            REFUSAL_CONTENT_FORBIDDEN,
        ),
        (
            make_request("n7", CLIENT_NOTIFY, json!({"data": [1, 2]}), 5_000),
            REFUSAL_CONTENT_FORBIDDEN,
        ),
        (
            make_request("n8", CLIENT_NOTIFY, json!({"message": "hi"}), 5_000),
            REFUSAL_CONTENT_FORBIDDEN,
        ),
        (
            make_request("n9", CLIENT_NOTIFY, json!({"head": -5}), 5_000),
            REFUSAL_INVALID_HEAD,
        ),
        (
            make_request("n10", CLIENT_NOTIFY, json!({"head": "12"}), 5_000),
            REFUSAL_INVALID_HEAD,
        ),
    ];

    for (req, expected_code) in cases {
        let (reply, hint) = provider.answer(&req, 1_000);
        assert_eq!(reply["ok"], false);
        assert_eq!(reply["error"], expected_code);
        assert_eq!(hint, None);
    }

    // Null values for forbidden keys are permitted and treated as absent.
    let null_forbidden = make_request(
        "n11",
        CLIENT_NOTIFY,
        json!({"text": null, "body": null, "head": 9}),
        5_000,
    );
    let (reply, hint) = provider.answer(&null_forbidden, 1_010);
    assert_eq!(reply["ok"], true);
    assert_eq!(hint, Some(NotifyHint { head: Some(9) }));
    check_client_frame(&reply)?;
    Ok(())
}

#[test]
fn rate_limit_window_caps_hints_per_minute_and_resets_after_60s() {
    let mut provider = NotifyProvider::default();
    provider.set_allowed(true);

    let start_ms = 10_000_u64;
    for idx in 0..HINTS_PER_MINUTE {
        let req = make_request("rl", CLIENT_NOTIFY, json!({"head": idx}), 5_000);
        let (reply, hint) = provider.answer(&req, start_ms + u64::from(idx));
        assert_eq!(reply["ok"], true);
        assert_eq!(hint, Some(NotifyHint { head: Some(u64::from(idx)) }));
    }

    let over = make_request("rl-over", CLIENT_NOTIFY, json!({"head": 999}), 5_000);
    let (reply, hint) = provider.answer(&over, start_ms + 59_999);
    assert_eq!(reply["ok"], false);
    assert_eq!(reply["error"], REFUSAL_RATE_LIMITED);
    assert_eq!(hint, None);

    // At exactly +60_000 ms the window resets cleanly.
    let after = make_request("rl-reset", CLIENT_NOTIFY, json!({"head": 1000}), 5_000);
    let (reply, hint) = provider.answer(&after, start_ms + 60_000);
    assert_eq!(reply["ok"], true);
    assert_eq!(hint, Some(NotifyHint { head: Some(1000) }));
}

#[test]
fn needs_resync_covers_missing_local_headless_behind_equal_and_ahead() {
    assert!(needs_resync(None, None));
    assert!(needs_resync(None, Some(0)));
    assert!(needs_resync(Some(10), None));
    assert!(needs_resync(Some(10), Some(11)));
    assert!(!needs_resync(Some(10), Some(10)));
    assert!(!needs_resync(Some(12), Some(10)));
}
