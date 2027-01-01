//! Integration tests for `id_android_remote::share` and
//! `id_android_remote::provider` (Refs #32141, #31492, #32203).

use id_android_remote::provider::{
    CLIENT_NOTIFY, HINTS_PER_MINUTE, NotifyHint, NotifyProvider, REFUSAL_CONTENT_FORBIDDEN,
    REFUSAL_EXPIRED, REFUSAL_INVALID_HEAD, REFUSAL_MALFORMED, REFUSAL_NOT_GRANTED,
    REFUSAL_RATE_LIMITED, REFUSAL_REVOKED, REFUSAL_UNAVAILABLE, needs_resync, offer_frame,
    offer_providers_frame,
};
use id_android_remote::share::{
    MAX_FRIEND_NAME_CHARS, MAX_SHARE_HOURS, ShareKind, SharedCapability, share_frame,
    shared_capability,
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
fn share_frame_and_shared_capability_enforce_bounds_and_scopes() {
    assert_eq!(ShareKind::from_code(0), Some(ShareKind::Watch));
    assert_eq!(ShareKind::from_code(1), Some(ShareKind::Play));
    assert_eq!(ShareKind::from_code(2), Some(ShareKind::PlayAndChat));
    assert_eq!(ShareKind::from_code(-1), None);
    assert_eq!(ShareKind::from_code(3), None);

    let frame = share_frame(ShareKind::PlayAndChat, "  Grace  ", 2, 10_000);
    assert_eq!(
        frame.ok(),
        Some(json!({
            "type": "attenuate",
            "name": "Grace",
            "scopes": ["join", "chat", "input"],
            "expires_at": 10_000 + 2 * 3_600_000,
        }))
    );

    // Boundary rejections: empty, control char, > MAX_FRIEND_NAME_CHARS, 0h, > MAX_SHARE_HOURS, overflow.
    assert!(share_frame(ShareKind::Watch, "   ", 1, 0).is_err());
    assert!(share_frame(ShareKind::Watch, "a\tb", 1, 0).is_err());
    assert!(
        share_frame(
            ShareKind::Watch,
            &"z".repeat(MAX_FRIEND_NAME_CHARS + 1),
            1,
            0
        )
        .is_err()
    );
    assert!(share_frame(ShareKind::Watch, "Grace", 0, 0).is_err());
    assert!(share_frame(ShareKind::Watch, "Grace", MAX_SHARE_HOURS + 1, 0).is_err());
    assert!(share_frame(ShareKind::Watch, "Grace", 1, u64::MAX).is_err());

    let invite = json!({
        "type": "invite",
        "capability": "cap-secret-1",
        "display_name": "Grace",
    });
    assert_eq!(
        shared_capability(&invite).ok(),
        Some(SharedCapability {
            capability: "cap-secret-1".to_owned(),
            display_name: "Grace".to_owned(),
        })
    );
    assert!(
        shared_capability(&json!({"type": "invite", "capability": "", "display_name": "Grace"}))
            .is_err()
    );
    assert!(
        shared_capability(&json!({"type": "other", "capability": "c", "display_name": "Grace"}))
            .is_err()
    );
}

#[test]
fn provider_offers_and_notify_lifecycle_enforce_guards_and_rate_window() {
    assert_eq!(
        offer_frame(false).ok(),
        Some(json!({"type": "provider_offer", "providers": []}))
    );
    assert_eq!(
        offer_providers_frame(true, true).ok(),
        Some(json!({
            "type": "provider_offer",
            "providers": ["client.notify", "client.file.read"],
        }))
    );

    let mut provider = NotifyProvider::default();
    assert!(!provider.allowed());

    // Malformed, expired, unavailable, and not_granted checks.
    let (r_mal, h_mal) = provider.answer(&notify_request("", CLIENT_NOTIFY, json!({}), 5000), 100);
    assert_eq!(r_mal["error"], REFUSAL_MALFORMED);
    assert_eq!(h_mal, None);

    let (r_exp, _) = provider.answer(&notify_request("n1", CLIENT_NOTIFY, json!({}), 0), 100);
    assert_eq!(r_exp["error"], REFUSAL_EXPIRED);

    let (r_unavail, _) = provider.answer(
        &notify_request("n2", "client.unknown", json!({}), 5000),
        100,
    );
    assert_eq!(r_unavail["error"], REFUSAL_UNAVAILABLE);

    let (r_ng, _) = provider.answer(&notify_request("n3", CLIENT_NOTIFY, json!({}), 5000), 100);
    assert_eq!(r_ng["error"], REFUSAL_NOT_GRANTED);

    provider.set_allowed(true);
    assert!(provider.allowed());

    // Content-bearing fields and invalid head are refused.
    for field in ["text", "content", "body", "data", "message"] {
        let (rep, hint) = provider.answer(
            &notify_request("nf", CLIENT_NOTIFY, json!({ field: "payload" }), 5000),
            1000,
        );
        assert_eq!(rep["error"], REFUSAL_CONTENT_FORBIDDEN);
        assert_eq!(hint, None);
    }
    let (r_head, h_head) = provider.answer(
        &notify_request("nh", CLIENT_NOTIFY, json!({ "head": "not-a-u64" }), 5000),
        1000,
    );
    assert_eq!(r_head["error"], REFUSAL_INVALID_HEAD);
    assert_eq!(h_head, None);

    // Exhaust the remaining minute window (6 requests already consumed by forbidden/invalid checks).
    let remaining = HINTS_PER_MINUTE.saturating_sub(6);
    for i in 0..remaining {
        let (rep, hint) = provider.answer(
            &notify_request(
                &format!("ok-{i}"),
                CLIENT_NOTIFY,
                json!({ "head": i }),
                5000,
            ),
            1000 + u64::from(i),
        );
        assert_eq!(rep["ok"], true);
        assert_eq!(
            hint,
            Some(NotifyHint {
                head: Some(u64::from(i))
            })
        );
    }

    // Next hint inside the same 60s window is rate-limited.
    let (r_rl, h_rl) = provider.answer(
        &notify_request("rl", CLIENT_NOTIFY, json!({ "head": 99 }), 5000),
        2000,
    );
    assert_eq!(r_rl["error"], REFUSAL_RATE_LIMITED);
    assert_eq!(h_rl, None);

    // After 60_000 ms the window resets and accepts again.
    let (r_reset, h_reset) = provider.answer(
        &notify_request("reset", CLIENT_NOTIFY, json!({ "head": 100 }), 5000),
        62_000,
    );
    assert_eq!(r_reset["ok"], true);
    assert_eq!(h_reset, Some(NotifyHint { head: Some(100) }));

    // Revoking switches subsequent refusals to REFUSAL_REVOKED.
    provider.set_allowed(false);
    let (r_rev, _) = provider.answer(
        &notify_request("rev", CLIENT_NOTIFY, json!({}), 5000),
        63_000,
    );
    assert_eq!(r_rev["error"], REFUSAL_REVOKED);

    // needs_resync truth table.
    assert!(needs_resync(None, Some(5)));
    assert!(needs_resync(Some(5), None));
    assert!(needs_resync(Some(4), Some(5)));
    assert!(!needs_resync(Some(5), Some(5)));
    assert!(!needs_resync(Some(6), Some(5)));
}
