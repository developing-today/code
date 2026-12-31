//! Integration tests for `id_native_shell::providers` local grant isolation,
//! bounds composition, `client.notify` validation, rate limiting, revocation,
//! and local audit logging (`Refs #789`, `#10930`).

use id_native_shell::providers::{
    CLIENT_NOTIFY_PROVIDER, LocalBounds, ProviderAdapter, REFUSAL_CONTENT_FORBIDDEN,
    REFUSAL_EXPIRED, REFUSAL_INVALID_HEAD, REFUSAL_MALFORMED, REFUSAL_NOT_GRANTED,
    REFUSAL_RATE_LIMITED, REFUSAL_REVOKED, REFUSAL_UNAVAILABLE, notify_needs_resync,
};
use serde_json::json;

#[test]
fn local_bounds_compose_minimum_and_notify_resync_logic() {
    let a = LocalBounds {
        max_bytes: 8_192,
        per_minute: 30,
        in_flight: 4,
    };
    let b = LocalBounds {
        max_bytes: 4_096,
        per_minute: 60,
        in_flight: 2,
    };
    let composed = a.compose_minimum(b);
    assert_eq!(
        composed,
        LocalBounds {
            max_bytes: 4_096,
            per_minute: 30,
            in_flight: 2,
        }
    );

    assert!(notify_needs_resync(None, None));
    assert!(notify_needs_resync(None, Some(0)));
    assert!(notify_needs_resync(Some(5), None));
    assert!(!notify_needs_resync(Some(5), Some(5)));
    assert!(!notify_needs_resync(Some(6), Some(5)));
    assert!(notify_needs_resync(Some(5), Some(6)));
}

#[test]
fn provider_adapter_enforces_deny_by_default_bounds_revoke_and_audit() {
    let mut adapter = ProviderAdapter::new();
    let world = "world-alpha";
    let bounds = LocalBounds {
        max_bytes: 1_024,
        per_minute: 2,
        in_flight: 1,
    };

    // Malformed and expired frames are refused before grant lookup.
    let malformed = adapter.handle_request(world, &json!({ "provider": "" }), 100);
    assert_eq!(malformed["ok"], json!(false));
    assert_eq!(malformed["error"], json!(REFUSAL_MALFORMED));

    let expired = adapter.handle_request(
        world,
        &json!({ "nonce": "n0", "provider": CLIENT_NOTIFY_PROVIDER, "deadline_ms": 0 }),
        100,
    );
    assert_eq!(expired["ok"], json!(false));
    assert_eq!(expired["error"], json!(REFUSAL_EXPIRED));

    // Ungranted provider is refused (never grant-on-use).
    let ungranted = adapter.handle_request(
        world,
        &json!({
            "nonce": "n1",
            "provider": CLIENT_NOTIFY_PROVIDER,
            "deadline_ms": 5_000,
            "args": { "head": 7 }
        }),
        200,
    );
    assert_eq!(ungranted["ok"], json!(false));
    assert_eq!(ungranted["error"], json!(REFUSAL_NOT_GRANTED));

    // Grant without executor refuses provider_unavailable.
    adapter.grant(world, "client.custom.unwired", bounds);
    let unwired = adapter.handle_request(
        world,
        &json!({
            "nonce": "n2",
            "provider": "client.custom.unwired",
            "deadline_ms": 5_000,
            "args": {}
        }),
        300,
    );
    assert_eq!(unwired["ok"], json!(false));
    assert_eq!(unwired["error"], json!(REFUSAL_UNAVAILABLE));

    // Grant notify executor: valid hint succeeds, content field is forbidden,
    // invalid head is rejected, and per_minute=2 rate-limits the 3rd execution.
    adapter.grant_notify(world, bounds);
    assert!(adapter.is_granted(world, CLIENT_NOTIFY_PROVIDER));
    assert!(
        adapter
            .offered_providers(world)
            .contains(&CLIENT_NOTIFY_PROVIDER.to_owned())
    );

    let ok_hint = adapter.handle_request(
        world,
        &json!({
            "nonce": "n3",
            "provider": CLIENT_NOTIFY_PROVIDER,
            "deadline_ms": 5_000,
            "args": { "head": 42 }
        }),
        1_000,
    );
    assert_eq!(ok_hint["ok"], json!(true));

    let forbidden = adapter.handle_request(
        world,
        &json!({
            "nonce": "n4",
            "provider": CLIENT_NOTIFY_PROVIDER,
            "deadline_ms": 5_000,
            "args": { "head": 43, "body": "secret" }
        }),
        1_100,
    );
    assert_eq!(forbidden["ok"], json!(false));
    assert_eq!(forbidden["error"], json!(REFUSAL_CONTENT_FORBIDDEN));

    // Third call within the 60s window hits per_minute=2 rate limit.
    let limited = adapter.handle_request(
        world,
        &json!({
            "nonce": "n5",
            "provider": CLIENT_NOTIFY_PROVIDER,
            "deadline_ms": 5_000,
            "args": { "head": 44 }
        }),
        1_200,
    );
    assert_eq!(limited["ok"], json!(false));
    assert_eq!(limited["error"], json!(REFUSAL_RATE_LIMITED));

    // After 60_000 ms, window resets; non-unsigned head still fails validation.
    let bad_head = adapter.handle_request(
        world,
        &json!({
            "nonce": "n6",
            "provider": CLIENT_NOTIFY_PROVIDER,
            "deadline_ms": 5_000,
            "args": { "head": "not-a-number" }
        }),
        62_000,
    );
    assert_eq!(bad_head["ok"], json!(false));
    assert_eq!(bad_head["error"], json!(REFUSAL_INVALID_HEAD));

    // Immediate revoke removes the grant and produces REFUSAL_REVOKED.
    assert!(adapter.revoke(world, CLIENT_NOTIFY_PROVIDER));
    assert!(!adapter.is_granted(world, CLIENT_NOTIFY_PROVIDER));
    let revoked = adapter.handle_request(
        world,
        &json!({
            "nonce": "n7",
            "provider": CLIENT_NOTIFY_PROVIDER,
            "deadline_ms": 5_000,
            "args": { "head": 45 }
        }),
        63_000,
    );
    assert_eq!(revoked["ok"], json!(false));
    assert_eq!(revoked["error"], json!(REFUSAL_REVOKED));

    // Every single decision appended an audit entry.
    assert_eq!(adapter.audit_entries().len(), 9);
    let last = &adapter.audit_entries()[8];
    assert_eq!(last.nonce, "n7");
    assert_eq!(last.outcome, "refused");
    assert_eq!(last.reason.as_deref(), Some(REFUSAL_REVOKED));
}
