//! Contract tests for `WANTS_PROTOCOL.md` Section 3 (`## 3. Response Events and Error Codes`):
//! `CapsReport` JSON round-trip and backward-compatible default deserialization,
//! `CapLedger::set_allowed`/`set_granted`/`effective` dynamic reconfiguration,
//! deny-by-default (`grant_on_use == false`) Step 5 vs Step 7 behavior, and
//! error-path `MAX_EVENT_BYTES` overflow replacement on `result_event`.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::world_caps::{
    CapError, CapLedger, CapUsage, CapsReport, Decision, MAX_EVENT_BYTES, UNKNOWN_CAP_USAGE_KEY,
    result_event,
};

#[test]
fn caps_report_roundtrips_and_defaults_legacy_fields() {
    let legacy_json = r#"{
        "granted": ["time.now"],
        "requested": ["time.now", "kv.get"],
        "missing": ["kv.get"],
        "usage": {
            "<unknown>": {"allowed": 0, "denied": 2},
            "time.now": {"allowed": 3, "denied": 0}
        },
        "policy": "deny",
        "catalog": ["time.now", "kv.get"]
    }"#;

    let decoded = serde_json::from_str::<CapsReport>(legacy_json);
    assert!(decoded.is_ok());
    if let Ok(report) = decoded {
        assert_eq!(report.granted, vec!["time.now"]);
        assert_eq!(report.missing, vec!["kv.get"]);
        assert_eq!(report.policy, "deny");
        assert!(report.ceiling.is_empty());
        assert!(report.effective.is_empty());
        assert_eq!(report.view_failures, 0);
        assert_eq!(
            report.usage.get(UNKNOWN_CAP_USAGE_KEY),
            Some(&CapUsage {
                allowed: 0,
                denied: 2,
            })
        );
    }

    let full = CapsReport {
        granted: vec!["*".to_owned(), "loc.watch".to_owned()],
        requested: vec!["time.now".to_owned(), "loc.watch".to_owned()],
        missing: Vec::new(),
        usage: BTreeMap::from([(
            "time.now".to_owned(),
            CapUsage {
                allowed: 1,
                denied: 0,
            },
        )]),
        policy: "grant-on-use".to_owned(),
        catalog: vec!["time.now".to_owned(), "loc.watch".to_owned()],
        ceiling: vec!["time.now".to_owned(), "loc.watch".to_owned()],
        effective: vec!["time.now".to_owned(), "loc.watch".to_owned()],
        view_failures: 4,
    };
    let encoded = serde_json::to_string(&full);
    assert!(encoded.is_ok());
    if let Ok(json) = encoded {
        let roundtrip = serde_json::from_str::<CapsReport>(&json);
        assert_eq!(roundtrip.ok(), Some(full));
    }
}

#[test]
fn ledger_set_allowed_and_set_granted_recompute_effective_and_decisions() {
    let mut ledger = CapLedger::new(BTreeSet::from(["*".to_owned()]), false);
    assert!(!ledger.grant_on_use());

    ledger.set_allowed(BTreeSet::from([
        "time.now".to_owned(),
        "loc.watch".to_owned(),
        "nonexistent.cap".to_owned(),
    ]));
    assert_eq!(
        ledger.allowed(),
        &BTreeSet::from(["time.now".to_owned(), "loc.watch".to_owned()])
    );
    assert_eq!(ledger.effective(), BTreeSet::from(["time.now".to_owned()]));
    assert!(ledger.is_granted("time.now"));
    assert!(!ledger.is_granted("loc.watch"));

    ledger.set_granted(BTreeSet::from(["*".to_owned(), "loc.watch".to_owned()]));
    assert_eq!(
        ledger.effective(),
        BTreeSet::from(["time.now".to_owned(), "loc.watch".to_owned()])
    );
    assert!(ledger.is_granted("loc.watch"));
    assert_eq!(ledger.decide("loc.watch"), Decision::Allow);

    // Narrowing the ceiling immediately revokes effective authority.
    ledger.set_allowed(BTreeSet::from(["time.now".to_owned()]));
    assert!(!ledger.is_granted("loc.watch"));
    assert_eq!(
        ledger.decide("loc.watch"),
        Decision::Deny(CapError::outside_ceiling())
    );
}

#[test]
fn deny_by_default_distinguishes_sensor_consent_from_plain_denial() {
    let mut ledger = CapLedger::new(BTreeSet::new(), false);
    ledger.set_allowed(BTreeSet::from([
        "time.now".to_owned(),
        "speech.capture".to_owned(),
    ]));

    assert_eq!(
        ledger.decide("speech.capture"),
        Decision::Deny(CapError::consent_required())
    );
    assert_eq!(
        ledger.decide("time.now"),
        Decision::Deny(CapError::denied())
    );
    assert!(ledger.granted().is_empty());
    assert_eq!(
        ledger.usage().get("speech.capture"),
        Some(&CapUsage {
            allowed: 0,
            denied: 1,
        })
    );
    assert_eq!(
        ledger.usage().get("time.now"),
        Some(&CapUsage {
            allowed: 0,
            denied: 1,
        })
    );
}

#[test]
fn oversized_error_reason_is_replaced_with_result_too_large() {
    let huge_reason = "r".repeat(MAX_EVENT_BYTES);
    let wire = result_event("req-err-huge", Err(CapError::failed_with(huge_reason)));
    assert!(wire.len() <= MAX_EVENT_BYTES);

    let parsed = serde_json::from_str::<serde_json::Value>(&wire);
    assert!(parsed.is_ok());
    if let Ok(val) = parsed {
        assert_eq!(val["cap"], "result");
        assert_eq!(val["id"], "req-err-huge");
        assert_eq!(val["ok"], false);
        assert_eq!(val["error"], "result_too_large");
        assert!(val.get("reason").is_none());
    }
}
