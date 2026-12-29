//! Contract tests for `WANTS_PROTOCOL.md` §3 (`## 3. Response Events and Error Codes`).
//!
//! Verifies:
//! - Error-side `MAX_EVENT_BYTES` overflow in `result_event` (omitting
//!   `"reason"` on `result_too_large` replacement) vs no overflow replacement
//!   in `subscription_refused_event`.
//! - All 7 precedence steps of `CapLedger::decide_for(cap, actor_permits)`
//!   under conflicting grants, ceilings, actor scope, wildcard, sensor caps,
//!   and `grant_on_use`.
//! - All 7 standardized `CapError` advisory reason constructors, consent/mic
//!   refusal mappings, and `loc_watch_revocation_event`.

use std::collections::BTreeSet;

use id_caps::world_caps::{
    CapError, CapLedger, CapUsage, Decision, LocationConsent, MAX_EVENT_BYTES,
    SpeechCaptureConsent, SpeechMicrophone, UNKNOWN_CAP_USAGE_KEY, loc_watch_revocation_event,
    result_event, subscription_refused_event,
};

#[test]
fn error_side_max_event_bytes_overflow_asymmetry_between_result_and_subscription() {
    let base_err = result_event("r1", Err(CapError::failed_with("")));
    let exact_reason_len = MAX_EVENT_BYTES - base_err.len();

    let exact = result_event(
        "r1",
        Err(CapError::failed_with("r".repeat(exact_reason_len))),
    );
    assert_eq!(exact.len(), MAX_EVENT_BYTES);
    assert!(exact.contains(r#""error":"failed""#));
    assert!(exact.contains(r#""reason":"#));

    let overflow_reason = "r".repeat(exact_reason_len + 1);
    let overflow = result_event("r1", Err(CapError::failed_with(overflow_reason.clone())));
    assert_eq!(
        overflow,
        r#"{"cap":"result","error":"result_too_large","id":"r1","ok":false}"#
    );
    assert!(!overflow.contains(r#""reason""#));

    // `subscription_refused_event` does not apply a `MAX_EVENT_BYTES` fallback.
    let sub_refused =
        subscription_refused_event("time.tick:1000", &CapError::failed_with(overflow_reason));
    assert!(sub_refused.len() > MAX_EVENT_BYTES);
    assert!(sub_refused.contains(r#""cap":"subscription""#));
    assert!(sub_refused.contains(r#""error":"failed""#));
    assert!(sub_refused.contains(r#""reason":"#));
}

#[test]
fn decide_for_pairwise_precedence_matrix_matches_section3_order() {
    // Step 1 (unknown) beats actor_permits=false, wildcard "*", and grant_on_use=true.
    let mut ledger = CapLedger::new(BTreeSet::from(["*".to_owned()]), true);
    assert_eq!(
        ledger.decide_for("not.a.real.cap", false),
        Decision::Deny(CapError::unknown())
    );
    assert_eq!(
        ledger.usage().get(UNKNOWN_CAP_USAGE_KEY),
        Some(&CapUsage {
            allowed: 0,
            denied: 1,
        })
    );

    // Step 2 (outside ceiling) beats actor_permits=false, explicit grant, and grant_on_use=true;
    // `set_allowed` also drops unknown names including "*".
    let mut ledger = CapLedger::new(BTreeSet::from(["http.fetch".to_owned()]), true);
    ledger.set_allowed(BTreeSet::from([
        "*".to_owned(),
        "bogus.cap".to_owned(),
        "chat.say".to_owned(),
    ]));
    assert_eq!(ledger.allowed(), &BTreeSet::from(["chat.say".to_owned()]));
    assert_eq!(
        ledger.decide_for("http.fetch", false),
        Decision::Deny(CapError::outside_ceiling())
    );

    // Step 3 (actor_denied) beats explicit grant and grant_on_use=true (never mints a grant).
    let mut ledger = CapLedger::new(BTreeSet::from(["chat.say".to_owned()]), true);
    assert_eq!(
        ledger.decide_for("chat.say", false),
        Decision::Deny(CapError::actor_denied())
    );
    assert_eq!(
        ledger.decide_for("time.now", false),
        Decision::Deny(CapError::actor_denied())
    );
    assert!(!ledger.granted().contains("time.now"));

    // Step 5 (ungranted sensor cap) beats wildcard "*" and grant_on_use=true,
    // never minting a durable grant; explicit grant succeeds at Step 4.
    let mut ledger = CapLedger::new(BTreeSet::from(["*".to_owned()]), true);
    ledger.set_allowed(BTreeSet::from([
        "loc.position".to_owned(),
        "speech.capture".to_owned(),
        "layout.inspect.background".to_owned(),
    ]));
    for sensor in [
        "loc.position",
        "speech.capture",
        "layout.inspect.background",
    ] {
        assert_eq!(
            ledger.decide_for(sensor, true),
            Decision::Deny(CapError::consent_required())
        );
        assert!(!ledger.granted().contains(sensor));
    }
    ledger.set_granted(BTreeSet::from(["loc.position".to_owned()]));
    assert_eq!(ledger.decide_for("loc.position", true), Decision::Allow);

    // Step 6 (grant_on_use=true) mints durable grant, then Step 4 allows;
    // Step 7 (grant_on_use=false) denies.
    let mut gou_ledger = CapLedger::new(BTreeSet::new(), true);
    assert_eq!(gou_ledger.decide("time.now"), Decision::AllowAndGrant);
    assert!(gou_ledger.granted().contains("time.now"));
    assert_eq!(gou_ledger.decide("time.now"), Decision::Allow);

    let mut strict_ledger = CapLedger::new(BTreeSet::new(), false);
    assert_eq!(
        strict_ledger.decide("time.now"),
        Decision::Deny(CapError::denied())
    );
}

#[test]
fn standardized_advisory_reasons_consent_enums_and_revocation_event() {
    let cases = [
        (
            CapError::device_lacks_affordance(),
            "unknown_cap",
            "device_lacks_affordance",
        ),
        (CapError::asr_unavailable(), "failed", "asr_unavailable"),
        (
            CapError::consent_required(),
            "cap_denied",
            "consent_required",
        ),
        (
            CapError::isolation_boundary_violation(),
            "cap_denied",
            "isolation_boundary_violation",
        ),
        (
            CapError::os_permission_denied(),
            "cap_denied",
            "os_permission_denied",
        ),
        (
            CapError::precision_ceiling(),
            "outside_ceiling",
            "precision_ceiling",
        ),
        (CapError::no_fix(), "failed", "no_fix"),
    ];
    for (err, expected_code, expected_reason) in cases {
        assert_eq!(err.code(), expected_code);
        assert_eq!(err.reason().map(String::as_str), Some(expected_reason));
    }

    assert_eq!(LocationConsent::Granted.refusal(), None);
    assert_eq!(
        LocationConsent::ConsentRequired.refusal(),
        Some(CapError::consent_required())
    );
    assert_eq!(
        LocationConsent::OsPermissionDenied.refusal(),
        Some(CapError::os_permission_denied())
    );
    assert_eq!(SpeechCaptureConsent::Granted.refusal(), None);
    assert_eq!(
        SpeechCaptureConsent::ConsentRequired.refusal(),
        Some(CapError::consent_required())
    );
    assert_eq!(SpeechMicrophone::Available.refusal(), None);
    assert_eq!(
        SpeechMicrophone::Unavailable.refusal(),
        Some(CapError::device_lacks_affordance())
    );
    assert_eq!(
        loc_watch_revocation_event(),
        r#"{"cap":"loc.watch","event":"revoked","reason":"consent_withdrawn"}"#
    );
}
