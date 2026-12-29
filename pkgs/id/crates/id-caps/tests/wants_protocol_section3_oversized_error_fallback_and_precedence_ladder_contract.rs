//! Contract tests for `WANTS_PROTOCOL.md` §3 (Response Events and Error Codes):
//! - `result_event` `MAX_EVENT_BYTES` fallback on both oversized `Ok(value)` and oversized
//!   `Err(CapError)` reasons (omitting `"reason"`), contrasted with `subscription_refused_event`
//! - All 7 standardized `CapError` advisory reason constructors and all 6 `*_with` constructors
//! - Full 7-step `CapLedger::decide_for` precedence ladder, `UNKNOWN_CAP_USAGE_KEY` aggregation,
//!   sensor consent gate under `"*"` + `grant_on_use`, and `set_allowed` filtering
//!
//! Refs #2341, #31813.

use std::collections::BTreeSet;

use id_caps::world_caps::{
    CapError, CapLedger, CapUsage, Decision, MAX_EVENT_BYTES, UNKNOWN_CAP_USAGE_KEY, result_event,
    subscription_refused_event,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn result_event_applies_max_event_bytes_fallback_to_ok_and_err_unlike_subscription_refused()
-> TestResult {
    let huge = "a".repeat(MAX_EVENT_BYTES);

    let ok_fallback: serde_json::Value =
        serde_json::from_str(&result_event("r-ok", Ok(serde_json::json!(huge))))?;
    assert_eq!(
        ok_fallback,
        serde_json::json!({"cap":"result","id":"r-ok","ok":false,"error":"result_too_large"})
    );
    assert!(ok_fallback.get("reason").is_none());

    let err_fallback: serde_json::Value = serde_json::from_str(&result_event(
        "r-err",
        Err(CapError::failed_with(huge.clone())),
    ))?;
    assert_eq!(
        err_fallback,
        serde_json::json!({"cap":"result","id":"r-err","ok":false,"error":"result_too_large"})
    );
    assert!(err_fallback.get("reason").is_none());

    // Unlike result_event, subscription_refused_event does not apply a MAX_EVENT_BYTES fallback.
    let sub_raw = subscription_refused_event("time.tick:1", &CapError::bad_args_with(huge.clone()));
    assert!(sub_raw.len() > MAX_EVENT_BYTES);
    let sub_json: serde_json::Value = serde_json::from_str(&sub_raw)?;
    assert_eq!(sub_json["cap"], "subscription");
    assert_eq!(sub_json["spec"], "time.tick:1");
    assert_eq!(sub_json["ok"], false);
    assert_eq!(sub_json["error"], "bad_args");
    assert_eq!(sub_json["reason"], huge);
    Ok(())
}

#[test]
fn cap_error_standardized_and_custom_reason_constructors_match_section3_table() {
    let standardized = [
        (CapError::device_lacks_affordance(), "unknown_cap", "device_lacks_affordance"),
        (CapError::asr_unavailable(), "failed", "asr_unavailable"),
        (CapError::consent_required(), "cap_denied", "consent_required"),
        (CapError::isolation_boundary_violation(), "cap_denied", "isolation_boundary_violation"),
        (CapError::os_permission_denied(), "cap_denied", "os_permission_denied"),
        (CapError::precision_ceiling(), "outside_ceiling", "precision_ceiling"),
        (CapError::no_fix(), "failed", "no_fix"),
    ];
    for (err, wire, reason) in standardized {
        assert_eq!(err.code(), wire);
        assert_eq!(err.reason().map(String::as_str), Some(reason));
    }

    let custom = [
        (CapError::denied_with("c1"), "cap_denied", "c1"),
        (CapError::unknown_with("c2"), "unknown_cap", "c2"),
        (CapError::bad_args_with("c3"), "bad_args", "c3"),
        (CapError::failed_with("c4"), "failed", "c4"),
        (CapError::actor_denied_with("c5"), "actor_denied", "c5"),
        (CapError::outside_ceiling_with("c6"), "outside_ceiling", "c6"),
    ];
    for (err, wire, reason) in custom {
        assert_eq!(err.code(), wire);
        assert_eq!(err.reason().map(String::as_str), Some(reason));
    }
    assert_eq!(CapError::result_too_large().code(), "result_too_large");
    assert_eq!(CapError::result_too_large().reason(), None);
}

#[test]
fn cap_ledger_decide_for_enforces_seven_step_precedence_and_set_allowed_filtering() {
    let mut ledger = CapLedger::new(
        BTreeSet::from(["*".to_owned(), "time.now".to_owned()]),
        true,
    );
    // set_allowed drops unknown names including "*".
    ledger.set_allowed(BTreeSet::from([
        "*".to_owned(),
        "not.a.real.cap".to_owned(),
        "time.now".to_owned(),
        "chat.say".to_owned(),
        "loc.current".to_owned(),
        "speech.transcribe".to_owned(),
        "speech.capture".to_owned(),
        "layout.inspect.background".to_owned(),
    ]));
    assert!(!ledger.allowed().contains("*"));
    assert!(!ledger.allowed().contains("not.a.real.cap"));

    // 1. Unknown capability -> Deny(unknown) & usage bucketed under "<unknown>".
    assert_eq!(
        ledger.decide_for("bogus.cap", false),
        Decision::Deny(CapError::unknown())
    );
    assert_eq!(
        ledger.usage().get(UNKNOWN_CAP_USAGE_KEY),
        Some(&CapUsage {
            allowed: 0,
            denied: 1,
        })
    );

    // 2. Known cap outside ceiling beats actor_permits=false and wildcard grant.
    assert_eq!(
        ledger.decide_for("random.u64", false),
        Decision::Deny(CapError::outside_ceiling())
    );

    // 3. actor_permits=false beats explicit grant when inside ceiling.
    assert_eq!(
        ledger.decide_for("time.now", false),
        Decision::Deny(CapError::actor_denied())
    );

    // 4. Wildcard "*" allows non-sensor cap inside ceiling.
    assert_eq!(ledger.decide("chat.say"), Decision::Allow);

    // 5. Ungranted sensor caps are never allowed by "*" or grant_on_use.
    for sensor in [
        "loc.current",
        "speech.transcribe",
        "speech.capture",
        "layout.inspect.background",
    ] {
        assert_eq!(
            ledger.decide(sensor),
            Decision::Deny(CapError::consent_required())
        );
        assert!(!ledger.granted().contains(sensor));
    }

    // 6 & 7. Without "*", grant_on_use=true yields AllowAndGrant and persists grant;
    // grant_on_use=false yields Deny(denied).
    let mut g_on = CapLedger::new(BTreeSet::new(), true);
    assert_eq!(g_on.decide("chat.say"), Decision::AllowAndGrant);
    assert!(g_on.granted().contains("chat.say"));
    assert_eq!(g_on.decide("chat.say"), Decision::Allow);

    let mut g_off = CapLedger::new(BTreeSet::new(), false);
    assert_eq!(g_off.decide("chat.say"), Decision::Deny(CapError::denied()));
}
