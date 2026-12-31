//! Property-based tests for `account_quota` and `admission_lock`.
//!
//! Run tag: `075748z` (`2026-12-31T07:57:48Z` / `2026-12-31T01:57:48-06:00`).
//! Model: `Gemini` (runtime exposes only the generic name `Gemini`).
//! Refs #4403, Refs #25105.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use id_caps::account_quota::{AccountQuotas, FUEL_RATE_WINDOW, FuelRateBudget};
use id_caps::admission_lock::{
    AdmissionFacts, LockExpr, NoLocks, Verb, decode_key_hex, evaluate, validate_lock,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn account_quota_fuel_budget_charge_refusal_and_rollover(
        limit in 10u64..=10_000,
        charge_a in 0u64..=12_000,
        charge_b in 0u64..=12_000,
    ) {
        let mut budget = FuelRateBudget::new(limit);
        let t0 = Instant::now();
        prop_assert_eq!(budget.limit_per_second(), limit);
        prop_assert_eq!(budget.remaining_at(t0), limit);
        prop_assert_eq!(budget.would_admit(t0, charge_a), charge_a <= limit);

        let res_a = budget.try_charge(t0, charge_a);
        if charge_a <= limit {
            prop_assert!(res_a.is_ok());
            prop_assert_eq!(budget.charged_in_window(), charge_a);
            prop_assert_eq!(budget.total_charged(), charge_a);
            prop_assert_eq!(budget.remaining_in_window(), limit - charge_a);
            prop_assert_eq!(budget.refusal_count(), 0);
        } else {
            match res_a {
                Err(refusal) => {
                    prop_assert!(refusal.exceeds_limit_alone());
                    prop_assert_eq!(refusal.remaining_in_window(), limit);
                    prop_assert_eq!(refusal.deficit(), charge_a - limit);
                    prop_assert_eq!(budget.refusal_count(), 1);
                    prop_assert_eq!(budget.total_charged(), 0);
                }
                Ok(()) => prop_assert!(false, "charge exceeding limit must be refused"),
            }
        }

        let t1 = t0 + FUEL_RATE_WINDOW + Duration::from_millis(1);
        prop_assert_eq!(budget.remaining_at(t1), limit);
        let prev_total = budget.total_charged();
        if charge_b <= limit {
            prop_assert!(budget.try_charge(t1, charge_b).is_ok());
            prop_assert_eq!(budget.total_charged(), prev_total + charge_b);
            prop_assert_eq!(budget.charged_in_window(), charge_b);
        }

        let defaults = AccountQuotas::default();
        prop_assert!(defaults.validate().is_ok());
    }

    #[test]
    fn admission_lock_verb_roundtrip_and_decode_key_hex(
        verb_idx in 0usize..Verb::ALL.len(),
        key_bytes in prop::array::uniform32(any::<u8>()),
        bad_len in 0usize..64,
    ) {
        let verb = Verb::ALL[verb_idx];
        prop_assert_eq!(Verb::from_name(verb.name()), Some(verb));
        prop_assert_eq!(Verb::from_name("not_a_verb"), None);

        let mut hex = String::with_capacity(64);
        for b in key_bytes {
            use std::fmt::Write as _;
            let _ = write!(&mut hex, "{b:02x}");
        }
        prop_assert_eq!(decode_key_hex(&hex), Some(key_bytes));
        prop_assert_eq!(decode_key_hex(&hex.to_ascii_uppercase()), Some(key_bytes));

        let short = "a".repeat(bad_len);
        prop_assert_eq!(decode_key_hex(&short), None);
    }

    #[test]
    fn admission_lock_boolean_laws_and_validation(
        role_a in "[a-z]{3,8}",
        role_b in "[a-z]{3,8}",
        has_a in any::<bool>(),
        has_b in any::<bool>(),
    ) {
        let mut roles = BTreeSet::new();
        if has_a {
            roles.insert(role_a.clone());
        }
        if has_b {
            roles.insert(role_b.clone());
        }
        let facts = AdmissionFacts {
            roles,
            ..AdmissionFacts::default()
        };

        let expr_a = LockExpr::Role(role_a.clone());
        let expr_b = LockExpr::Role(role_b.clone());
        let all_of = LockExpr::AllOf(vec![expr_a.clone(), expr_b.clone()]);
        let any_of = LockExpr::AnyOf(vec![expr_a.clone(), expr_b.clone()]);
        let not_a = LockExpr::Not(Box::new(expr_a.clone()));

        prop_assert!(validate_lock(&all_of).is_ok());
        prop_assert!(validate_lock(&any_of).is_ok());
        prop_assert!(validate_lock(&not_a).is_ok());

        let adm_a = evaluate(&expr_a, &facts, &NoLocks).admitted;
        let adm_b = evaluate(&expr_b, &facts, &NoLocks).admitted;
        prop_assert_eq!(evaluate(&all_of, &facts, &NoLocks).admitted, adm_a && adm_b);
        prop_assert_eq!(evaluate(&any_of, &facts, &NoLocks).admitted, adm_a || adm_b);
        prop_assert_eq!(evaluate(&not_a, &facts, &NoLocks).admitted, !adm_a);
        prop_assert!(evaluate(&LockExpr::AllOf(Vec::new()), &facts, &NoLocks).admitted);
        prop_assert!(!evaluate(&LockExpr::AnyOf(Vec::new()), &facts, &NoLocks).admitted);
    }
}
