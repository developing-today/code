//! Property-based tests for `account_quota` fuel-rate budgeting and
//! `admission_lock` hex/verb/validation/evaluation invariants (run `140112z`).
//!
//! Refs #4403, #25105.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use id_caps::account_quota::{
    AccountQuotas, FUEL_RATE_WINDOW, FuelRateBudget, FuelRateRefusal,
};
use id_caps::admission_lock::{
    AdmissionFacts, LockError, LockExpr, NoLocks, Verb, decode_key_hex, evaluate, scope_by_name,
    validate_lock,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn account_quotas_validate_rejects_zero_limits_and_accepts_positive(
        max_worlds in 0u32..100,
        max_storage_bytes in 0u64..10_000_000,
        max_fuel_per_second in 0u64..10_000_000,
    ) {
        let q = AccountQuotas {
            max_worlds,
            max_storage_bytes,
            max_fuel_per_second,
        };
        let all_positive = max_worlds > 0 && max_storage_bytes > 0 && max_fuel_per_second > 0;
        prop_assert_eq!(q.validate().is_ok(), all_positive);
    }

    #[test]
    fn fuel_rate_budget_conserves_window_charge_and_rolls_over(
        limit in 1u64..100_000,
        c1 in 0u64..120_000,
        c2 in 0u64..120_000,
    ) {
        let mut budget = FuelRateBudget::new(limit);
        let t0 = Instant::now();

        prop_assert_eq!(budget.limit_per_second(), limit);
        prop_assert_eq!(budget.remaining_at(t0), limit);
        prop_assert_eq!(budget.would_admit(t0, c1), c1 <= limit);

        let r1 = budget.try_charge(t0, c1);
        if c1 <= limit {
            prop_assert_eq!(r1, Ok(()));
            prop_assert_eq!(budget.charged_in_window(), c1);
            prop_assert_eq!(budget.remaining_in_window(), limit - c1);
            prop_assert_eq!(budget.total_charged(), c1);
            prop_assert_eq!(budget.refusal_count(), 0);
        } else {
            prop_assert_eq!(
                r1,
                Err(FuelRateRefusal {
                    limit_per_second: limit,
                    charged_in_window: 0,
                    requested_fuel: c1,
                })
            );
            if let Err(refusal) = r1 {
                prop_assert!(refusal.exceeds_limit_alone());
                prop_assert_eq!(refusal.remaining_in_window(), limit);
                prop_assert_eq!(refusal.deficit(), c1 - limit);
            }
            prop_assert_eq!(budget.refusal_count(), 1);
            prop_assert_eq!(budget.charged_in_window(), 0);
        }

        // After a full window elapses, remaining resets to full limit.
        let t1 = t0 + FUEL_RATE_WINDOW + Duration::from_millis(1);
        prop_assert_eq!(budget.remaining_at(t1), limit);
        prop_assert_eq!(budget.time_until_rollover(t1), Duration::ZERO);

        let prev_total = budget.total_charged();
        let r2 = budget.try_charge(t1, c2);
        if c2 <= limit {
            prop_assert_eq!(r2, Ok(()));
            prop_assert_eq!(budget.charged_in_window(), c2);
            prop_assert_eq!(budget.total_charged(), prev_total.saturating_add(c2));
        } else {
            prop_assert!(r2.is_err());
        }
    }

    #[test]
    fn decode_key_hex_roundtrips_32_byte_keys_and_rejects_wrong_length(
        bytes in any::<[u8; 32]>(),
        uppercase in any::<bool>(),
    ) {
        let mut hex = String::with_capacity(64);
        for b in bytes {
            let s = if uppercase {
                format!("{b:02X}")
            } else {
                format!("{b:02x}")
            };
            hex.push_str(&s);
        }
        prop_assert_eq!(decode_key_hex(&hex), Some(bytes));
        prop_assert_eq!(decode_key_hex(&hex[..63]), None);
        prop_assert_eq!(decode_key_hex(&format!("{hex}0")), None);
    }

    #[test]
    fn admission_lock_rejects_negated_scope_and_evaluates_de_morgan_on_roles(
        role_a in "[a-z][a-z0-9_-]{1,10}",
        role_b in "[a-z][a-z0-9_-]{1,10}",
        has_a in any::<bool>(),
        has_b in any::<bool>(),
    ) {
        // Subject-presented Scope may never appear under Not.
        let bad = LockExpr::Not(Box::new(LockExpr::Scope("join".to_owned())));
        prop_assert!(matches!(validate_lock(&bad), Err(LockError::UnnegatableAtom)));

        // Valid role-based De Morgan equivalence:
        // !(role_a && role_b) == (!role_a || !role_b).
        let lhs = LockExpr::Not(Box::new(LockExpr::AllOf(vec![
            LockExpr::Role(role_a.clone()),
            LockExpr::Role(role_b.clone()),
        ])));
        let rhs = LockExpr::AnyOf(vec![
            LockExpr::Not(Box::new(LockExpr::Role(role_a.clone()))),
            LockExpr::Not(Box::new(LockExpr::Role(role_b.clone()))),
        ]);
        prop_assert_eq!(validate_lock(&lhs), Ok(()));
        prop_assert_eq!(validate_lock(&rhs), Ok(()));

        let mut roles = BTreeSet::new();
        if has_a {
            roles.insert(role_a);
        }
        if has_b {
            roles.insert(role_b);
        }
        let facts = AdmissionFacts {
            agent: [2; 32],
            keys: BTreeSet::new(),
            roles,
            tags: BTreeSet::new(),
            members: BTreeSet::new(),
            scopes: None,
        };
        prop_assert_eq!(
            evaluate(&lhs, &facts, &NoLocks).admitted,
            evaluate(&rhs, &facts, &NoLocks).admitted
        );
    }
}

#[test]
fn verb_names_and_scopes_roundtrip() {
    for verb in Verb::ALL {
        assert_eq!(Verb::from_name(verb.name()), Some(verb));
        assert_eq!(verb.to_string(), verb.name());
        let _ = verb.scope();
    }
    assert!(scope_by_name("join").is_some());
    assert!(scope_by_name("not-a-scope").is_none());
}
