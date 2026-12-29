//! Property-based tests for `account_quota` and `query_policy` invariants.
//!
//! Covers:
//! - `AccountQuotas::validate` zero-field rejection and default validity
//! - `FuelRateBudget` conservation, `u64::MAX` overflow safety, rollover, and clock-rollback safety
//! - `FuelRateRefusal` deficit/exceeds_limit_alone arithmetic and Display formatting
//! - `QuerySensitivity` ordering, default `S2`, and `S3` remote-withholding rule
//! - `ClassifiedQueryContext` effective sensitivity and origin/clearance gating
//! - `ClassifiedGraphPolicy` deny-wins composition, `LowDisclosure`, and order-independent `authority_generation`
//! - Cross-module metering of classified graph reads through `FuelRateBudget`

use std::collections::HashMap;
use std::time::{Duration, Instant};

use id_caps::account_quota::{
    AccountQuotas, DEFAULT_ACCOUNT_MAX_FUEL_PER_SECOND, DEFAULT_ACCOUNT_MAX_STORAGE_BYTES,
    DEFAULT_ACCOUNT_MAX_WORLDS, FUEL_RATE_WINDOW, FuelRateBudget, FuelRateRefusal,
};
use id_caps::query_policy::{
    ClassifiedGraphPolicy, ClassifiedQueryContext, QueryOrigin, QuerySensitivity,
};
use id_core::graph::query::{DisclosureProfile, GraphReadPolicy};
use id_core::signed_envelope::LogicalGraphId;
use proptest::prelude::*;

#[derive(Debug)]
struct StaticAuthority {
    allow_all: bool,
    generation: u64,
    allowed_byte: u8,
}

impl GraphReadPolicy for StaticAuthority {
    fn may_read(&self, graph: &LogicalGraphId) -> bool {
        if self.allow_all {
            return true;
        }
        graph.as_bytes()[0] == self.allowed_byte
    }

    fn authority_generation(&self) -> u64 {
        self.generation
    }

    fn disclosure_profile(&self) -> DisclosureProfile {
        DisclosureProfile::DiscloseUnauthorized
    }
}

fn arb_sensitivity() -> impl Strategy<Value = QuerySensitivity> {
    prop_oneof![
        Just(QuerySensitivity::S0),
        Just(QuerySensitivity::S1),
        Just(QuerySensitivity::S2),
        Just(QuerySensitivity::S3),
    ]
}

fn arb_origin() -> impl Strategy<Value = QueryOrigin> {
    prop_oneof![Just(QueryOrigin::Local), Just(QueryOrigin::Remote)]
}

fn graph_id(seed: u8) -> LogicalGraphId {
    LogicalGraphId::new([seed; 32])
}

proptest! {
    #[test]
    fn account_quotas_validate_requires_all_positive_limits(
        max_worlds in any::<u32>(),
        max_storage_bytes in any::<u64>(),
        max_fuel_per_second in any::<u64>(),
    ) {
        let quotas = AccountQuotas {
            max_worlds,
            max_storage_bytes,
            max_fuel_per_second,
        };
        let expected_ok = max_worlds > 0 && max_storage_bytes > 0 && max_fuel_per_second > 0;
        prop_assert_eq!(quotas.validate().is_ok(), expected_ok);
        prop_assert_eq!(quotas.fuel_budget().limit_per_second(), max_fuel_per_second);
    }

    #[test]
    fn default_account_quotas_are_valid_and_match_constants(_dummy in 0u8..1u8) {
        let d = AccountQuotas::default();
        prop_assert!(d.validate().is_ok());
        prop_assert_eq!(d.max_worlds, DEFAULT_ACCOUNT_MAX_WORLDS);
        prop_assert_eq!(d.max_storage_bytes, DEFAULT_ACCOUNT_MAX_STORAGE_BYTES);
        prop_assert_eq!(d.max_fuel_per_second, DEFAULT_ACCOUNT_MAX_FUEL_PER_SECOND);
    }

    #[test]
    fn fuel_rate_budget_conserves_window_and_handles_rollover_and_rollback(
        limit in 1u64..10_000_000u64,
        charges in prop::collection::vec((0u64..2_000u64, 0u64..5_000_000u64), 1..24),
    ) {
        let origin = Instant::now();
        let mut budget = FuelRateBudget::new(limit);
        let mut t = origin;
        let mut expected_total: u64 = 0;
        let mut expected_refusals: u64 = 0;

        for (dt_ms, fuel) in charges {
            t += Duration::from_millis(dt_ms);
            let predicted = budget.would_admit(t, fuel);
            let res = budget.try_charge(t, fuel);
            prop_assert_eq!(res.is_ok(), predicted);

            match res {
                Ok(()) => {
                    expected_total = expected_total.saturating_add(fuel);
                }
                Err(refusal) => {
                    expected_refusals = expected_refusals.saturating_add(1);
                    prop_assert_eq!(refusal.limit_per_second, limit);
                    prop_assert_eq!(refusal.requested_fuel, fuel);
                    prop_assert_eq!(
                        refusal.deficit(),
                        fuel.saturating_sub(refusal.remaining_in_window())
                    );
                    prop_assert_eq!(refusal.exceeds_limit_alone(), fuel > limit);
                    prop_assert!(!format!("{refusal}").is_empty());
                }
            }

            prop_assert_eq!(
                budget.charged_in_window().saturating_add(budget.remaining_in_window()),
                limit
            );
            prop_assert_eq!(budget.total_charged(), expected_total);
            prop_assert_eq!(budget.refusal_count(), expected_refusals);

            // Rollback check: calling remaining_at / time_until_rollover with an earlier timestamp never panics.
            let earlier = origin;
            let rem_earlier = budget.remaining_at(earlier);
            prop_assert!(rem_earlier <= limit);
            let wait = budget.time_until_rollover(earlier);
            prop_assert!(wait <= FUEL_RATE_WINDOW);
        }

        // Advancing by at least FUEL_RATE_WINDOW always restores full window capacity.
        let after_window = t + FUEL_RATE_WINDOW;
        prop_assert_eq!(budget.remaining_at(after_window), limit);
        prop_assert_eq!(budget.time_until_rollover(after_window), Duration::ZERO);
    }

    #[test]
    fn fuel_rate_budget_never_overflows_on_u64_max_requests(
        limit in 1u64..1_000_000u64,
        first_charge in 0u64..1_000_000u64,
    ) {
        let now = Instant::now();
        let mut budget = FuelRateBudget::new(limit);
        let _ = budget.try_charge(now, first_charge);
        let res = budget.try_charge(now, u64::MAX);
        prop_assert!(res.is_err());
        if let Err(refusal) = res {
            prop_assert!(refusal.exceeds_limit_alone());
            prop_assert_eq!(refusal.requested_fuel, u64::MAX);
            prop_assert_eq!(
                refusal.deficit(),
                u64::MAX.saturating_sub(refusal.remaining_in_window())
            );
        }
    }

    #[test]
    fn fuel_rate_refusal_arithmetic_saturates_cleanly(
        limit in any::<u64>(),
        charged in any::<u64>(),
        requested in any::<u64>(),
    ) {
        let r = FuelRateRefusal {
            limit_per_second: limit,
            charged_in_window: charged,
            requested_fuel: requested,
        };
        let rem = limit.saturating_sub(charged);
        prop_assert_eq!(r.remaining_in_window(), rem);
        prop_assert_eq!(r.deficit(), requested.saturating_sub(rem));
        prop_assert_eq!(r.exceeds_limit_alone(), requested > limit);
    }

    #[test]
    fn query_sensitivity_origin_and_context_classification_invariants(
        clearance in arb_sensitivity(),
        origin in arb_origin(),
        labeled_seed in 0u8..16u8,
        labeled_sens in arb_sensitivity(),
        unlabeled_seed in 16u8..32u8,
    ) {
        prop_assert_eq!(QuerySensitivity::default(), QuerySensitivity::S2);
        prop_assert!(QuerySensitivity::S0 < QuerySensitivity::S1);
        prop_assert!(QuerySensitivity::S1 < QuerySensitivity::S2);
        prop_assert!(QuerySensitivity::S2 < QuerySensitivity::S3);

        let mut map = HashMap::new();
        let g_labeled = graph_id(labeled_seed);
        let g_unlabeled = graph_id(unlabeled_seed);
        map.insert(g_labeled, labeled_sens);

        let ctx = ClassifiedQueryContext::new(&map, clearance, origin);
        prop_assert_eq!(ctx.clearance(), clearance);
        prop_assert_eq!(ctx.origin(), origin);
        prop_assert_eq!(ctx.effective_sensitivity(&g_labeled), labeled_sens);
        prop_assert_eq!(ctx.effective_sensitivity(&g_unlabeled), QuerySensitivity::S2);

        let expected_labeled =
            labeled_sens <= clearance && !(labeled_sens == QuerySensitivity::S3 && origin.is_remote());
        prop_assert_eq!(ctx.permits_classification(&g_labeled), expected_labeled);

        let expected_unlabeled = QuerySensitivity::S2 <= clearance;
        prop_assert_eq!(ctx.permits_classification(&g_unlabeled), expected_unlabeled);
    }

    #[test]
    fn classified_graph_policy_deny_wins_low_disclosure_and_order_independent_gen(
        entries in prop::collection::vec((0u8..64u8, arb_sensitivity()), 0..12),
        clearance in arb_sensitivity(),
        origin in arb_origin(),
        allow_all in any::<bool>(),
        allowed_byte in 0u8..64u8,
        gen_num in any::<u64>(),
        probe in 0u8..64u8,
    ) {
        let mut forward = HashMap::new();
        for &(k, v) in &entries {
            forward.insert(graph_id(k), v);
        }
        let mut reverse = HashMap::new();
        for &(k, v) in entries.iter().rev() {
            // Insert same final values in reverse key order
            if let Some(&final_v) = forward.get(&graph_id(k)) {
                reverse.insert(graph_id(k), final_v);
            }
            let _ = v;
        }

        let auth = StaticAuthority {
            allow_all,
            generation: gen_num,
            allowed_byte,
        };
        let pol_a = ClassifiedGraphPolicy {
            authority: &auth,
            classifications: &forward,
            clearance,
            origin,
        };
        let pol_b = ClassifiedGraphPolicy {
            authority: &auth,
            classifications: &reverse,
            clearance,
            origin,
        };

        prop_assert_eq!(pol_a.disclosure_profile(), DisclosureProfile::LowDisclosure);
        prop_assert_eq!(pol_a.authority_generation(), pol_b.authority_generation());

        let g = graph_id(probe);
        let eff = forward.get(&g).copied().unwrap_or(QuerySensitivity::S2);
        let inner_ok = auth.may_read(&g);
        let class_ok = eff <= clearance && eff.allows_origin(origin);
        prop_assert_eq!(pol_a.may_read(&g), inner_ok && class_ok);
    }

    #[test]
    fn metered_classified_reads_charge_fuel_only_when_policy_admits(
        limit in 10u64..1_000u64,
        cost_per_read in 1u64..200u64,
        clearance in arb_sensitivity(),
        origin in arb_origin(),
        probes in prop::collection::vec((0u8..8u8, arb_sensitivity()), 1..16),
    ) {
        let mut classifications = HashMap::new();
        for &(id, sens) in &probes {
            classifications.insert(graph_id(id), sens);
        }
        let auth = StaticAuthority {
            allow_all: true,
            generation: 1,
            allowed_byte: 0,
        };
        let policy = ClassifiedGraphPolicy {
            authority: &auth,
            classifications: &classifications,
            clearance,
            origin,
        };
        let mut budget = FuelRateBudget::new(limit);
        let now = Instant::now();
        let mut admitted_and_charged: u64 = 0;

        for (id, _) in probes {
            let g = graph_id(id);
            if policy.may_read(&g) && budget.try_charge(now, cost_per_read).is_ok() {
                admitted_and_charged = admitted_and_charged.saturating_add(1);
            }
        }

        prop_assert_eq!(
            budget.total_charged(),
            admitted_and_charged.saturating_mul(cost_per_read)
        );
        prop_assert!(budget.charged_in_window() <= limit);
    }
}
