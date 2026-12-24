//! Contract tests for `WANTS_PROTOCOL.md` section 3d: `CapLedger`, `Decision`,
//! `CapUsage`, and `CapsReport` state transitions, wildcard/sensor exclusion,
//! unknown-name bucket bounding, and backward-compatible report serialization.
//!
//! Refs #20792, #20785, #28216.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::world_caps::{
    CapError, CapLedger, CapUsage, CapsReport, Decision, PRODUCTION_CATALOG_ENTRIES,
    UNKNOWN_CAP_USAGE_KEY, default_ceiling_names, is_sensor_cap,
};
use proptest::prelude::*;
use serde_json::json;

#[test]
fn cap_ledger_new_initializes_default_ceiling_and_empty_usage() {
    let ledger = CapLedger::new(BTreeSet::new(), false);
    assert_eq!(ledger.allowed(), &default_ceiling_names());
    assert!(ledger.granted().is_empty());
    assert!(ledger.effective().is_empty());
    assert!(ledger.usage().is_empty());
    assert!(!ledger.grant_on_use());

    let grant_on_use_ledger = CapLedger::new(BTreeSet::from(["time.now".to_owned()]), true);
    assert!(grant_on_use_ledger.grant_on_use());
    assert!(grant_on_use_ledger.is_granted("time.now"));
    assert_eq!(
        grant_on_use_ledger.effective(),
        BTreeSet::from(["time.now".to_owned()])
    );
}

#[test]
fn cap_ledger_set_allowed_drops_unknown_and_wildcard_names() {
    let mut ledger = CapLedger::new(BTreeSet::new(), false);
    ledger.set_allowed(BTreeSet::from([
        "time.now".to_owned(),
        "loc.position".to_owned(),
        "*".to_owned(),
        "bogus.cap".to_owned(),
        UNKNOWN_CAP_USAGE_KEY.to_owned(),
    ]));

    assert_eq!(
        ledger.allowed(),
        &BTreeSet::from(["loc.position".to_owned(), "time.now".to_owned()])
    );
}

#[test]
fn cap_ledger_decide_for_enforces_exact_precedence_and_accounting() {
    let mut ledger = CapLedger::new(
        BTreeSet::from(["*".to_owned(), "exec.python".to_owned()]),
        true,
    );

    // 1. Unknown capability aggregates into UNKNOWN_CAP_USAGE_KEY bucket.
    assert_eq!(
        ledger.decide_for("attacker.cap.one", false),
        Decision::Deny(CapError::unknown())
    );
    assert_eq!(
        ledger.decide_for("attacker.cap.two", true),
        Decision::Deny(CapError::unknown())
    );
    assert!(!ledger.usage().contains_key("attacker.cap.one"));
    assert!(!ledger.usage().contains_key("attacker.cap.two"));
    assert_eq!(
        ledger.usage().get(UNKNOWN_CAP_USAGE_KEY),
        Some(&CapUsage {
            allowed: 0,
            denied: 2,
        })
    );

    // 2. Ceiling precedes actor scope, explicit grants, wildcard, and grant-on-use.
    assert!(!ledger.allowed().contains("exec.python"));
    assert_eq!(
        ledger.decide_for("exec.python", false),
        Decision::Deny(CapError::outside_ceiling())
    );
    assert_eq!(
        ledger.usage().get("exec.python"),
        Some(&CapUsage {
            allowed: 0,
            denied: 1,
        })
    );

    // 3. Actor scope precedes grants and grant-on-use.
    assert_eq!(
        ledger.decide_for("time.now", false),
        Decision::Deny(CapError::actor_denied())
    );
    assert_eq!(
        ledger.usage().get("time.now"),
        Some(&CapUsage {
            allowed: 0,
            denied: 1,
        })
    );

    // 4. Wildcard grants allowed non-sensor caps.
    assert_eq!(ledger.decide_for("time.now", true), Decision::Allow);
    assert_eq!(
        ledger.usage().get("time.now"),
        Some(&CapUsage {
            allowed: 1,
            denied: 1,
        })
    );

    // 5. Sensor caps ignore wildcard and grant-on-use, refusing with consent_required.
    let mut allowed_with_sensor = default_ceiling_names();
    allowed_with_sensor.insert("loc.position".to_owned());
    allowed_with_sensor.insert("speech.capture".to_owned());
    ledger.set_allowed(allowed_with_sensor);

    for sensor in ["loc.position", "speech.capture"] {
        assert_eq!(
            ledger.decide_for(sensor, true),
            Decision::Deny(CapError::consent_required())
        );
        assert!(
            !ledger.granted().contains(sensor),
            "grant-on-use must never mint durable grant for sensor '{sensor}'"
        );
        assert_eq!(
            ledger.usage().get(sensor),
            Some(&CapUsage {
                allowed: 0,
                denied: 1,
            })
        );
    }
}

#[test]
fn cap_ledger_grant_on_use_mints_durable_grant_only_for_allowed_non_sensor() {
    let mut ledger = CapLedger::new(BTreeSet::new(), true);

    // Actor denial must not mint a grant.
    assert_eq!(
        ledger.decide_for("time.now", false),
        Decision::Deny(CapError::actor_denied())
    );
    assert!(!ledger.granted().contains("time.now"));

    // First permitted use mints the durable grant; second returns Allow.
    assert_eq!(ledger.decide("time.now"), Decision::AllowAndGrant);
    assert!(ledger.granted().contains("time.now"));
    assert_eq!(ledger.decide("time.now"), Decision::Allow);
    assert_eq!(
        ledger.usage().get("time.now"),
        Some(&CapUsage {
            allowed: 2,
            denied: 1,
        })
    );

    // With grant_on_use = false, ungranted allowed non-sensor is denied.
    let mut strict = CapLedger::new(BTreeSet::new(), false);
    assert_eq!(
        strict.decide("time.now"),
        Decision::Deny(CapError::denied())
    );
    assert!(!strict.granted().contains("time.now"));
}

#[test]
fn cap_ledger_effective_and_is_granted_handle_wildcard_and_explicit_sensors() {
    let mut ledger = CapLedger::new(BTreeSet::from(["*".to_owned()]), false);
    ledger.set_allowed(BTreeSet::from([
        "time.now".to_owned(),
        "kv.get".to_owned(),
        "loc.position".to_owned(),
        "speech.transcribe".to_owned(),
    ]));

    assert!(ledger.is_granted("time.now"));
    assert!(ledger.is_granted("kv.get"));
    assert!(!ledger.is_granted("loc.position"));
    assert!(!ledger.is_granted("speech.transcribe"));
    assert_eq!(
        ledger.effective(),
        BTreeSet::from(["kv.get".to_owned(), "time.now".to_owned()])
    );

    // Explicitly granting a sensor cap admits only that sensor cap.
    ledger.set_granted(BTreeSet::from(["*".to_owned(), "loc.position".to_owned()]));
    assert!(ledger.is_granted("loc.position"));
    assert!(!ledger.is_granted("speech.transcribe"));
    assert_eq!(
        ledger.effective(),
        BTreeSet::from([
            "kv.get".to_owned(),
            "loc.position".to_owned(),
            "time.now".to_owned(),
        ])
    );
}

#[test]
fn caps_report_deserializes_legacy_payload_with_defaults_and_roundtrips_full() -> Result<(), String>
{
    let legacy_json = json!({
        "granted": ["time.now"],
        "requested": ["time.now", "kv.get"],
        "missing": ["kv.get"],
        "usage": {
            "time.now": { "allowed": 3, "denied": 0 },
            "kv.get": { "allowed": 0, "denied": 1 }
        },
        "policy": "deny",
        "catalog": ["time.now", "kv.get"]
    });

    let legacy: CapsReport = serde_json::from_value(legacy_json)
        .map_err(|err| format!("failed to parse legacy CapsReport: {err}"))?;
    assert!(legacy.ceiling.is_empty());
    assert!(legacy.effective.is_empty());
    assert_eq!(legacy.view_failures, 0);
    assert_eq!(
        legacy.usage.get("time.now"),
        Some(&CapUsage {
            allowed: 3,
            denied: 0,
        })
    );

    let full = CapsReport {
        granted: vec!["time.now".to_owned()],
        requested: vec!["time.now".to_owned()],
        missing: Vec::new(),
        usage: BTreeMap::from([(
            "time.now".to_owned(),
            CapUsage {
                allowed: 5,
                denied: 1,
            },
        )]),
        policy: "grant-on-use".to_owned(),
        catalog: vec!["time.now".to_owned()],
        ceiling: vec!["time.now".to_owned()],
        effective: vec!["time.now".to_owned()],
        view_failures: 2,
    };
    let encoded = serde_json::to_string(&full)
        .map_err(|err| format!("failed to serialize full CapsReport: {err}"))?;
    let decoded: CapsReport = serde_json::from_str(&encoded)
        .map_err(|err| format!("failed to deserialize full CapsReport: {err}"))?;
    assert_eq!(decoded, full);

    Ok(())
}

fn arb_cap_name() -> impl Strategy<Value = String> {
    prop_oneof![
        (0..PRODUCTION_CATALOG_ENTRIES.len())
            .prop_map(|idx| PRODUCTION_CATALOG_ENTRIES[idx].name.to_owned()),
        Just("unknown.probe.a".to_owned()),
        Just("unknown.probe.b".to_owned()),
    ]
}

proptest! {
    #[test]
    fn cap_ledger_usage_totals_and_effective_invariants_hold_under_random_ops(
        granted_subset in prop::collection::btree_set(arb_cap_name(), 0..6),
        include_wildcard in any::<bool>(),
        grant_on_use in any::<bool>(),
        calls in prop::collection::vec((arb_cap_name(), any::<bool>()), 0..24),
    ) {
        let mut granted = granted_subset;
        if include_wildcard {
            granted.insert("*".to_owned());
        }
        let mut ledger = CapLedger::new(granted, grant_on_use);

        let mut expected_calls: u64 = 0;
        for (cap, actor_permits) in calls {
            let decision = ledger.decide_for(&cap, actor_permits);
            expected_calls += 1;

            prop_assert!(
                !(is_sensor_cap(&cap) && matches!(decision, Decision::AllowAndGrant)),
                "sensor cap must never trigger AllowAndGrant"
            );
        }

        let total_recorded: u64 = ledger
            .usage()
            .values()
            .map(|u| u.allowed + u.denied)
            .sum();
        prop_assert_eq!(total_recorded, expected_calls);

        for name in ledger.effective() {
            prop_assert!(ledger.allowed().contains(&name));
            prop_assert!(ledger.is_granted(&name));
        }

        prop_assert!(!ledger.usage().contains_key("unknown.probe.a"));
        prop_assert!(!ledger.usage().contains_key("unknown.probe.b"));
    }
}
