//! Contract tests locking `WANTS_PROTOCOL.md` Section 1 (`parse_wants`,
//! `Subscription`, `Wants::caps`) end-to-end with `CapLedger::decide` and
//! `CapLedger::decide_for`.
//!
//! Pins:
//! - Exact `Subscription` enum ordering (`Players < Tick < LocWatch < Unknown`),
//!   `cap()` vs canonical `spec()` mapping, and `Wants::caps()` deduplication;
//! - End-to-end flow of parsed §1 subscriptions and requests (including
//!   `loc.watch`, unknown subscriptions, and control-char request caps) into
//!   `CapLedger::decide`, verifying default-ceiling exclusion, sensor consent
//!   refusal under `*` + `grant_on_use`, and shared `UNKNOWN_CAP_USAGE_KEY`
//!   bucketing; and
//! - `CapLedger::decide_for` precedence (unknown -> outside_ceiling ->
//!   actor_denied -> allow/consent/grant_on_use) confirming actor refusal never
//!   mints a durable grant.

use std::collections::BTreeSet;

use id_caps::world_caps::{
    CapError, CapLedger, Decision, MIN_LOC_WATCH_INTERVAL_MS, Subscription,
    UNKNOWN_CAP_USAGE_KEY, parse_wants,
};

#[test]
fn subscription_enum_variant_order_cap_and_canonical_spec_invariants() -> Result<(), String> {
    let doc = r#"{
        "v": 1,
        "subscribe": [
            "z.unknown",
            "loc.watch:10000",
            "time.tick:+00500",
            "a.unknown",
            "loc.watch",
            "players",
            "time.tick:1",
            "time.tick:500"
        ],
        "requests": [
            { "id": "r1", "cap": "time.tick", "args": null },
            { "id": "r2", "cap": "chat.say", "args": { "text": "hi" } }
        ]
    }"#;

    let wants = parse_wants(doc).map_err(|err| format!("valid wants doc failed: {err}"))?;
    let ordered: Vec<&Subscription> = wants.subscribe.iter().collect();

    assert_eq!(
        ordered,
        vec![
            &Subscription::Players,
            &Subscription::Tick(1),
            &Subscription::Tick(500),
            &Subscription::LocWatch(MIN_LOC_WATCH_INTERVAL_MS),
            &Subscription::LocWatch(10_000),
            &Subscription::Unknown(String::from("a.unknown")),
            &Subscription::Unknown(String::from("z.unknown")),
        ]
    );

    let canonical_specs: Vec<String> = ordered.iter().map(|sub| sub.spec()).collect();
    assert_eq!(
        canonical_specs,
        vec![
            String::from("players"),
            String::from("time.tick:1"),
            String::from("time.tick:500"),
            format!("loc.watch:{MIN_LOC_WATCH_INTERVAL_MS}"),
            String::from("loc.watch:10000"),
            String::from("a.unknown"),
            String::from("z.unknown"),
        ]
    );

    let sub_caps: Vec<&str> = ordered.iter().map(|sub| sub.cap()).collect();
    assert_eq!(
        sub_caps,
        vec![
            "players",
            "time.tick",
            "time.tick",
            "loc.watch",
            "loc.watch",
            "a.unknown",
            "z.unknown",
        ]
    );

    let expected_caps: BTreeSet<String> = [
        "a.unknown",
        "chat.say",
        "loc.watch",
        "players",
        "time.tick",
        "z.unknown",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    assert_eq!(wants.caps(), expected_caps);

    Ok(())
}

#[test]
fn parsed_wants_subscriptions_and_requests_flow_through_cap_ledger_decide() -> Result<(), String> {
    let doc = r#"{
        "v": 1,
        "subscribe": ["players", "time.tick:1000", "loc.watch", "custom.sub:1"],
        "requests": [
            { "id": "r-chat", "cap": "chat.say", "args": { "text": "ok" } },
            { "id": "r-ctrl", "cap": "bad\tcap", "args": null }
        ]
    }"#;

    let wants = parse_wants(doc).map_err(|err| format!("valid wants doc failed: {err}"))?;
    let mut granted = BTreeSet::new();
    granted.insert(String::from("*"));
    let mut ledger = CapLedger::new(granted, true);

    assert_eq!(ledger.decide("players"), Decision::Allow);
    assert_eq!(ledger.decide("time.tick"), Decision::Allow);
    assert_eq!(ledger.decide("chat.say"), Decision::Allow);

    // `loc.watch` is excluded from the default ceiling.
    assert_eq!(
        ledger.decide("loc.watch"),
        Decision::Deny(CapError::outside_ceiling())
    );

    // Even when admitted by ceiling with `*` + `grant_on_use`, sensor caps
    // still require explicit consent rather than silently minting a grant.
    let mut allowed = ledger.allowed().clone();
    allowed.insert(String::from("loc.watch"));
    ledger.set_allowed(allowed);
    assert_eq!(
        ledger.decide("loc.watch"),
        Decision::Deny(CapError::consent_required())
    );
    assert!(!ledger.granted().contains("loc.watch"));

    // Unknown subscription specs and control-char request caps both route to
    // `CapError::unknown()` and aggregate under `UNKNOWN_CAP_USAGE_KEY`.
    let unknown_sub = wants
        .subscribe
        .iter()
        .find(|sub| matches!(sub, Subscription::Unknown(_)))
        .ok_or_else(|| String::from("expected Subscription::Unknown entry"))?;
    assert_eq!(unknown_sub.cap(), "custom.sub:1");
    assert_eq!(
        ledger.decide(unknown_sub.cap()),
        Decision::Deny(CapError::unknown())
    );

    let ctrl_req = wants
        .requests
        .iter()
        .find(|req| req.id == "r-ctrl")
        .ok_or_else(|| String::from("expected r-ctrl request"))?;
    assert_eq!(ctrl_req.cap, "bad\tcap");
    assert_eq!(
        ledger.decide(&ctrl_req.cap),
        Decision::Deny(CapError::unknown())
    );

    let unknown_usage = ledger
        .usage()
        .get(UNKNOWN_CAP_USAGE_KEY)
        .ok_or_else(|| String::from("expected UNKNOWN_CAP_USAGE_KEY usage bucket"))?;
    assert_eq!(unknown_usage.allowed, 0);
    assert_eq!(unknown_usage.denied, 2);

    Ok(())
}

#[test]
fn cap_ledger_decide_for_precedence_and_actor_denial_never_mints_grant() {
    let mut ledger = CapLedger::new(BTreeSet::new(), true);

    // Precedence 1: unknown cap precedes ceiling and actor_permits = false.
    assert_eq!(
        ledger.decide_for("not.a.cap", false),
        Decision::Deny(CapError::unknown())
    );

    // Precedence 2: outside ceiling precedes actor_permits = false.
    assert_eq!(
        ledger.decide_for("loc.watch", false),
        Decision::Deny(CapError::outside_ceiling())
    );

    // Precedence 3: actor denial on an allowed cap refuses and does not grant.
    assert_eq!(
        ledger.decide_for("chat.say", false),
        Decision::Deny(CapError::actor_denied())
    );
    assert!(!ledger.granted().contains("chat.say"));

    // Once actor is permitted under grant_on_use = true, first use grants.
    assert_eq!(
        ledger.decide_for("chat.say", true),
        Decision::AllowAndGrant
    );
    assert!(ledger.granted().contains("chat.say"));
    assert_eq!(ledger.decide_for("chat.say", true), Decision::Allow);
}
