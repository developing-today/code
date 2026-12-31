//! Contract tests pinning `WANTS_PROTOCOL.md` Section 3 (lines 233-252):
//! `CapLedger::decide_for` 7-step decision precedence, `CapLedger::decide`
//! delegation, `set_allowed` catalog filtering, `UNKNOWN_CAP_USAGE_KEY`
//! usage aggregation, sensor-cap isolation from `*` and `grant_on_use`,
//! and `effective()` authority expansion.

use std::collections::BTreeSet;

use id_caps::world_caps::{
    CapError, CapLedger, CapUsage, Decision, UNKNOWN_CAP_USAGE_KEY, is_known, is_sensor_cap,
};

fn str_set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

#[test]
fn set_allowed_drops_unknown_names_and_wildcard() {
    let mut ledger = CapLedger::new(BTreeSet::new(), false);
    ledger.set_allowed(str_set(&[
        "time.now",
        "loc.position",
        "*",
        "unknown.future.cap",
        UNKNOWN_CAP_USAGE_KEY,
    ]));

    assert_eq!(ledger.allowed(), &str_set(&["time.now", "loc.position"]));
    assert!(!ledger.allowed().contains("*"));
    assert!(!ledger.allowed().contains("unknown.future.cap"));
    assert!(!ledger.allowed().contains(UNKNOWN_CAP_USAGE_KEY));
}

#[test]
fn precedence_step1_unknown_beats_ceiling_and_actor_and_aggregates_usage() {
    let mut ledger = CapLedger::new(str_set(&["*"]), true);
    ledger.set_allowed(BTreeSet::new());

    assert!(!is_known("bogus.cap.alpha"));
    assert!(!is_known("bogus.cap.beta"));
    assert_eq!(UNKNOWN_CAP_USAGE_KEY, "<unknown>");

    assert_eq!(
        ledger.decide_for("bogus.cap.alpha", false),
        Decision::Deny(CapError::unknown())
    );
    assert_eq!(
        ledger.decide("bogus.cap.beta"),
        Decision::Deny(CapError::unknown())
    );

    assert_eq!(
        ledger.usage().get(UNKNOWN_CAP_USAGE_KEY),
        Some(&CapUsage {
            allowed: 0,
            denied: 2,
        })
    );
    assert!(!ledger.usage().contains_key("bogus.cap.alpha"));
    assert!(!ledger.usage().contains_key("bogus.cap.beta"));
    assert_eq!(ledger.usage().len(), 1);
}

#[test]
fn precedence_step2_outside_ceiling_beats_actor_and_wildcard_and_grant_on_use() {
    let mut ledger = CapLedger::new(str_set(&["time.now", "*"]), true);
    ledger.set_allowed(str_set(&["time.tick"]));

    assert!(is_known("time.now"));
    assert!(!ledger.is_granted("time.now"));
    assert_eq!(
        ledger.decide_for("time.now", false),
        Decision::Deny(CapError::outside_ceiling())
    );
    assert_eq!(
        ledger.decide("time.now"),
        Decision::Deny(CapError::outside_ceiling())
    );

    assert_eq!(
        ledger.usage().get("time.now"),
        Some(&CapUsage {
            allowed: 0,
            denied: 2,
        })
    );
}

#[test]
fn precedence_step3_actor_denied_beats_explicit_grant_and_never_mints_grant() {
    let mut granted_ledger = CapLedger::new(str_set(&["time.now"]), false);
    granted_ledger.set_allowed(str_set(&["time.now"]));

    assert_eq!(
        granted_ledger.decide_for("time.now", false),
        Decision::Deny(CapError::actor_denied())
    );
    assert_eq!(
        granted_ledger.usage().get("time.now"),
        Some(&CapUsage {
            allowed: 0,
            denied: 1,
        })
    );

    let mut grant_on_use_ledger = CapLedger::new(BTreeSet::new(), true);
    grant_on_use_ledger.set_allowed(str_set(&["time.tick"]));
    assert!(grant_on_use_ledger.grant_on_use());

    assert_eq!(
        grant_on_use_ledger.decide_for("time.tick", false),
        Decision::Deny(CapError::actor_denied())
    );
    assert!(!grant_on_use_ledger.granted().contains("time.tick"));
    assert_eq!(
        grant_on_use_ledger.usage().get("time.tick"),
        Some(&CapUsage {
            allowed: 0,
            denied: 1,
        })
    );
}

#[test]
fn precedence_step4_and_step5_wildcard_and_sensor_consent_isolation() {
    let sensor_caps = [
        "loc.position",
        "loc.watch",
        "speech.transcribe",
        "speech.capture",
        "layout.inspect.background",
    ];
    for cap in sensor_caps {
        assert!(is_sensor_cap(cap));
    }
    assert!(!is_sensor_cap("time.now"));
    assert!(!is_sensor_cap("time.tick"));

    let mut ledger = CapLedger::new(str_set(&["*"]), true);
    ledger.set_allowed(str_set(&[
        "time.now",
        "loc.position",
        "loc.watch",
        "speech.transcribe",
        "speech.capture",
        "layout.inspect.background",
    ]));

    // Step 4: wildcard allows non-sensor cap inside ceiling.
    assert!(ledger.is_granted("time.now"));
    assert_eq!(ledger.decide("time.now"), Decision::Allow);
    assert_eq!(
        ledger.usage().get("time.now"),
        Some(&CapUsage {
            allowed: 1,
            denied: 0,
        })
    );

    // Step 5: ungranted sensor caps refuse with consent_required even with `*` and grant_on_use=true,
    // and never mint a durable grant.
    for cap in sensor_caps {
        assert!(!ledger.is_granted(cap));
        assert_eq!(
            ledger.decide(cap),
            Decision::Deny(CapError::consent_required())
        );
        assert!(!ledger.granted().contains(cap));
        assert_eq!(
            ledger.usage().get(cap),
            Some(&CapUsage {
                allowed: 0,
                denied: 1,
            })
        );
    }

    // effective() expands `*` to non-sensor allowed caps only, unless a sensor cap is explicitly granted.
    assert_eq!(ledger.effective(), str_set(&["time.now"]));

    ledger.set_granted(str_set(&["*", "loc.position"]));
    assert!(ledger.is_granted("loc.position"));
    assert_eq!(ledger.effective(), str_set(&["time.now", "loc.position"]));
    assert_eq!(ledger.decide("loc.position"), Decision::Allow);
    assert_eq!(
        ledger.usage().get("loc.position"),
        Some(&CapUsage {
            allowed: 1,
            denied: 1,
        })
    );
}

#[test]
fn precedence_step6_and_step7_grant_on_use_vs_default_denied() {
    // Step 6: grant_on_use == true -> AllowAndGrant on first use, durably inserts into granted,
    // then Allow on subsequent use.
    let mut auto_ledger = CapLedger::new(BTreeSet::new(), true);
    auto_ledger.set_allowed(str_set(&["time.tick"]));

    assert!(!auto_ledger.granted().contains("time.tick"));
    assert_eq!(auto_ledger.decide("time.tick"), Decision::AllowAndGrant);
    assert!(auto_ledger.granted().contains("time.tick"));
    assert_eq!(auto_ledger.decide("time.tick"), Decision::Allow);
    assert_eq!(
        auto_ledger.usage().get("time.tick"),
        Some(&CapUsage {
            allowed: 2,
            denied: 0,
        })
    );

    // Step 7: grant_on_use == false and ungranted non-sensor cap -> Deny(CapError::denied()).
    let mut strict_ledger = CapLedger::new(BTreeSet::new(), false);
    strict_ledger.set_allowed(str_set(&["time.tick"]));
    assert!(!strict_ledger.grant_on_use());

    assert_eq!(
        strict_ledger.decide("time.tick"),
        Decision::Deny(CapError::denied())
    );
    assert!(!strict_ledger.granted().contains("time.tick"));
    assert_eq!(
        strict_ledger.usage().get("time.tick"),
        Some(&CapUsage {
            allowed: 0,
            denied: 1,
        })
    );
}
