//! Property-based audit suite for `id_store::numeric_registry` (run 014828).
//!
//! Audited module: `pkgs/id/crates/id-store/src/numeric_registry.rs`
//! Refs #10277, #4405, #20785

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_core::numeric_value::{
    BigInt, KIND_BINARY_FLOAT, KIND_DECIMAL, KIND_INTEGER, NumericLimits, NumericValue,
};
use id_store::numeric_registry::{
    ALL_KINDS, NumericNamespacePolicy, NumericRegistry, NumericRegistryError, POLICY_VERSION,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `NumericRegistry::admit` enforces the exact `allowed_kinds` bitmask across
    /// integer and decimal values and returns `KindNotAllowed` before budget checks.
    #[test]
    fn allowed_kinds_bitmask_gating_matches_policy(
        mask in 0u8..=ALL_KINDS,
        int_val in any::<i64>(),
        dec_coeff in any::<i64>(),
        dec_exp in -20i64..=20i64,
    ) {
        let policy = NumericNamespacePolicy::with_limits(mask, NumericLimits::default());
        prop_assert_eq!(policy.version, POLICY_VERSION);
        let registry = NumericRegistry::new(policy);
        prop_assert_eq!(registry.policy(), policy);

        let iv = NumericValue::integer(BigInt::from_i64(int_val));
        let int_allowed = (mask & (1 << KIND_INTEGER)) != 0;
        match registry.admit(iv.clone()) {
            Ok(key) => {
                prop_assert!(int_allowed);
                prop_assert_eq!(key.value(), &iv);
            }
            Err(err) => {
                prop_assert!(!int_allowed);
                prop_assert_eq!(
                    err.clone(),
                    NumericRegistryError::KindNotAllowed { kind: KIND_INTEGER }
                );
                prop_assert_eq!(err.code(), "kind_not_allowed");
                prop_assert!(!err.to_string().is_empty());
            }
        }

        let dv = NumericValue::decimal(&BigInt::from_i64(dec_coeff), &BigInt::from_i64(dec_exp));
        let dec_allowed = (mask & (1 << KIND_DECIMAL)) != 0;
        match registry.admit(dv.clone()) {
            Ok(key) => {
                prop_assert!(dec_allowed);
                prop_assert_eq!(key.value(), &dv);
            }
            Err(err) => {
                prop_assert!(!dec_allowed);
                prop_assert_eq!(
                    err.clone(),
                    NumericRegistryError::KindNotAllowed { kind: KIND_DECIMAL }
                );
                prop_assert_eq!(err.code(), "kind_not_allowed");
            }
        }
    }

    /// Operational magnitude budget rejects integers exceeding `max_magnitude_bytes`
    /// while admitting integers within budget, and kind check takes precedence over budget.
    #[test]
    fn operational_budget_boundary_and_kind_precedence(
        budget in 1usize..=16,
        mag_len in 1usize..=24,
        negative in any::<bool>(),
    ) {
        let mut mag = vec![0xABu8; mag_len];
        mag[0] = 0xFF; // ensure leading non-zero byte so magnitude byte length == mag_len
        let val = NumericValue::integer(BigInt::from_be_magnitude(negative, &mag));

        let all_reg = NumericRegistry::new(NumericNamespacePolicy::with_limits(
            ALL_KINDS,
            NumericLimits {
                max_magnitude_bytes: budget,
            },
        ));
        if mag_len <= budget {
            let admitted = all_reg.admit(val.clone()).expect("within budget");
            prop_assert_eq!(admitted.value(), &val);
        } else {
            let err = all_reg.admit(val.clone()).unwrap_err();
            prop_assert!(matches!(err, NumericRegistryError::Numeric(_)));
            prop_assert_eq!(err.code(), "resource_limit");
            prop_assert!(!err.to_string().is_empty());
        }

        // Disallowed kind must fail with KindNotAllowed even when over budget
        let no_int_reg = NumericRegistry::new(NumericNamespacePolicy::with_limits(
            (1 << KIND_DECIMAL) | (1 << KIND_BINARY_FLOAT),
            NumericLimits {
                max_magnitude_bytes: budget,
            },
        ));
        prop_assert_eq!(
            no_int_reg.admit(val).unwrap_err(),
            NumericRegistryError::KindNotAllowed { kind: KIND_INTEGER }
        );
    }

    /// `NumericNamespacePolicy::ordered()` admits all three stable kinds under default limits.
    #[test]
    fn ordered_policy_admits_integers_and_decimals(
        n in any::<i64>(),
        exp in -50i64..=50i64,
    ) {
        let policy = NumericNamespacePolicy::ordered();
        prop_assert_eq!(policy.version, POLICY_VERSION);
        prop_assert_eq!(policy.allowed_kinds, ALL_KINDS);
        let registry = NumericRegistry::new(policy);

        let iv = NumericValue::integer(BigInt::from_i64(n));
        let admitted_iv = registry.admit(iv.clone()).unwrap();
        prop_assert_eq!(admitted_iv.value(), &iv);

        let dv = NumericValue::decimal(&BigInt::from_i64(n), &BigInt::from_i64(exp));
        let admitted_dv = registry.admit(dv.clone()).unwrap();
        prop_assert_eq!(admitted_dv.value(), &dv);
    }
}
