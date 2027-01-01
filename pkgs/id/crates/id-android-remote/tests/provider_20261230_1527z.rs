//! Integration tests for `id_android_remote::provider` (#31492).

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
        "deadline_ms": deadline_ms,
        "args": args,
    })
}

#[test]
fn offer_frames_validate_against_shell_contract() {
    for allowed in [false, true] {
        let built = offer_frame(allowed);
        assert!(built.is_ok());
        if let Ok(frame) = built {
            assert_eq!(
                check_client_frame(&frame).ok().as_deref(),
                Some("provider_offer")
            );
            let expected = if allowed {
                json!([CLIENT_NOTIFY])
            } else {
                json!([])
            };
            assert_eq!(frame["providers"], expected);
        }
    }

    let both = offer_providers_frame(true, true);
    assert!(both.is_ok());
    if let Ok(frame) = both {
        assert_eq!(
            check_client_frame(&frame).ok().as_deref(),
            Some("provider_offer")
        );
        assert_eq!(frame["providers"].as_array().map(Vec::len), Some(2));
    }
}

#[test]
fn notify_provider_enforces_grant_revoke_and_request_validation() {
    let mut provider = NotifyProvider::default();
    assert!(!provider.allowed());

    // Malformed, expired, unavailable, and not-granted refusals.
    let (reply, hint) = provider.answer(&json!({"type": "provider_request"}), 1_000);
    assert_eq!(reply["ok"], false);
    assert_eq!(reply["error"], REFUSAL_MALFORMED);
    assert_eq!(hint, None);

    let (reply, _) = provider.answer(&notify_request("n1", json!({}), 0), 1_000);
    assert_eq!(reply["error"], REFUSAL_EXPIRED);

    let (reply, _) = provider.answer(
        &json!({
            "type": "provider_request",
            "nonce": "n2",
            "provider": "client.other",
            "deadline_ms": 5_000,
            "args": {}
        }),
        1_000,
    );
    assert_eq!(reply["error"], REFUSAL_UNAVAILABLE);

    let (reply, _) = provider.answer(&notify_request("n3", json!({"head": 4}), 5_000), 1_000);
    assert_eq!(reply["error"], REFUSAL_NOT_GRANTED);

    // Granting allows valid hints, and rejects forbidden content or invalid head.
    provider.set_allowed(true);
    assert!(provider.allowed());

    let (reply, hint) = provider.answer(&notify_request("n4", json!({"head": 12}), 5_000), 1_000);
    assert_eq!(reply["ok"], true);
    assert_eq!(hint, Some(NotifyHint { head: Some(12) }));

    let (reply, hint) = provider.answer(
        &notify_request("n5", json!({"text": "no payloads"}), 5_000),
        1_001,
    );
    assert_eq!(reply["error"], REFUSAL_CONTENT_FORBIDDEN);
    assert_eq!(hint, None);

    let (reply, hint) = provider.answer(
        &notify_request("n6", json!({"head": "not-a-number"}), 5_000),
        1_002,
    );
    assert_eq!(reply["error"], REFUSAL_INVALID_HEAD);
    assert_eq!(hint, None);

    // Turning off after granting reports REFUSAL_REVOKED.
    provider.set_allowed(false);
    assert!(!provider.allowed());
    let (reply, hint) = provider.answer(&notify_request("n7", json!({"head": 13}), 5_000), 1_003);
    assert_eq!(reply["error"], REFUSAL_REVOKED);
    assert_eq!(hint, None);
}

#[test]
fn notify_provider_rate_limits_per_minute_and_resets_after_window() {
    let mut provider = NotifyProvider::default();
    provider.set_allowed(true);

    let start = 10_000u64;
    for i in 0..HINTS_PER_MINUTE {
        let req = notify_request(&format!("r-{i}"), json!({"head": u64::from(i)}), 5_000);
        let (reply, hint) = provider.answer(&req, start + u64::from(i));
        assert_eq!(reply["ok"], true);
        assert_eq!(
            hint,
            Some(NotifyHint {
                head: Some(u64::from(i))
            })
        );
    }

    // Next hint inside the 60s window is rate-limited.
    let (reply, hint) = provider.answer(
        &notify_request("r-over", json!({"head": 99}), 5_000),
        start + 59_999,
    );
    assert_eq!(reply["ok"], false);
    assert_eq!(reply["error"], REFUSAL_RATE_LIMITED);
    assert_eq!(hint, None);

    // Once 60s elapses, a fresh window opens.
    let (reply, hint) = provider.answer(
        &notify_request("r-next", json!({"head": 100}), 5_000),
        start + 60_000,
    );
    assert_eq!(reply["ok"], true);
    assert_eq!(hint, Some(NotifyHint { head: Some(100) }));
}

#[test]
fn needs_resync_follows_sequence_comparison_rules() {
    assert!(needs_resync(None, None));
    assert!(needs_resync(None, Some(0)));
    assert!(needs_resync(Some(10), None));
    assert!(needs_resync(Some(10), Some(11)));
    assert!(!needs_resync(Some(10), Some(10)));
    assert!(!needs_resync(Some(10), Some(9)));
}
