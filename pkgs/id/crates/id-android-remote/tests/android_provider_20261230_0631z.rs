//! Integration regression tests for `id_android_remote::provider` (#31492).
//!
//! Verifies `offer_frame` / `offer_providers_frame`, `NotifyProvider` grant
//! and revocation state transitions, malformed/expired/unavailable request
//! refusals, forbidden content-field rejection, per-minute rate-window
//! bounds and rollover, and `needs_resync` monotonicity.

use id_android_remote::file_read::CLIENT_FILE_READ;
use id_android_remote::provider::{
    CLIENT_NOTIFY, HINTS_PER_MINUTE, NotifyHint, NotifyProvider, REFUSAL_CONTENT_FORBIDDEN,
    REFUSAL_EXPIRED, REFUSAL_INVALID_HEAD, REFUSAL_MALFORMED, REFUSAL_NOT_GRANTED,
    REFUSAL_RATE_LIMITED, REFUSAL_REVOKED, REFUSAL_UNAVAILABLE, needs_resync, offer_frame,
    offer_providers_frame,
};
use serde_json::{Value, json};

fn notify_req(nonce: &str, args: Value, deadline_ms: u64) -> Value {
    json!({
        "type": "provider_request",
        "nonce": nonce,
        "provider": CLIENT_NOTIFY,
        "args": args,
        "deadline_ms": deadline_ms,
    })
}

#[test]
fn offer_frames_enumerate_only_enabled_providers() {
    let off = offer_frame(false);
    assert!(off.is_ok());
    if let Ok(frame) = off {
        assert_eq!(frame["type"], "provider_offer");
        assert_eq!(frame["providers"], json!([]));
    }

    let both = offer_providers_frame(true, true);
    assert!(both.is_ok());
    if let Ok(frame) = both {
        assert_eq!(frame["providers"], json!([CLIENT_NOTIFY, CLIENT_FILE_READ]));
    }

    let file_only = offer_providers_frame(false, true);
    assert!(file_only.is_ok());
    if let Ok(frame) = file_only {
        assert_eq!(frame["providers"], json!([CLIENT_FILE_READ]));
    }
}

#[test]
fn grant_revocation_malformed_and_content_forbidden_refusals() {
    let mut provider = NotifyProvider::default();
    assert!(!provider.allowed());

    // Malformed (missing nonce) and zero deadline fail before grant check.
    let (malformed, hint) = provider.answer(
        &json!({"type": "provider_request", "provider": CLIENT_NOTIFY, "deadline_ms": 1000}),
        10,
    );
    assert_eq!(malformed["error"], REFUSAL_MALFORMED);
    assert_eq!(hint, None);

    let (expired, hint) = provider.answer(&notify_req("n1", json!({}), 0), 10);
    assert_eq!(expired["error"], REFUSAL_EXPIRED);
    assert_eq!(hint, None);

    // Unknown provider fails as unavailable.
    let (unavail, hint) = provider.answer(
        &json!({
            "type": "provider_request",
            "nonce": "n2",
            "provider": "client.camera",
            "args": {},
            "deadline_ms": 1000
        }),
        10,
    );
    assert_eq!(unavail["error"], REFUSAL_UNAVAILABLE);
    assert_eq!(hint, None);

    // Before first grant -> not_granted; after grant + disable -> revoked.
    let (not_granted, _) = provider.answer(&notify_req("n3", json!({}), 1000), 10);
    assert_eq!(not_granted["error"], REFUSAL_NOT_GRANTED);

    provider.set_allowed(true);
    assert!(provider.allowed());

    // Content-bearing fields are forbidden whole.
    for field in ["text", "content", "body", "data", "message"] {
        let (reply, hint) = provider.answer(
            &notify_req("n4", json!({field: "leak", "head": 5}), 1000),
            20,
        );
        assert_eq!(reply["ok"], false);
        assert_eq!(reply["error"], REFUSAL_CONTENT_FORBIDDEN);
        assert_eq!(hint, None);
    }

    // Invalid non-u64 head is refused.
    let (bad_head, hint) = provider.answer(&notify_req("n5", json!({"head": "seven"}), 1000), 21);
    assert_eq!(bad_head["error"], REFUSAL_INVALID_HEAD);
    assert_eq!(hint, None);

    // Turning off after allowing transitions to revoked.
    provider.set_allowed(false);
    assert!(!provider.allowed());
    let (revoked, hint) = provider.answer(&notify_req("n6", json!({"head": 9}), 1000), 22);
    assert_eq!(revoked["error"], REFUSAL_REVOKED);
    assert_eq!(hint, None);
}

#[test]
fn rate_window_enforces_hints_per_minute_and_resets_after_window() {
    let mut provider = NotifyProvider::default();
    provider.set_allowed(true);

    for idx in 0..HINTS_PER_MINUTE {
        let (reply, hint) = provider.answer(
            &notify_req("ok", json!({"head": u64::from(idx)}), 5_000),
            1_000,
        );
        assert_eq!(reply["ok"], true);
        assert_eq!(
            hint,
            Some(NotifyHint {
                head: Some(u64::from(idx))
            })
        );
    }

    // 31st hint inside the same 60s window is rate-limited.
    let (limited, hint) = provider.answer(&notify_req("over", json!({"head": 99}), 5_000), 60_999);
    assert_eq!(limited["ok"], false);
    assert_eq!(limited["error"], REFUSAL_RATE_LIMITED);
    assert_eq!(hint, None);

    // At window_start + 60_000 ms, the window resets and accepts again.
    let (after_reset, hint) =
        provider.answer(&notify_req("next", json!({"head": 100}), 5_000), 61_000);
    assert_eq!(after_reset["ok"], true);
    assert_eq!(hint, Some(NotifyHint { head: Some(100) }));
}

#[test]
fn needs_resync_handles_none_and_ordered_heads() {
    assert!(needs_resync(None, None));
    assert!(needs_resync(None, Some(0)));
    assert!(needs_resync(Some(10), None));
    assert!(needs_resync(Some(10), Some(11)));
    assert!(!needs_resync(Some(10), Some(10)));
    assert!(!needs_resync(Some(12), Some(10)));
}
