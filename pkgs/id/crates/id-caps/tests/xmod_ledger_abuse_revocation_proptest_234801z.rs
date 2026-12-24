//! Cross-module property-based tests for `agent_quota_ledger`, `abuse_terms`,
//! and `revocation_freshness`.
//!
//! Run telemetry: `Gemini` (runtime exposes only the generic name `Gemini`)
//! | `2026-12-23T23:48:01Z` (`2026-12-23T17:48:01-06:00`).
//!
//! Covers:
//! - `AgentQuotaLedger` / `QuotaLedgerStore` exclusive checkout (`LedgerCheckedOut`),
//!   atomic `can_admit` / `charge` conservation, and `ledgers()` -> `restore()` preservation.
//! - `AbuseTerms` / `RateTerms` exact validation boundary oracle and panic-free `bucket_limits`.
//! - `revocation_freshness::FreshnessContract::stricter_of` semilattice laws (commutative,
//!   associative, idempotent), frontier-before-age refusal precedence, `NamespaceContracts`
//!   routing, and `ConfirmedInFuture` clock-skew refusal.

use id_caps::abuse_terms::{AbuseTerms, MAX_BURST, MAX_WINDOW_SECS, RateTerms};
use id_caps::agent_quota_ledger::QuotaLedgerStore;
use id_caps::mcp_policy::Quota;
use id_caps::revocation_freshness::{
    FreshnessContract, FreshnessDecision, FreshnessRefusal, NamespaceContracts, PolicyPosition,
    decide,
};
use id_caps::role_config::QuotaClass;
use id_core::freshness::{Frontier, InputFrontier, InputId};
use proptest::prelude::*;

fn quota_of(frames: u64, tool_calls: u64, program_invocations: u64) -> Quota {
    Quota {
        frames,
        tool_calls,
        program_invocations,
    }
}

fn rel_frontier(rev_seq: u64, role_seq: u64) -> Frontier {
    Frontier::from_inputs(vec![
        (
            InputId::new("revocations"),
            InputFrontier::relation(rev_seq),
        ),
        (InputId::new("roles"), InputFrontier::relation(role_seq)),
    ])
}

fn arb_contract() -> impl Strategy<Value = FreshnessContract> {
    (
        prop::option::of(0u64..=86_400u64),
        prop::option::of((0u64..=500u64, 0u64..=500u64)),
    )
        .prop_map(|(max_age, req)| {
            let mut c = FreshnessContract::serve_and_name();
            if let Some(secs) = max_age {
                c = c.with_max_age(secs);
            }
            if let Some((r1, r2)) = req {
                c = c.with_required(rel_frontier(r1, r2));
            }
            c
        })
}

fn boundary_u32(max_bound: u32) -> impl Strategy<Value = u32> {
    prop_oneof![
        Just(0u32),
        Just(1u32),
        Just(max_bound.saturating_sub(1)),
        Just(max_bound),
        Just(max_bound.saturating_add(1)),
        Just(u32::MAX),
        0u32..=max_bound.saturating_add(32),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `QuotaLedgerStore` enforces exclusive checkout, `can_admit` matches `charge`,
    /// failed charges leave spend untouched, and `restore(store.ledgers())` preserves role totals.
    #[test]
    fn quota_ledger_store_exclusive_checkout_and_restore_conservation(
        agent_key in prop::array::uniform32(any::<u8>()),
        budget_calls in 0u64..250u64,
        charge_a in 0u64..180u64,
        charge_b in 0u64..180u64,
        t0 in 1_000u64..100_000u64,
    ) {
        let mut store = QuotaLedgerStore::new();
        let class = QuotaClass {
            budget: quota_of(0, budget_calls, 0),
            replenishment: None,
        };

        let Ok(mut ledger) = store.open(agent_key, "world-alpha", "auditor", class.clone(), t0) else {
            prop_assert!(false, "initial QuotaLedgerStore::open must succeed");
            return Ok(());
        };
        prop_assert!(store.is_checked_out(&agent_key, "world-alpha"));
        prop_assert!(store.open(agent_key, "world-alpha", "auditor", class, t0).is_err());

        let qa = quota_of(0, charge_a, 0);
        let admit_a = ledger.can_admit(t0, qa);
        let before_a = ledger.spend_at(t0);
        let res_a = ledger.charge(t0, qa);
        prop_assert_eq!(admit_a, res_a.is_ok());
        if res_a.is_err() {
            prop_assert_eq!(ledger.spend_at(t0), before_a);
        }

        let qb = quota_of(0, charge_b, 0);
        let admit_b = ledger.can_admit(t0 + 1, qb);
        let before_b = ledger.spend_at(t0 + 1);
        let res_b = ledger.charge(t0 + 1, qb);
        prop_assert_eq!(admit_b, res_b.is_ok());
        if res_b.is_err() {
            prop_assert_eq!(ledger.spend_at(t0 + 1), before_b);
        }

        let final_spend = ledger.spend_at(t0 + 1);
        prop_assert!(store.close(ledger));
        prop_assert!(!store.is_checked_out(&agent_key, "world-alpha"));
        prop_assert_eq!(store.spend_for_agent(&agent_key, "world-alpha", t0 + 1), Some(final_spend));

        let restored = QuotaLedgerStore::restore(store.ledgers());
        prop_assert_eq!(restored.spend_by_role(t0 + 1), store.spend_by_role(t0 + 1));
    }

    /// `RateTerms::validate` and `AbuseTerms::validate` match the exact domain predicate,
    /// and `bucket_limits()` is total and panic-free even at `window_secs == 0`.
    #[test]
    fn abuse_terms_validation_oracle_and_total_bucket_limits(
        burst in boundary_u32(MAX_BURST),
        window_secs in boundary_u32(MAX_WINDOW_SECS),
    ) {
        let rate = RateTerms::new(burst, window_secs);
        let expected_ok = (1..=MAX_WINDOW_SECS).contains(&window_secs)
            && (window_secs..=MAX_BURST).contains(&burst);

        prop_assert_eq!(rate.validate().is_ok(), expected_ok);
        let terms = AbuseTerms { chat: rate };
        prop_assert_eq!(terms.validate().is_ok(), expected_ok);

        let limits = rate.bucket_limits();
        prop_assert_eq!(limits.frame_burst, u64::from(burst));
        prop_assert_eq!(limits.frames_per_sec, u64::from(burst) / u64::from(window_secs.max(1)));
        if expected_ok {
            prop_assert!(limits.frames_per_sec >= 1);
            prop_assert!(limits.frames_per_sec <= limits.frame_burst);
        }
    }

    /// `FreshnessContract::stricter_of` forms a commutative, associative, idempotent semilattice.
    #[test]
    fn freshness_contract_stricter_of_semilattice_laws(
        a in arb_contract(),
        b in arb_contract(),
        c in arb_contract(),
    ) {
        let Ok(aa) = a.stricter_of(&a) else {
            prop_assert!(false, "idempotent stricter_of must succeed");
            return Ok(());
        };
        prop_assert_eq!(aa, a.clone());

        let ab = a.stricter_of(&b);
        let ba = b.stricter_of(&a);
        prop_assert_eq!(&ab, &ba);

        if let (Ok(ab_val), Ok(bc_val)) = (ab, b.stricter_of(&c)) {
            prop_assert_eq!(ab_val.stricter_of(&c), a.stricter_of(&bc_val));
        }
    }

    /// `decide` checks required frontier before confirmation age and refuses future timestamps.
    #[test]
    fn freshness_decide_frontier_precedence_and_clock_skew(
        req_rev in 1u64..500u64,
        pos_rev in 0u64..500u64,
        max_age in 1u64..3_600u64,
        now in 10_000u64..100_000u64,
        skew in 1u64..3_600u64,
    ) {
        let contract = FreshnessContract::at_least(rel_frontier(req_rev, 0)).with_max_age(max_age);

        // When lagging behind required frontier AND unconfirmed, refusal must be `Behind` (frontier first).
        if pos_rev < req_rev {
            let unconfirmed_lagging = PolicyPosition::unconfirmed(rel_frontier(pos_rev, 0));
            let decision = decide("world-a", &contract, &unconfirmed_lagging, now);
            prop_assert!(matches!(
                decision,
                FreshnessDecision::Refuse(FreshnessRefusal::Behind { .. })
            ), "expected FreshnessDecision");
        }

        // When frontier is satisfied but `confirmed_at > now`, refusal must be `ConfirmedInFuture`.
        let confirmed_at = now.saturating_add(skew);
        let future_pos = PolicyPosition::confirmed(rel_frontier(req_rev, 0), confirmed_at);
        let skew_decision = decide("world-a", &contract, &future_pos, now);
        prop_assert_eq!(
            skew_decision,
            FreshnessDecision::Refuse(FreshnessRefusal::ConfirmedInFuture { confirmed_at, now })
        );
    }
}

#[test]
fn namespace_contracts_routes_declared_and_default_namespaces() {
    let default_contract = FreshnessContract::serve_and_name();
    let strict_contract = FreshnessContract::max_age(30);
    let mut ns = NamespaceContracts::with_default(default_contract.clone());
    ns.declare("secure-world", strict_contract.clone());

    assert_eq!(ns.contract_for("secure-world"), &strict_contract);
    assert_eq!(ns.contract_for("other-world"), &default_contract);
}
