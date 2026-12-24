#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::world_caps::{
    CapLedger, Decision, LocationConsent, Subscription, is_known, parse_wants, validate_kv_key,
    validate_schedule_id,
};

#[test]
fn subscription_parsing_and_known_catalog_lookup_work() {
    assert_eq!(Subscription::parse("players"), Subscription::Players);
    assert_eq!(
        Subscription::parse("time.tick:1000"),
        Subscription::Tick(1000)
    );
    assert!(is_known("time.now"));
    assert!(!is_known("definitely.not.a.cap"));
}

#[test]
fn cap_ledger_enforces_grants_grant_on_use_and_actor_permission() {
    let mut ledger = CapLedger::new(BTreeSet::from(["time.now".to_owned()]), false);
    assert_eq!(ledger.decide("time.now"), Decision::Allow);
    assert!(matches!(ledger.decide("kv.read"), Decision::Deny(_)));
    assert!(matches!(
        ledger.decide_for("time.now", false),
        Decision::Deny(_)
    ));

    let mut gou = CapLedger::new(BTreeSet::new(), true);
    assert_eq!(gou.decide("time.now"), Decision::AllowAndGrant);
    assert!(gou.is_granted("time.now"));
}

#[test]
fn validators_and_wants_reject_malformed_inputs() {
    assert!(validate_kv_key("valid/key").is_ok());
    assert!(validate_kv_key("").is_err());
    assert!(validate_schedule_id("sched-1").is_ok());
    assert!(validate_schedule_id("").is_err());
    assert!(parse_wants("{\"v\": 1, \"subscribe\": [\"players\"], \"requests\": []}").is_ok());
    assert!(parse_wants("not json").is_err());
    assert!(LocationConsent::Granted.refusal().is_none());
    assert!(LocationConsent::ConsentRequired.refusal().is_some());
}
