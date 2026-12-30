#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for `id_store::numeric_registry` (`NumericNamespacePolicy`,
//! `NumericRegistry`, `NumericKey`, and `NumericRegistryError`).
//!
//! Pass 4 audit (`094031`), `Refs #10277`.

use id_core::numeric_value::{
    BigInt, DEFAULT_MAX_MAGNITUDE_BYTES, KIND_BINARY_FLOAT, KIND_DECIMAL, KIND_INTEGER,
    NumericLimits, NumericValue,
};
use id_store::numeric_registry::{
    ALL_KINDS, NumericNamespacePolicy, NumericRegistry, NumericRegistryError, POLICY_VERSION,
};
use proptest::prelude::*;

fn arb_numeric_value() -> impl Strategy<Value = NumericValue> {
    prop_oneof![
        any::<i128>().prop_map(|v| NumericValue::integer(BigInt::from_i128(v))),
        (any::<i64>(), -500i64..=500i64)
            .prop_map(|(c, e)| NumericValue::decimal(&BigInt::from_i64(c), &BigInt::from_i64(e))),
        (any::<bool>(), any::<u64>(), -500i64..=500i64).prop_map(|(neg, sig, exp)| {
            NumericValue::binary_float(neg, &BigInt::from_u64(sig), &BigInt::from_i64(exp))
                .unwrap()
        }),
    ]
}

#[test]
fn ordered_policy_constants_and_kind_bits() {
    let policy = NumericNamespacePolicy::ordered();
    assert_eq!(policy.version, POLICY_VERSION);
    assert_eq!(policy.allowed_kinds, ALL_KINDS);
    assert_eq!(policy.limits.max_magnitude_bytes, DEFAULT_MAX_MAGNITUDE_BYTES);
    assert_ne!(ALL_KINDS & (1 << KIND_INTEGER), 0);
    assert_ne!(ALL_KINDS & (1 << KIND_DECIMAL), 0);
    assert_ne!(ALL_KINDS & (1 << KIND_BINARY_FLOAT), 0);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_ordered_policy_admits_all_valid_kinds_and_preserves_value(
        val in arb_numeric_value(),
    ) {
        let reg = NumericRegistry::new(NumericNamespacePolicy::ordered());
        prop_assert_eq!(reg.policy(), NumericNamespacePolicy::ordered());

        let key = reg.admit(val.clone()).unwrap();
        prop_assert_eq!(key.value(), &val);
        prop_assert!(!format!("{key:?}").is_empty());
    }

    #[test]
    fn prop_bitmask_gating_matches_kind_tag_exactly(
        mask in any::<u8>(),
        val in arb_numeric_value(),
    ) {
        let policy = NumericNamespacePolicy::with_limits(mask, NumericLimits::default());
        let reg = NumericRegistry::new(policy);
        let bit = 1u8 << val.kind_tag();

        match reg.admit(val.clone()) {
            Ok(key) => {
                prop_assert_ne!(mask & bit, 0);
                prop_assert_eq!(key.value(), &val);
            }
            Err(NumericRegistryError::KindNotAllowed { kind }) => {
                prop_assert_eq!(mask & bit, 0);
                prop_assert_eq!(kind, val.kind_tag());
                prop_assert_eq!(
                    NumericRegistryError::KindNotAllowed { kind }.code(),
                    "kind_not_allowed"
                );
                prop_assert!(
                    NumericRegistryError::KindNotAllowed { kind }
                        .to_string()
                        .contains(&kind.to_string())
                );
            }
            Err(NumericRegistryError::Numeric(err)) => {
                prop_assert_ne!(mask & bit, 0);
                prop_assert!(!err.code().is_empty());
            }
        }
    }

    #[test]
    fn prop_kind_rejection_precedes_zero_budget_error(
        val in arb_numeric_value(),
    ) {
        // Mask excludes this value's kind, and operational budget is 0 bytes.
        let excluded_mask = ALL_KINDS & !(1u8 << val.kind_tag());
        let policy = NumericNamespacePolicy::with_limits(
            excluded_mask,
            NumericLimits { max_magnitude_bytes: 0 },
        );
        let reg = NumericRegistry::new(policy);
        let err = reg.admit(val.clone()).unwrap_err();
        prop_assert_eq!(
            &err,
            &NumericRegistryError::KindNotAllowed { kind: val.kind_tag() }
        );
        prop_assert_eq!(err.code(), "kind_not_allowed");
    }

    #[test]
    fn prop_empty_mask_rejects_every_numeric_value(val in arb_numeric_value()) {
        let reg = NumericRegistry::new(NumericNamespacePolicy::with_limits(
            0,
            NumericLimits::default(),
        ));
        let err = reg.admit(val.clone()).unwrap_err();
        prop_assert_eq!(
            err,
            NumericRegistryError::KindNotAllowed { kind: val.kind_tag() }
        );
    }
}
