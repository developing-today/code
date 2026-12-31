//! Contract tests for `WANTS_PROTOCOL.md` Section 3 (lines 231-251):
//! 7-step `CapLedger::decide_for` precedence, `set_allowed` filtering,
//! `effective()` wildcard/sensor semantics, and `usage()` accounting.

use std::collections::BTreeSet;

use id_caps::world_caps::{
    CapError, CapLedger, CapUsage, Decision, UNKNOWN_CAP_USAGE_KEY, is_known, is_sensor_cap,
};

fn string_set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

#[test]
fn section3_set_allowed_drops_unknown_names_and_wildcard() {
    let mut ledger = CapLedger::new(BTreeSet::new(), false);
    ledger.set_allowed(string_set(&[
        "time.now",
        "*",
        "not.a.real.cap",
        "loc.position",
        "",
    ]));

    assert_eq!(ledger.allowed(), &string_set(&["time.now", "loc.position"]));
    assert!(!ledger.allowed().contains("*"));
    assert!(!ledger.allowed().contains("not.a.real.cap"));
}

#[test]
fn section3_decide_for_step1_unknown_aggregates_under_unknown_usage_key() {
    let mut ledger = CapLedger::new(string_set(&["*"]), true);
    ledger.set_allowed(string_set(&["time.now"]));

    // Step 1 wins even when actor_permits is false and grant_on_use is true.
    assert_eq!(
        ledger.decide_for("bogus.cap.alpha", false),
        Decision::Deny(CapError::unknown())
    );
    assert_eq!(
        ledger.decide("bogus.cap.beta"),
        Decision::Deny(CapError::unknown())
    );

    assert_eq!(UNKNOWN_CAP_USAGE_KEY, "<unknown>");
    assert_eq!(
        ledger.usage().get(UNKNOWN_CAP_USAGE_KEY),
        Some(&CapUsage {
            allowed: 0,
            denied: 2,
        })
    );
    assert!(!ledger.usage().contains_key("bogus.cap.alpha"));
    assert!(!ledger.usage().contains_key("bogus.cap.beta"));
}

#[test]
fn section3_decide_for_step2_outside_ceiling_beats_actor_wildcard_and_grant_on_use() {
    assert!(is_known("kv.get"));
    let mut ledger = CapLedger::new(string_set(&["kv.get", "*"]), true);
    ledger.set_allowed(string_set(&["time.now"]));

    // Step 2 (outside ceiling) precedes step 3 (actor_permits == false),
    // step 4 (explicit/wildcard grant), and step 6 (grant_on_use).
    assert_eq!(
        ledger.decide_for("kv.get", false),
        Decision::Deny(CapError::outside_ceiling())
    );
    assert_eq!(
        ledger.decide("kv.get"),
        Decision::Deny(CapError::outside_ceiling())
    );
    assert!(!ledger.is_granted("kv.get"));
    assert_eq!(
        ledger.usage().get("kv.get"),
        Some(&CapUsage {
            allowed: 0,
            denied: 2,
        })
    );
}

#[test]
fn section3_decide_for_step3_actor_denied_beats_explicit_grant_and_grant_on_use() {
    let mut ledger = CapLedger::new(string_set(&["time.now"]), true);
    ledger.set_allowed(string_set(&["time.now", "kv.get"]));

    // Explicit grant still denied when actor lacks scope.
    assert_eq!(
        ledger.decide_for("time.now", false),
        Decision::Deny(CapError::actor_denied())
    );
    // Ungranted cap with grant_on_use == true is denied and never minted.
    assert_eq!(
        ledger.decide_for("kv.get", false),
        Decision::Deny(CapError::actor_denied())
    );
    assert!(!ledger.granted().contains("kv.get"));
    assert_eq!(
        ledger.usage().get("time.now"),
        Some(&CapUsage {
            allowed: 0,
            denied: 1,
        })
    );
    assert_eq!(
        ledger.usage().get("kv.get"),
        Some(&CapUsage {
            allowed: 0,
            denied: 1,
        })
    );
}

#[test]
fn section3_decide_for_step4_and_step5_wildcard_excludes_sensors_and_never_mints_sensor_grant() {
    let sensors = [
        "loc.position",
        "loc.watch",
        "speech.transcribe",
        "speech.capture",
        "layout.inspect.background",
    ];
    for sensor in sensors {
        assert!(is_sensor_cap(sensor));
    }
    assert!(!is_sensor_cap("time.now"));
    assert!(!is_sensor_cap("kv.get"));

    let mut ledger = CapLedger::new(string_set(&["*", "loc.position"]), true);
    ledger.set_allowed(string_set(&[
        "time.now",
        "loc.position",
        "loc.watch",
        "speech.transcribe",
        "speech.capture",
        "layout.inspect.background",
    ]));

    // Wildcard allows non-sensor cap (step 4).
    assert_eq!(ledger.decide("time.now"), Decision::Allow);
    // Explicitly granted sensor cap is allowed (step 4).
    assert_eq!(ledger.decide("loc.position"), Decision::Allow);

    // Ungranted sensor caps hit step 5 (consent_required) despite `*` and grant_on_use == true.
    for ungranted_sensor in [
        "loc.watch",
        "speech.transcribe",
        "speech.capture",
        "layout.inspect.background",
    ] {
        assert_eq!(
            ledger.decide(ungranted_sensor),
            Decision::Deny(CapError::consent_required())
        );
        assert!(!ledger.granted().contains(ungranted_sensor));
        assert!(!ledger.is_granted(ungranted_sensor));
    }
}

#[test]
fn section3_decide_for_step6_grant_on_use_and_step7_default_deny() {
    let mut g_on_use = CapLedger::new(BTreeSet::new(), true);
    g_on_use.set_allowed(string_set(&["kv.set"]));
    assert!(g_on_use.grant_on_use());

    // Step 6: first use mints durable grant and returns AllowAndGrant.
    assert_eq!(g_on_use.decide("kv.set"), Decision::AllowAndGrant);
    assert!(g_on_use.granted().contains("kv.set"));
    // Subsequent use hits step 4 and returns Allow.
    assert_eq!(g_on_use.decide("kv.set"), Decision::Allow);
    assert_eq!(
        g_on_use.usage().get("kv.set"),
        Some(&CapUsage {
            allowed: 2,
            denied: 0,
        })
    );

    // Step 7: grant_on_use == false denies ungranted non-sensor cap with cap_denied.
    let mut strict = CapLedger::new(BTreeSet::new(), false);
    strict.set_allowed(string_set(&["kv.set"]));
    assert!(!strict.grant_on_use());
    assert_eq!(strict.decide("kv.set"), Decision::Deny(CapError::denied()));
    assert!(!strict.granted().contains("kv.set"));
    assert_eq!(
        strict.usage().get("kv.set"),
        Some(&CapUsage {
            allowed: 0,
            denied: 1,
        })
    );
}

#[test]
fn section3_effective_set_intersects_allowed_and_respects_wildcard_sensor_exclusion() {
    let mut ledger = CapLedger::new(string_set(&["*", "loc.position", "kv.set"]), false);
    ledger.set_allowed(string_set(&[
        "time.now",
        "kv.get",
        "loc.position",
        "loc.watch",
        "speech.transcribe",
    ]));

    // Wildcard expands to allowed non-sensors plus explicitly granted allowed sensors;
    // `kv.set` is outside allowed ceiling so excluded; `loc.watch` and `speech.transcribe`
    // are ungranted sensors so excluded.
    assert_eq!(
        ledger.effective(),
        string_set(&["time.now", "kv.get", "loc.position"])
    );

    // Switching granted set without wildcard takes exact intersection with allowed.
    ledger.set_granted(string_set(&["time.now", "kv.set", "loc.watch"]));
    assert_eq!(
        ledger.effective(),
        string_set(&["time.now", "loc.watch"])
    );
}
