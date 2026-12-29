//! Property-based tests for `agent_quota_ledger` and `cap_state` invariants.
//!
//! Covers:
//! - `AgentQuotaLedger` rejoin spend preservation, monotonic spend, safe replenishment (`every_secs >= 1`), and JSON round-trip
//! - `QuotaLedgerStore` exclusive checkout, stale-generation close rejection, `restore` round-trip, and `spend_by_role` aggregation
//! - `CapStateEvent` construction from `EvalOutcome`, canonical JSON round-trip, and `from_json` validation rejections
//! - Cross-module invariant binding `CapStateEvent` admission to a checked-out `AgentQuotaLedger`

use std::collections::{BTreeMap, BTreeSet};

use id_caps::agent_quota_ledger::{AgentQuotaLedger, QuotaLedgerStore, spend_by_role};
use id_caps::cap_expr::{
    CapExpr, CapOfferSet, CapRequirementsDoc, EvalContext, OptionalClause, ShortfallReason,
    evaluate_requirements,
};
use id_caps::cap_state::{
    CAP_STATE_KIND, CAP_STATE_PARTICIPANT, CAP_STATE_VERSION, CapStateError, CapStateEvent,
    CapStateOptional,
};
use id_caps::mcp_policy::Quota;
use id_caps::role_config::{QuotaClass, Replenishment};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

fn quota_class(budget_calls: u64, every: Option<(u64, u64)>) -> QuotaClass {
    QuotaClass {
        budget: Quota {
            frames: budget_calls.saturating_mul(2),
            tool_calls: budget_calls,
            program_invocations: budget_calls,
        },
        replenishment: every.map(|(every_secs, amount)| Replenishment {
            every_secs,
            amount: Quota {
                frames: amount.saturating_mul(2),
                tool_calls: amount,
                program_invocations: amount,
            },
        }),
    }
}

fn call_quota(calls: u64) -> Quota {
    Quota {
        frames: 0,
        tool_calls: calls,
        program_invocations: 0,
    }
}

proptest! {
    #[test]
    fn ledger_reopen_preserves_spend_and_can_admit_matches_charge(
        agent_byte in any::<u8>(),
        budget_calls in 1u64..100u64,
        charges in prop::collection::vec(0u64..25u64, 1..12),
        t0 in 0u64..1_000_000u64,
        dt in 1u64..500u64,
    ) {
        let agent = [agent_byte; 32];
        let class = quota_class(budget_calls, None);
        let mut ledger = AgentQuotaLedger::open(agent, "arena", "scout", class.clone(), t0);

        let mut now = t0;
        let mut expected_spent: u64 = 0;

        for c in charges {
            now = now.saturating_add(dt);
            let q = call_quota(c);
            let admit = ledger.can_admit(now, q);
            let res = ledger.charge(now, q);
            prop_assert_eq!(res.is_ok(), admit);
            if res.is_ok() {
                expected_spent = expected_spent.saturating_add(c);
            }
            prop_assert_eq!(ledger.spend_at(now).tool_calls, expected_spent);
            prop_assert!(ledger.spend_at(now).tool_calls <= budget_calls);
        }

        // JSON round-trip + reopen must preserve spend without resetting budget.
        let encoded = match serde_json::to_string(&ledger) {
            Ok(s) => s,
            Err(e) => return Err(TestCaseError::fail(format!("serialize failed: {e}"))),
        };
        let mut rejoined: AgentQuotaLedger = match serde_json::from_str(&encoded) {
            Ok(v) => v,
            Err(e) => return Err(TestCaseError::fail(format!("deserialize failed: {e}"))),
        };
        prop_assert_eq!(&rejoined, &ledger);

        let after_rejoin = now.saturating_add(10);
        rejoined.reopen("scout", class, after_rejoin);
        prop_assert_eq!(rejoined.spend(after_rejoin).tool_calls, expected_spent);
        prop_assert_eq!(rejoined.agent_key(), &agent);
        prop_assert_eq!(rejoined.world(), "arena");
        prop_assert_eq!(rejoined.role(), "scout");
    }

    #[test]
    fn ledger_replenishment_with_positive_cadence_saturates_to_zero(
        budget_calls in 10u64..200u64,
        spend_calls in 1u64..200u64,
        every_secs in 1u64..600u64,
        replenish_amount in 1u64..50u64,
        ticks in 0u64..10u64,
    ) {
        let initial_spend = spend_calls.min(budget_calls);
        let class = quota_class(budget_calls, Some((every_secs, replenish_amount)));
        let mut ledger = AgentQuotaLedger::open([3u8; 32], "w", "worker", class, 100);
        if let Err(e) = ledger.charge(100, call_quota(initial_spend)) {
            return Err(TestCaseError::fail(format!("unexpected refusal: {e:?}")));
        }

        let elapsed = every_secs.saturating_mul(ticks);
        let later = 100u64.saturating_add(elapsed);
        let expected_after = initial_spend.saturating_sub(ticks.saturating_mul(replenish_amount));
        prop_assert_eq!(ledger.spend_at(later).tool_calls, expected_after);
        prop_assert_eq!(ledger.spend(later).tool_calls, expected_after);
    }

    #[test]
    fn quota_ledger_store_enforces_exclusive_checkout_and_generation_fencing(
        agent_byte in any::<u8>(),
        budget_calls in 2u64..50u64,
        charge_calls in 1u64..50u64,
    ) {
        let agent = [agent_byte; 32];
        let class = quota_class(budget_calls, None);
        let mut store = QuotaLedgerStore::new();

        let mut handle = match store.open(agent, "world-a", "builder", class.clone(), 10) {
            Ok(h) => h,
            Err(e) => return Err(TestCaseError::fail(format!("first open failed: {e:?}"))),
        };
        prop_assert!(store.is_checked_out(&agent, "world-a"));

        // Second open while checked out must fail with LedgerCheckedOut.
        let second = store.open(agent, "world-a", "builder", class.clone(), 11);
        prop_assert!(second.is_err());

        // Stale clone from before release should fail to close after release+reopen.
        let stale_clone = handle.clone();
        let charge_amt = charge_calls.min(budget_calls);
        let _ = handle.charge(12, call_quota(charge_amt));
        prop_assert!(store.close(handle));
        prop_assert!(!store.is_checked_out(&agent, "world-a"));
        prop_assert_eq!(
            store.spend_for_agent(&agent, "world-a", 13).map(|q| q.tool_calls),
            Some(charge_amt)
        );

        // Stale handle from older generation is rejected after reopen.
        let handle2 = match store.open(agent, "world-a", "builder", class, 14) {
            Ok(h) => h,
            Err(e) => return Err(TestCaseError::fail(format!("reopen failed: {e:?}"))),
        };
        prop_assert!(!store.close(stale_clone));
        prop_assert!(store.close(handle2));

        // Restore round-trip preserves ledgers and role totals.
        let restored = QuotaLedgerStore::restore(store.ledgers());
        prop_assert_eq!(restored.spend_by_role(15), store.spend_by_role(15));
    }

    #[test]
    fn spend_by_role_aggregates_ledgers_deterministically(
        a_spend in 0u64..50u64,
        b_spend in 0u64..50u64,
        c_spend in 0u64..50u64,
    ) {
        let class = quota_class(100, None);
        let mut l1 = AgentQuotaLedger::open([1u8; 32], "w", "alpha", class.clone(), 0);
        let mut l2 = AgentQuotaLedger::open([2u8; 32], "w", "alpha", class.clone(), 0);
        let mut l3 = AgentQuotaLedger::open([3u8; 32], "w", "beta", class, 0);
        let _ = l1.charge(1, call_quota(a_spend));
        let _ = l2.charge(1, call_quota(b_spend));
        let _ = l3.charge(1, call_quota(c_spend));

        let mut list = vec![l1, l2, l3];
        let totals = spend_by_role(&mut list, 2);
        prop_assert_eq!(
            totals.get("alpha").map(|q| q.tool_calls),
            Some(a_spend.saturating_add(b_spend))
        );
        prop_assert_eq!(totals.get("beta").map(|q| q.tool_calls), Some(c_spend));
    }

    #[test]
    fn cap_state_event_round_trips_canonically_and_validates_invariants(
        offer_storage in any::<bool>(),
        deny_storage in any::<bool>(),
    ) {
        let doc = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::atom("http.fetch"),
            optional: vec![OptionalClause {
                id: "cache".to_owned(),
                expr: CapExpr::atom("fs.sandbox.write"),
                degrade_note: Some("Operating without cache.".to_owned()),
            }],
        };
        let host = if offer_storage {
            CapOfferSet::from_names(["http.fetch", "fs.sandbox.write"])
        } else {
            CapOfferSet::from_names(["http.fetch"])
        };
        let mut denied = BTreeSet::new();
        if deny_storage {
            denied.insert("fs.sandbox.write".to_owned());
        }
        let ctx = EvalContext {
            registry: &PROVIDER_REGISTRY,
            host_ceiling: &host,
            client_offers: &host,
            user_denied: &denied,
            release_digest: "sha256:083857z-test",
        };
        let outcome = evaluate_requirements(&doc, &ctx);
        prop_assert!(outcome.is_satisfied());
        prop_assert_eq!(CAP_STATE_PARTICIPANT, 0);

        let event = match CapStateEvent::from_outcome(&outcome) {
            Some(ev) => ev,
            None => return Err(TestCaseError::fail("satisfied outcome produced no CapStateEvent")),
        };
        prop_assert_eq!(event.kind.as_str(), CAP_STATE_KIND);
        prop_assert_eq!(event.version, CAP_STATE_VERSION);
        prop_assert!(event.cap_granted("http.fetch"));
        prop_assert_eq!(event.optional_granted("cache"), offer_storage && !deny_storage);
        prop_assert_eq!(event.optional_count(), 1);

        let json_a = match event.to_json() {
            Ok(s) => s,
            Err(e) => return Err(TestCaseError::fail(format!("to_json failed: {e}"))),
        };
        let parsed = match CapStateEvent::from_json(&json_a) {
            Ok(p) => p,
            Err(e) => return Err(TestCaseError::fail(format!("from_json failed: {e}"))),
        };
        prop_assert_eq!(&parsed, &event);
        let json_b = match parsed.to_json() {
            Ok(s) => s,
            Err(e) => return Err(TestCaseError::fail(format!("second to_json failed: {e}"))),
        };
        prop_assert_eq!(json_a, json_b);
    }

    #[test]
    fn cap_state_from_json_rejects_wrong_kind_version_or_granted_with_reason(
        bad_version in 2u32..100u32,
        bad_kind in "[a-z_]{1,12}".prop_filter("must not equal cap_state", |s| s != CAP_STATE_KIND),
    ) {
        let wrong_kind_ev = CapStateEvent {
            agreement_hash: "abcd1234".to_owned(),
            granted: BTreeMap::new(),
            kind: bad_kind,
            optional: BTreeMap::new(),
            version: CAP_STATE_VERSION,
        };
        if let Ok(txt) = wrong_kind_ev.to_json() {
            prop_assert!(matches!(CapStateEvent::from_json(&txt), Err(CapStateError::WrongKind(_))));
        }

        let wrong_ver_ev = CapStateEvent {
            agreement_hash: "abcd1234".to_owned(),
            granted: BTreeMap::new(),
            kind: CAP_STATE_KIND.to_owned(),
            optional: BTreeMap::new(),
            version: bad_version,
        };
        if let Ok(txt) = wrong_ver_ev.to_json() {
            prop_assert!(matches!(
                CapStateEvent::from_json(&txt),
                Err(CapStateError::UnsupportedVersion(v)) if v == bad_version
            ));
        }

        let mut bad_opt = BTreeMap::new();
        bad_opt.insert(
            "opt-a".to_owned(),
            CapStateOptional {
                granted: true,
                reason: Some(ShortfallReason::NotOfferedByHost),
                degrade_note: None,
            },
        );
        let bad_opt_ev = CapStateEvent {
            agreement_hash: "abcd1234".to_owned(),
            granted: BTreeMap::new(),
            kind: CAP_STATE_KIND.to_owned(),
            optional: bad_opt,
            version: CAP_STATE_VERSION,
        };
        if let Ok(txt) = bad_opt_ev.to_json() {
            prop_assert!(matches!(CapStateEvent::from_json(&txt), Err(CapStateError::Json(_))));
        }
    }

    #[test]
    fn cap_state_session_and_quota_ledger_rejoin_keep_grants_and_spend_consistent(
        budget_calls in 2u64..30u64,
        session_calls in 1u64..15u64,
    ) {
        let doc = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::atom("http.fetch"),
            optional: Vec::new(),
        };
        let host = CapOfferSet::from_names(["http.fetch"]);
        let denied = BTreeSet::new();
        let ctx = EvalContext {
            registry: &PROVIDER_REGISTRY,
            host_ceiling: &host,
            client_offers: &host,
            user_denied: &denied,
            release_digest: "sha256:cross-mod",
        };
        let outcome = evaluate_requirements(&doc, &ctx);
        let event = match CapStateEvent::from_outcome(&outcome) {
            Some(ev) => ev,
            None => return Err(TestCaseError::fail("expected CapStateEvent")),
        };

        let mut store = QuotaLedgerStore::new();
        let class = quota_class(budget_calls, None);
        let agent = [9u8; 32];
        let mut ledger = match store.open(agent, "w-cap", "runner", class.clone(), 0) {
            Ok(l) => l,
            Err(e) => return Err(TestCaseError::fail(format!("open failed: {e:?}"))),
        };

        let mut charged: u64 = 0;
        for step in 0..session_calls {
            if event.cap_granted("http.fetch") && ledger.charge(step + 1, call_quota(1)).is_ok() {
                charged = charged.saturating_add(1);
            }
        }
        prop_assert!(store.close(ledger));

        let rejoined = match store.open(agent, "w-cap", "runner", class, session_calls + 5) {
            Ok(l) => l,
            Err(e) => return Err(TestCaseError::fail(format!("reopen failed: {e:?}"))),
        };
        prop_assert_eq!(rejoined.spend_at(session_calls + 5).tool_calls, charged);
        prop_assert_eq!(charged, session_calls.min(budget_calls));
    }
}
