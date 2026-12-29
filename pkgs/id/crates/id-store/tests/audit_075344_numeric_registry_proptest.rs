//! Property-based tests for `id_store::numeric_registry` (audit run 2026-12-25T07:53:44Z).
//!
//! Covers policy kind-mask admission/refusal, operational `max_magnitude_bytes`
//! boundary checks, `NumericKey::value` preservation, and `NumericRegistryError::code`
//! stability across integers and decimals.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::numeric_value::{
    BigInt, KIND_BINARY_FLOAT, KIND_DECIMAL, KIND_INTEGER, NumericLimits, NumericValue,
};
use id_store::numeric_registry::{
    ALL_KINDS, NumericNamespacePolicy, NumericRegistry, NumericRegistryError, POLICY_VERSION,
};
use proptest::prelude::*;

#[test]
fn ordered_policy_constants_and_mask() {
    let policy = NumericNamespacePolicy::ordered();
    assert_eq!(policy.version, POLICY_VERSION);
    assert_eq!(policy.allowed_kinds, ALL_KINDS);
    assert_ne!(ALL_KINDS & (1 << KIND_INTEGER), 0);
    assert_ne!(ALL_KINDS & (1 << KIND_DECIMAL), 0);
    assert_ne!(ALL_KINDS & (1 << KIND_BINARY_FLOAT), 0);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_ordered_policy_admits_all_i64_integers_and_decimals(
        n in any::<i64>(),
        exp in -20i64..=20i64,
    ) {
        let reg = NumericRegistry::new(NumericNamespacePolicy::ordered());
        prop_assert_eq!(reg.policy(), NumericNamespacePolicy::ordered());

        let int_val = NumericValue::integer(BigInt::from_i64(n));
        let key = reg.admit(int_val.clone()).expect("ordered admits integer");
        prop_assert_eq!(key.value(), &int_val);

        let dec_val = NumericValue::decimal(&BigInt::from_i64(n), &BigInt::from_i64(exp));
        let dec_key = reg.admit(dec_val.clone()).expect("ordered admits decimal");
        prop_assert_eq!(dec_key.value(), &dec_val);
    }

    #[test]
    fn prop_kind_mask_enforces_allowed_kinds_before_comparator(
        mask in 0u8..=ALL_KINDS,
        n in -10_000i64..=10_000i64,
    ) {
        let policy = NumericNamespacePolicy::with_limits(
            mask,
            NumericLimits {
                max_magnitude_bytes: 64,
            },
        );
        let reg = NumericRegistry::new(policy);

        let int_val = NumericValue::integer(BigInt::from_i64(n));
        let int_allowed = (mask & (1 << KIND_INTEGER)) != 0;
        match reg.admit(int_val.clone()) {
            Ok(key) => {
                prop_assert!(int_allowed);
                prop_assert_eq!(key.value(), &int_val);
            }
            Err(err) => {
                prop_assert!(!int_allowed);
                prop_assert_eq!(&err, &NumericRegistryError::KindNotAllowed { kind: KIND_INTEGER });
                prop_assert_eq!(err.code(), "kind_not_allowed");
            }
        }

        let dec_val = NumericValue::decimal(&BigInt::from_i64(n), &BigInt::zero());
        let dec_allowed = (mask & (1 << KIND_DECIMAL)) != 0;
        match reg.admit(dec_val.clone()) {
            Ok(key) => {
                prop_assert!(dec_allowed);
                prop_assert_eq!(key.value(), &dec_val);
            }
            Err(err) => {
                prop_assert!(!dec_allowed);
                prop_assert_eq!(&err, &NumericRegistryError::KindNotAllowed { kind: KIND_DECIMAL });
                prop_assert_eq!(err.code(), "kind_not_allowed");
            }
        }
    }

    #[test]
    fn prop_magnitude_budget_boundary_admits_at_limit_and_rejects_over(
        budget in 1usize..=32usize,
        negative in any::<bool>(),
    ) {
        let policy = NumericNamespacePolicy::with_limits(
            1 << KIND_INTEGER,
            NumericLimits {
                max_magnitude_bytes: budget,
            },
        );
        let reg = NumericRegistry::new(policy);

        let at_limit = NumericValue::integer(BigInt::from_be_magnitude(negative, &vec![0x7f; budget]));
        let admitted = reg.admit(at_limit.clone());
        prop_assert!(admitted.is_ok(), "magnitude equal to budget must be admitted");
        let admitted_value = admitted.unwrap();
        prop_assert_eq!(admitted_value.value(), &at_limit);

        let over_limit =
            NumericValue::integer(BigInt::from_be_magnitude(negative, &vec![0x7f; budget + 1]));
        let rejected = reg.admit(over_limit);
        prop_assert!(matches!(rejected, Err(NumericRegistryError::Numeric(_))));
        if let Err(err) = rejected {
            prop_assert!(!err.code().is_empty());
        }
    }
}
