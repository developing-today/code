//! Contract and security tests for `id_android_remote::provider` (Refs #31492, Refs #32203).

use id_android_remote::check_client_frame;
use id_android_remote::file_read::CLIENT_FILE_READ;
use id_android_remote::provider::{
    CLIENT_NOTIFY, HINTS_PER_MINUTE, NotifyHint, NotifyProvider, REFUSAL_CONTENT_FORBIDDEN,
    REFUSAL_EXPIRED, REFUSAL_INVALID_HEAD, REFUSAL_MALFORMED, REFUSAL_NOT_GRANTED,
    REFUSAL_RATE_LIMITED, REFUSAL_REVOKED, REFUSAL_UNAVAILABLE, needs_resync, offer_frame,
    offer_providers_frame,
};
use serde_json::{Value, json};

fn notify_req(nonce: &str, provider: &str, args: Value, deadline_ms: u64) -> Value {
    json!({
        "type": "provider_request",
        "nonce": nonce,
        "provider": provider,
        "args": args,
        "deadline_ms": deadline_ms,
    })
}

#[test]
fn offer_providers_frame_covers_all_four_capability_combinations() -> Result<(), String> {
    let none = offer_providers_frame(false, false).map_err(|e| e.to_string())?;
    assert_eq!(none, json!({"type": "provider_offer", "providers": []}));
    assert_eq!(none, offer_frame(false).map_err(|e| e.to_string())?);

    let notify_only = offer_providers_frame(true, false).map_err(|e| e.to_string())?;
    assert_eq!(
        notify_only,
        json!({"type": "provider_offer", "providers": [CLIENT_NOTIFY]})
    );
    assert_eq!(notify_only, offer_frame(true).map_err(|e| e.to_string())?);

    let file_only = offer_providers_frame(false, true).map_err(|e| e.to_string())?;
    assert_eq!(
        file_only,
        json!({"type": "provider_offer", "providers": [CLIENT_FILE_READ]})
    );

    let both = offer_providers_frame(true, true).map_err(|e| e.to_string())?;
    assert_eq!(
        both,
        json!({"type": "provider_offer", "providers": [CLIENT_NOTIFY, CLIENT_FILE_READ]})
    );

    for frame in [&none, &notify_only, &file_only, &both] {
        let kind = check_client_frame(frame).map_err(|e| e.to_string())?;
        assert_eq!(kind, "provider_offer");
    }
    Ok(())
}

#[test]
fn notify_provider_grant_revoke_regrant_lifecycle() -> Result<(), String> {
    let mut provider = NotifyProvider::default();
    assert!(!provider.allowed());

    // Before first grant: REFUSAL_NOT_GRANTED.
    let (reply, hint) = provider.answer(&notify_req("n1", CLIENT_NOTIFY, json!({}), 1000), 10);
    assert_eq!(reply["ok"], false);
    assert_eq!(reply["error"], REFUSAL_NOT_GRANTED);
    assert_eq!(hint, None);
    check_client_frame(&reply).map_err(|e| e.to_string())?;

    // Disabling before ever granting still reports REFUSAL_NOT_GRANTED.
    provider.set_allowed(false);
    let (reply, _) = provider.answer(&notify_req("n2", CLIENT_NOTIFY, json!({}), 1000), 11);
    assert_eq!(reply["error"], REFUSAL_NOT_GRANTED);

    // Granting enables hints with missing head, explicit null head, and u64::MAX head.
    provider.set_allowed(true);
    assert!(provider.allowed());

    let (r_missing, h_missing) =
        provider.answer(&notify_req("n3", CLIENT_NOTIFY, json!({}), 5000), 20);
    assert_eq!(r_missing["ok"], true);
    assert_eq!(r_missing["result_hex"], "");
    assert_eq!(h_missing, Some(NotifyHint { head: None }));
    check_client_frame(&r_missing).map_err(|e| e.to_string())?;

    let (r_null, h_null) = provider.answer(
        &notify_req("n4", CLIENT_NOTIFY, json!({"head": null}), 5000),
        21,
    );
    assert_eq!(r_null["ok"], true);
    assert_eq!(h_null, Some(NotifyHint { head: None }));

    let (r_max, h_max) = provider.answer(
        &notify_req("n5", CLIENT_NOTIFY, json!({"head": u64::MAX}), 5000),
        22,
    );
    assert_eq!(r_max["ok"], true);
    assert_eq!(h_max, Some(NotifyHint { head: Some(u64::MAX) }));

    // Revoking switches refusals to REFUSAL_REVOKED.
    provider.set_allowed(false);
    assert!(!provider.allowed());
    let (r_revoked, h_revoked) =
        provider.answer(&notify_req("n6", CLIENT_NOTIFY, json!({"head": 1}), 5000), 23);
    assert_eq!(r_revoked["error"], REFUSAL_REVOKED);
    assert_eq!(h_revoked, None);
    check_client_frame(&r_revoked).map_err(|e| e.to_string())?;

    // Re-granting clears revoked state and accepts hints again.
    provider.set_allowed(true);
    let (r_regranted, h_regranted) =
        provider.answer(&notify_req("n7", CLIENT_NOTIFY, json!({"head": 42}), 5000), 24);
    assert_eq!(r_regranted["ok"], true);
    assert_eq!(h_regranted, Some(NotifyHint { head: Some(42) }));
    Ok(())
}

#[test]
fn notify_provider_refusal_precedence_forbidden_fields_and_bad_heads() -> Result<(), String> {
    let mut provider = NotifyProvider::default();

    // Missing nonce or provider is malformed before grant/deadline checks.
    let (r_no_nonce, _) = provider.answer(&notify_req("", CLIENT_NOTIFY, json!({}), 0), 100);
    assert_eq!(r_no_nonce["error"], REFUSAL_MALFORMED);

    let (r_no_provider, _) = provider.answer(&notify_req("m1", "", json!({}), 0), 100);
    assert_eq!(r_no_provider["error"], REFUSAL_MALFORMED);

    // Zero deadline is refused as expired before provider/grant checks.
    let (r_expired, _) = provider.answer(&notify_req("m2", "other.cap", json!({}), 0), 100);
    assert_eq!(r_expired["error"], REFUSAL_EXPIRED);

    // Unsupported provider is refused as unavailable even while not granted.
    let (r_unavail, _) = provider.answer(&notify_req("m3", CLIENT_FILE_READ, json!({}), 5000), 100);
    assert_eq!(r_unavail["error"], REFUSAL_UNAVAILABLE);

    provider.set_allowed(true);

    // All five content-bearing keys are refused when non-null.
    for key in ["text", "content", "body", "data", "message"] {
        let (reply, hint) = provider.answer(
            &notify_req("c1", CLIENT_NOTIFY, json!({ key: "payload" }), 5000),
            200,
        );
        assert_eq!(reply["error"], REFUSAL_CONTENT_FORBIDDEN, "key={key}");
        assert_eq!(hint, None);
        check_client_frame(&reply).map_err(|e| e.to_string())?;
    }

    // Explicit null on content-bearing keys is permitted (carries no content).
    let (r_null_fields, h_null_fields) = provider.answer(
        &notify_req(
            "c2",
            CLIENT_NOTIFY,
            json!({"text": null, "content": null, "body": null, "data": null, "message": null, "head": 9}),
            5000,
        ),
        201,
    );
    assert_eq!(r_null_fields["ok"], true);
    assert_eq!(h_null_fields, Some(NotifyHint { head: Some(9) }));

    // Non-u64 head values are refused with REFUSAL_INVALID_HEAD.
    for bad_head in [json!(-1), json!(1.5), json!("7"), json!(true), json!([]), json!({})] {
        let (reply, hint) = provider.answer(
            &notify_req("h1", CLIENT_NOTIFY, json!({"head": bad_head}), 5000),
            300,
        );
        assert_eq!(reply["error"], REFUSAL_INVALID_HEAD);
        assert_eq!(hint, None);
        check_client_frame(&reply).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[test]
fn notify_provider_rate_window_bounds_and_clock_rollback_saturation() {
    let mut provider = NotifyProvider::default();
    provider.set_allowed(true);

    let start = 10_000_u64;
    for i in 0..HINTS_PER_MINUTE {
        let (reply, hint) = provider.answer(
            &notify_req("w", CLIENT_NOTIFY, json!({"head": i}), 5000),
            start + u64::from(i),
        );
        assert_eq!(reply["ok"], true);
        assert_eq!(hint, Some(NotifyHint { head: Some(u64::from(i)) }));
    }

    // 31st request inside the 60s window is rate-limited.
    let (limited, hint) =
        provider.answer(&notify_req("w31", CLIENT_NOTIFY, json!({}), 5000), start + 59_999);
    assert_eq!(limited["error"], REFUSAL_RATE_LIMITED);
    assert_eq!(hint, None);

    // Clock moving backwards stays within the same window via saturating_sub.
    let (rollback, _) =
        provider.answer(&notify_req("w32", CLIENT_NOTIFY, json!({}), 5000), start - 500);
    assert_eq!(rollback["error"], REFUSAL_RATE_LIMITED);

    // At exactly start + 60_000ms, the window resets.
    let (reset_ok, hint_ok) = provider.answer(
        &notify_req("w33", CLIENT_NOTIFY, json!({"head": 99}), 5000),
        start + 60_000,
    );
    assert_eq!(reset_ok["ok"], true);
    assert_eq!(hint_ok, Some(NotifyHint { head: Some(99) }));
}

#[test]
fn needs_resync_truth_table() {
    assert!(needs_resync(None, None));
    assert!(needs_resync(None, Some(0)));
    assert!(needs_resync(Some(0), None));
    assert!(!needs_resync(Some(0), Some(0)));
    assert!(needs_resync(Some(4), Some(5)));
    assert!(!needs_resync(Some(5), Some(5)));
    assert!(!needs_resync(Some(6), Some(5)));
    assert!(needs_resync(Some(u64::MAX - 1), Some(u64::MAX)));
    assert!(!needs_resync(Some(u64::MAX), Some(u64::MAX)));
}
