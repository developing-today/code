//! Cross-module property-based tests for `fuel_budget` and `query_ceiling`.
//!
//! Covers fuel grant conservation across issue/split/reserve/settle, ancestor
//! revocation, malformed quote refusal, freshness ceiling attenuation, and
//! expiry/TTL invariants (`Refs #4403`, `Refs #25105`).

use std::collections::BTreeSet;

use id_caps::fuel_budget::{
    BudgetGrant, BudgetRefusal, ExecutionOutcome, FuelLedger, FuelQuote, Measurement,
};
use id_caps::query_ceiling::{CeilingAttenuateError, CeilingQueryCap};
use id_core::freshness::{Frontier as FreshnessFrontier, InputFrontier, InputId};
use id_core::graph::query::{Query, TermPattern, TriplePattern, Variable};
use id_core::signed_envelope::LogicalGraphId;
use proptest::prelude::*;

fn arb_outcome() -> impl Strategy<Value = ExecutionOutcome> {
    prop_oneof![
        Just(ExecutionOutcome::Succeeded),
        Just(ExecutionOutcome::Trapped),
        Just(ExecutionOutcome::NotStarted),
    ]
}

fn frontier_for(input: &str, head_seq: u64) -> FreshnessFrontier {
    FreshnessFrontier::from_inputs([(InputId::new(input), InputFrontier::list(head_seq, 0))])
}

proptest! {
    #[test]
    fn fuel_ledger_issue_reserve_settle_conserves_total_units(
        max_guest in 1u64..10_000,
        max_host in 0u64..10_000,
        extra_avail in 0u64..10_000,
        trap_frac in 0u64..=100,
        used_guest_frac in 0u64..=100,
        used_host_frac in 0u64..=100,
        outcome in arb_outcome(),
    ) {
        let reserve_total = max_guest.saturating_add(max_host);
        let initial_amount = reserve_total.saturating_add(extra_avail);
        let trap_guest_charge = (max_guest.saturating_mul(trap_frac)) / 100;
        let measured_guest = (max_guest.saturating_mul(used_guest_frac)) / 100;
        let measured_host = (max_host.saturating_mul(used_host_frac)) / 100;

        let mut ledger = FuelLedger::new();
        let grant = BudgetGrant {
            grant_id: "g-root".to_owned(),
            parent: None,
            payer: "acct-1".to_owned(),
            executor: Some("exec-1".to_owned()),
            effect_classes: BTreeSet::from(["http".to_owned()]),
            expires_at_ms: 10_000,
            revoked: false,
        };
        prop_assert!(ledger.issue(grant, initial_amount).is_ok());

        let quote = FuelQuote {
            quote_id: "q-1".to_owned(),
            app_digest: "app-abc".to_owned(),
            executor: "exec-1".to_owned(),
            payer: "acct-1".to_owned(),
            effect_classes: BTreeSet::from(["http".to_owned()]),
            max_guest_units: max_guest,
            max_host_units: max_host,
            trap_guest_charge,
            schedule_version: 1,
            expires_at_ms: 5_000,
        };

        prop_assert!(ledger.reserve("inv-1", "g-root", &quote, 1_000).is_ok());
        // Idempotent repeat reserve is a no-op.
        prop_assert!(ledger.reserve("inv-1", "g-root", &quote, 1_000).is_ok());
        prop_assert!(ledger.has_open_reservation("inv-1"));

        let Some(mid_bal) = ledger.balance("g-root") else {
            return Err(TestCaseError::fail("g-root balance must exist"));
        };
        prop_assert_eq!(mid_bal.total(), u128::from(initial_amount));
        prop_assert_eq!(mid_bal.reserved, reserve_total);

        let measurement = Measurement {
            outcome,
            guest_units: measured_guest,
            host_units: measured_host,
            effect_receipts: vec!["r1".to_owned()],
        };
        let Ok(receipt) = ledger.settle("inv-1", &measurement) else {
            return Err(TestCaseError::fail("settle within quote maxima must succeed"));
        };
        // Idempotent repeat settle returns the same receipt.
        prop_assert_eq!(ledger.settle("inv-1", &measurement), Ok(receipt.clone()));
        prop_assert!(!ledger.has_open_reservation("inv-1"));
        prop_assert_eq!(receipt.reserved_total(), u128::from(reserve_total));
        prop_assert_eq!(
            receipt.debited_total() + u128::from(receipt.released),
            receipt.reserved_total()
        );

        let Some(end_bal) = ledger.balance("g-root") else {
            return Err(TestCaseError::fail("g-root balance must exist after settle"));
        };
        prop_assert_eq!(end_bal.reserved, 0);
        prop_assert_eq!(end_bal.total(), u128::from(initial_amount));
        prop_assert_eq!(u128::from(end_bal.consumed), receipt.debited_total());
    }

    #[test]
    fn fuel_ledger_split_narrowing_and_ancestor_revocation(
        parent_total in 10u64..100_000,
        split_frac in 0u64..=100,
        parent_exp in 2_000u64..100_000,
    ) {
        let child_amount = (parent_total.saturating_mul(split_frac)) / 100;
        let mut ledger = FuelLedger::new();
        let parent = BudgetGrant {
            grant_id: "g-parent".to_owned(),
            parent: None,
            payer: "acct-1".to_owned(),
            executor: Some("exec-1".to_owned()),
            effect_classes: BTreeSet::from(["http".to_owned(), "kv".to_owned()]),
            expires_at_ms: parent_exp,
            revoked: false,
        };
        prop_assert!(ledger.issue(parent, parent_total).is_ok());

        // Widening expiry must be refused.
        let wide_child = BudgetGrant {
            grant_id: "g-wide".to_owned(),
            parent: Some("g-parent".to_owned()),
            payer: "acct-1".to_owned(),
            executor: Some("exec-1".to_owned()),
            effect_classes: BTreeSet::from(["http".to_owned()]),
            expires_at_ms: parent_exp.saturating_add(1),
            revoked: false,
        };
        prop_assert_eq!(ledger.split(wide_child, child_amount, 1_000), Err(BudgetRefusal::Widening));

        // Valid narrowed child conserves total units across parent + child.
        let child = BudgetGrant {
            grant_id: "g-child".to_owned(),
            parent: Some("g-parent".to_owned()),
            payer: "acct-1".to_owned(),
            executor: Some("exec-1".to_owned()),
            effect_classes: BTreeSet::from(["http".to_owned()]),
            expires_at_ms: parent_exp,
            revoked: false,
        };
        prop_assert!(ledger.split(child, child_amount, 1_000).is_ok());
        let Some(p_bal) = ledger.balance("g-parent") else {
            return Err(TestCaseError::fail("parent balance must exist"));
        };
        let Some(c_bal) = ledger.balance("g-child") else {
            return Err(TestCaseError::fail("child balance must exist"));
        };
        prop_assert_eq!(p_bal.total() + c_bal.total(), u128::from(parent_total));

        // Revoking the parent blocks reserving against the child.
        prop_assert!(ledger.revoke("g-parent").is_ok());
        let quote = FuelQuote {
            quote_id: "q-child".to_owned(),
            app_digest: "app-abc".to_owned(),
            executor: "exec-1".to_owned(),
            payer: "acct-1".to_owned(),
            effect_classes: BTreeSet::from(["http".to_owned()]),
            max_guest_units: 1,
            max_host_units: 0,
            trap_guest_charge: 0,
            schedule_version: 1,
            expires_at_ms: parent_exp,
        };
        prop_assert!(matches!(
            ledger.reserve("inv-after-revoke", "g-child", &quote, 1_000),
            Err(BudgetRefusal::Revoked(_))
        ));
    }

    #[test]
    fn ceiling_query_cap_expiry_admits_and_attenuation_invariants(
        graph_byte in any::<u8>(),
        ceiling_seq in 0u64..1_000,
        candidate_seq in 0u64..1_200,
        expires_at in 10u64..100_000,
        now in 0u64..120_000,
        att_exp in 0u64..120_000,
    ) {
        let Ok(v) = Variable::new("s") else {
            return Err(TestCaseError::fail("valid variable name 's' must succeed"));
        };
        let graph = LogicalGraphId::new([graph_byte; 32]);
        let query = Query {
            patterns: vec![TriplePattern {
                graph: Some(graph),
                subject: Some(TermPattern::Var(v.clone())),
                predicate: None,
                object: None,
            }],
            projection: vec![v],
            limit: None,
            cursor: None,
        };

        let cap = CeilingQueryCap::issue(graph, &query, frontier_for("feed", ceiling_seq), expires_at);
        prop_assert!(cap.matches_query(&query));
        prop_assert_eq!(cap.is_expired(now), now >= expires_at);
        prop_assert_eq!(cap.remaining_ttl_secs(now), expires_at.saturating_sub(now));

        let cand_frontier = frontier_for("feed", candidate_seq);
        prop_assert_eq!(cap.admits(&cand_frontier), candidate_seq <= ceiling_seq);

        // Attenuation check on expiry and ceiling order.
        let att = cap.attenuate(att_exp, cand_frontier);
        if att_exp > expires_at {
            prop_assert!(matches!(att, Err(CeilingAttenuateError::LaterExpiry { .. })), "expected LaterExpiry");
            if let Err(err) = att {
                prop_assert_eq!(err.code(), "cap_later_expiry");
            }
        } else if candidate_seq > ceiling_seq {
            prop_assert_eq!(att.clone(), Err(CeilingAttenuateError::RaisedCeiling));
            if let Err(err) = att {
                prop_assert_eq!(err.code(), "cap_raised_ceiling");
            }
        } else {
            let Ok(narrowed) = att else {
                return Err(TestCaseError::fail("valid attenuation must succeed"));
            };
            prop_assert_eq!(narrowed.graph, cap.graph);
            prop_assert_eq!(narrowed.query_digest, cap.query_digest);
            prop_assert_eq!(narrowed.expires_at, att_exp);
        }

        // Incomparable input set must always fail closed.
        let other_frontier = frontier_for("other_feed", 0);
        prop_assert!(!cap.admits(&other_frontier));
        let incomp = cap.attenuate(expires_at, other_frontier);
        prop_assert_eq!(incomp.clone(), Err(CeilingAttenuateError::IncomparableCeiling));
        if let Err(err) = incomp {
            prop_assert_eq!(err.code(), "cap_incomparable_ceiling");
        }
    }

    #[test]
    fn fuel_quote_overflow_and_invalid_trap_charge_rejected(
        max_guest in 1u64..10_000,
        extra_trap in 1u64..1_000,
    ) {
        let mut ledger = FuelLedger::new();
        let grant = BudgetGrant {
            grant_id: "g-1".to_owned(),
            parent: None,
            payer: "acct-1".to_owned(),
            executor: None,
            effect_classes: BTreeSet::new(),
            expires_at_ms: 10_000,
            revoked: false,
        };
        prop_assert!(ledger.issue(grant, 100_000).is_ok());

        let bad_trap = FuelQuote {
            quote_id: "q-trap".to_owned(),
            app_digest: "app".to_owned(),
            executor: "exec".to_owned(),
            payer: "acct-1".to_owned(),
            effect_classes: BTreeSet::new(),
            max_guest_units: max_guest,
            max_host_units: 0,
            trap_guest_charge: max_guest.saturating_add(extra_trap),
            schedule_version: 1,
            expires_at_ms: 5_000,
        };
        prop_assert_eq!(
            ledger.reserve("inv-trap", "g-1", &bad_trap, 1_000),
            Err(BudgetRefusal::InvalidQuote)
        );

        let overflow_quote = FuelQuote {
            quote_id: "q-ovf".to_owned(),
            app_digest: "app".to_owned(),
            executor: "exec".to_owned(),
            payer: "acct-1".to_owned(),
            effect_classes: BTreeSet::new(),
            max_guest_units: u64::MAX,
            max_host_units: 1,
            trap_guest_charge: 0,
            schedule_version: 1,
            expires_at_ms: 5_000,
        };
        prop_assert_eq!(
            ledger.reserve("inv-ovf", "g-1", &overflow_quote, 1_000),
            Err(BudgetRefusal::InvalidQuote)
        );
        prop_assert_eq!(ledger.open_reservation_count(), 0);
    }
}
