//! Contract tests for `id_android_remote::provider` (Refs #31492).
//!
//! Pins `CLIENT_NOTIFY`, `HINTS_PER_MINUTE`, refusal constants,
//! `offer_frame` / `offer_providers_frame`, and `NotifyProvider::answer`
//! grant/revoke, malformed, expired, unavailable, and content-forbidden
//! checks.

use id_android_remote::provider::{
    CLIENT_NOTIFY, HINTS_PER_MINUTE, NotifyHint, NotifyProvider, REFUSAL_CONTENT_FORBIDDEN,
    REFUSAL_EXPIRED, REFUSAL_MALFORMED, REFUSAL_NOT_GRANTED, REFUSAL_REVOKED, REFUSAL_UNAVAILABLE,
    offer_frame, offer_providers_frame,
};
use serde_json::json;

#[test]
fn provider_constants_and_offer_frames_contract() {
    assert_eq!(CLIENT_NOTIFY, "client.notify");
    assert_eq!(HINTS_PER_MINUTE, 30);

    let off = offer_frame(false);
    assert!(off.is_ok());
    if let Ok(frame) = off {
        assert_eq!(frame["type"], "provider_offer");
        assert_eq!(frame["providers"], json!([]));
    }

    let on = offer_providers_frame(true, false);
    assert!(on.is_ok());
    if let Ok(frame) = on {
        assert_eq!(frame["providers"], json!([CLIENT_NOTIFY]));
    }
}

#[test]
fn notify_provider_refuses_not_granted_revoked_malformed_expired_and_unavailable() {
    let mut provider = NotifyProvider::default();
    assert!(!provider.allowed());

    let (r, h) = provider.answer(&json!({}), 1_000);
    assert_eq!(r["error"], REFUSAL_MALFORMED);
    assert_eq!(h, None);

    let (r, h) = provider.answer(
        &json!({"nonce": "n1", "provider": CLIENT_NOTIFY, "deadline_ms": 0}),
        1_000,
    );
    assert_eq!(r["error"], REFUSAL_EXPIRED);
    assert_eq!(h, None);

    let (r, h) = provider.answer(
        &json!({"nonce": "n2", "provider": "other.cap", "deadline_ms": 5_000}),
        1_000,
    );
    assert_eq!(r["error"], REFUSAL_UNAVAILABLE);
    assert_eq!(h, None);

    let (r, h) = provider.answer(
        &json!({"nonce": "n3", "provider": CLIENT_NOTIFY, "deadline_ms": 5_000}),
        1_000,
    );
    assert_eq!(r["error"], REFUSAL_NOT_GRANTED);
    assert_eq!(h, None);

    provider.set_allowed(true);
    assert!(provider.allowed());
    let (r, h) = provider.answer(
        &json!({
            "nonce": "n4",
            "provider": CLIENT_NOTIFY,
            "deadline_ms": 5_000,
            "args": {"head": 9},
        }),
        1_000,
    );
    assert_eq!(r["ok"], true);
    assert_eq!(h, Some(NotifyHint { head: Some(9) }));

    let (r, h) = provider.answer(
        &json!({
            "nonce": "n5",
            "provider": CLIENT_NOTIFY,
            "deadline_ms": 5_000,
            "args": {"text": "forbidden"},
        }),
        1_000,
    );
    assert_eq!(r["error"], REFUSAL_CONTENT_FORBIDDEN);
    assert_eq!(h, None);

    provider.set_allowed(false);
    assert!(!provider.allowed());
    let (r, h) = provider.answer(
        &json!({"nonce": "n6", "provider": CLIENT_NOTIFY, "deadline_ms": 5_000}),
        1_000,
    );
    assert_eq!(r["error"], REFUSAL_REVOKED);
    assert_eq!(h, None);
}
