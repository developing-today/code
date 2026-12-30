#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Cross-module property-based tests for the `abuse_terms × account_quota
//! × quota_cap/mod` seam (`Refs #4403`, `Refs #25105`).

use std::time::{Duration, Instant};

use id_caps::abuse_terms::{AbuseTerms, MAX_BURST, MAX_WINDOW_SECS, RateTerms};
use id_caps::account_quota::{AccountQuotas, FUEL_RATE_WINDOW, FuelRateBudget};
use id_caps::quota_cap::{ExactShare, ResourceDimension, ResourceVector};
use proptest::prelude::*;

proptest! {
    #[test]
    fn rate_terms_exact_validation_and_policy_invariants(
        burst in 0_u32..=(MAX_BURST + 50),
        window_secs in 0_u32..=(MAX_WINDOW_SECS + 50),
    ) {
        let terms = RateTerms::new(burst, window_secs);
        let expected_valid = burst >= 1
            && window_secs >= 1
            && burst <= MAX_BURST
            && window_secs <= MAX_WINDOW_SECS
            && burst >= window_secs;

        prop_assert_eq!(terms.validate().is_ok(), expected_valid);

        let abuse = AbuseTerms { chat: terms };
        prop_assert_eq!(abuse.validate().is_ok(), expected_valid);

        // bucket_limits and chat_policy never panic even on window_secs == 0.
        let limits = terms.bucket_limits();
        prop_assert_eq!(limits.frame_burst, u64::from(burst));
        prop_assert_eq!(limits.bytes_per_sec, 0);
        prop_assert_eq!(limits.byte_burst, 0);

        let policy = abuse.chat_policy();
        prop_assert_eq!(policy.authorized, limits);
        prop_assert_eq!(policy.pre_authorization, limits);
        prop_assert_eq!(policy.max_connections_per_peer, usize::MAX);

        let json = serde_json::to_string(&abuse).expect("serialize AbuseTerms");
        let parsed: AbuseTerms = serde_json::from_str(&json).expect("deserialize AbuseTerms");
        prop_assert_eq!(parsed, abuse);
    }

    #[test]
    fn account_quotas_and_fuel_rate_budget_window_and_refusal_invariants(
        max_worlds in 0_u32..=32,
        max_storage in 0_u64..=1_000_000,
        limit in 1_u64..=10_000,
        first_charge in 0_u64..=15_000,
        second_charge in 0_u64..=15_000,
    ) {
        let quotas = AccountQuotas {
            max_worlds,
            max_storage_bytes: max_storage,
            max_fuel_per_second: limit,
        };
        prop_assert_eq!(
            quotas.validate().is_ok(),
            max_worlds > 0 && max_storage > 0 && limit > 0
        );

        let mut budget = FuelRateBudget::new(limit);
        let t0 = Instant::now();
        let r1 = budget.try_charge(t0, first_charge);
        if first_charge <= limit {
            prop_assert!(r1.is_ok());
            prop_assert_eq!(budget.charged_in_window(), first_charge);
            prop_assert_eq!(budget.total_charged(), first_charge);
            prop_assert_eq!(budget.refusal_count(), 0);
        } else {
            let err = r1.expect_err("charge above limit must be refused");
            prop_assert_eq!(err.limit_per_second, limit);
            prop_assert_eq!(err.charged_in_window, 0);
            prop_assert_eq!(err.requested_fuel, first_charge);
            prop_assert_eq!(budget.charged_in_window(), 0);
            prop_assert_eq!(budget.refusal_count(), 1);
        }

        // Advancing by FUEL_RATE_WINDOW resets the window charge without resetting total_charged.
        let t1 = t0 + FUEL_RATE_WINDOW + Duration::from_millis(1);
        let prior_total = budget.total_charged();
        let r2 = budget.try_charge(t1, second_charge);
        if second_charge <= limit {
            prop_assert!(r2.is_ok());
            prop_assert_eq!(budget.charged_in_window(), second_charge);
            prop_assert_eq!(budget.total_charged(), prior_total.saturating_add(second_charge));
        } else {
            prop_assert!(r2.is_err());
            prop_assert_eq!(budget.charged_in_window(), 0);
        }
    }

    #[test]
    fn resource_vector_and_exact_share_overflow_free_laws(
        fuel in 1_u64..=10_000,
        mem in 1_u64..=10_000,
        stor in 1_u64..=10_000,
        ing in 1_u64..=10_000,
        egr in 1_u64..=10_000,
        slots in 1_u64..=100,
        scale in 1_u64..=10,
        num in 0_u64..=100_000,
        den in 1_u64..=100_000,
        factor in 1_u64..=1_000,
    ) {
        let task = ResourceVector {
            compute_fuel: fuel,
            memory_bytes: mem,
            storage_bytes: stor,
            ingress_bandwidth_bps: ing,
            egress_bandwidth_bps: egr,
            concurrent_slots: slots,
        };
        prop_assert!(task.all_nonzero());
        prop_assert!(!task.is_zero());

        let pool = task.checked_mul_scalar(scale).expect("bounded scalar mul");
        prop_assert!(task.is_dominated_by(&pool));
        prop_assert_eq!(pool.max_tasks_fitting(&task), Some(scale));
        prop_assert_eq!(pool.checked_sub(pool), Some(ResourceVector::ZERO));
        prop_assert_eq!(ResourceVector::ZERO.saturating_sub(task), ResourceVector::ZERO);
        prop_assert_eq!(pool.max_tasks_fitting(&ResourceVector::ZERO), None);

        // ExactShare canonicalization and scale invariance.
        prop_assert_eq!(ExactShare::new(num, 0), None);
        let s1 = ExactShare::new(num, den).expect("nonzero denominator");
        let s2 = ExactShare::new(num * factor, den * factor).expect("scaled nonzero denominator");
        prop_assert_eq!(s1, s2);
        prop_assert!(ExactShare::ZERO <= s1);
        prop_assert_eq!(
            ExactShare::try_new(num, 0, ResourceDimension::ComputeFuel).is_err(),
            true
        );
    }
}
