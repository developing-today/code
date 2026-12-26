#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based audit suite for `id_store::numeric_registry`.
//!
//! Verifies ordered policy admission across all three numeric kinds, exact
//! kind-bitmask gating, precedence of kind validation over comparator
//! resource-budget checks, and unbounded integer admission within budget.

use id_core::numeric_value::{
    BigInt, DEFAULT_MAX_MAGNITUDE_BYTES, KIND_BINARY_FLOAT, KIND_DECIMAL, KIND_INTEGER,
    NumericLimits, NumericValue,
};
use id_store::numeric_registry::{
    ALL_KINDS, NumericNamespacePolicy, NumericRegistry, NumericRegistryError, POLICY_VERSION,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn ordered_policy_admits_all_three_kinds_and_preserves_value(
        int_val in any::<i64>(),
        dec_coeff in any::<i64>(),
        dec_exp in -10_000i64..=10_000i64,
        float_bits in any::<u64>(),
    ) {
        let policy = NumericNamespacePolicy::ordered();
        prop_assert_eq!(policy.version, POLICY_VERSION);
        prop_assert_eq!(policy.allowed_kinds, ALL_KINDS);
        prop_assert_eq!(policy.limits.max_magnitude_bytes, DEFAULT_MAX_MAGNITUDE_BYTES);

        let registry = NumericRegistry::new(policy);
        prop_assert_eq!(registry.policy(), policy);

        let v_int = NumericValue::integer(BigInt::from_i64(int_val));
        let k_int = registry.admit(v_int.clone()).unwrap();
        prop_assert_eq!(k_int.value(), &v_int);

        let v_dec = NumericValue::decimal(&BigInt::from_i64(dec_coeff), &BigInt::from_i64(dec_exp));
        let k_dec = registry.admit(v_dec.clone()).unwrap();
        prop_assert_eq!(k_dec.value(), &v_dec);

        let f = f64::from_bits(float_bits);
        if f.is_finite() {
            let v_bin = NumericValue::from_f64(f).unwrap();
            let k_bin = registry.admit(v_bin.clone()).unwrap();
            prop_assert_eq!(k_bin.value(), &v_bin);
        }
    }

    #[test]
    fn kind_bitmask_gating_matches_allowed_kinds_exactly(
        allowed_kinds in 0u8..=ALL_KINDS,
        int_val in any::<i64>(),
        dec_coeff in any::<i64>(),
        dec_exp in -1000i64..=1000i64,
        bf_neg in any::<bool>(),
        bf_sig in any::<u64>(),
        bf_exp in -1000i64..=1000i64,
    ) {
        let policy = NumericNamespacePolicy::with_limits(
            allowed_kinds,
            NumericLimits {
                max_magnitude_bytes: DEFAULT_MAX_MAGNITUDE_BYTES,
            },
        );
        let registry = NumericRegistry::new(policy);

        let values = [
            NumericValue::integer(BigInt::from_i64(int_val)),
            NumericValue::decimal(&BigInt::from_i64(dec_coeff), &BigInt::from_i64(dec_exp)),
            NumericValue::binary_float(
                bf_neg,
                &BigInt::from_u64(bf_sig),
                &BigInt::from_i64(bf_exp),
            )
            .unwrap(),
        ];

        for val in values {
            let tag = val.kind_tag();
            let expected_allowed = (allowed_kinds & (1 << tag)) != 0;
            let res = registry.admit(val.clone());
            if expected_allowed {
                let key = res.unwrap();
                prop_assert_eq!(key.value(), &val);
            } else {
                let err = res.unwrap_err();
                prop_assert_eq!(err.clone(), NumericRegistryError::KindNotAllowed { kind: tag });
                prop_assert_eq!(err.code(), "kind_not_allowed");
                prop_assert!(err.to_string().contains(&tag.to_string()));
            }
        }
    }

    #[test]
    fn kind_rejection_precedes_resource_budget_check(
        negative in any::<bool>(),
        lead_byte in 1u8..=u8::MAX,
        tail_bytes in prop::collection::vec(any::<u8>(), 15..=31),
    ) {
        let mut mag = Vec::with_capacity(1 + tail_bytes.len());
        mag.push(lead_byte);
        mag.extend_from_slice(&tail_bytes);
        let big = NumericValue::integer(BigInt::from_be_magnitude(negative, &mag));

        // Disallow KIND_INTEGER with a tight 2-byte budget: kind check must win.
        let disallow_int = NumericRegistry::new(NumericNamespacePolicy::with_limits(
            (1 << KIND_DECIMAL) | (1 << KIND_BINARY_FLOAT),
            NumericLimits {
                max_magnitude_bytes: 2,
            },
        ));
        prop_assert_eq!(
            disallow_int.admit(big.clone()),
            Err(NumericRegistryError::KindNotAllowed { kind: KIND_INTEGER })
        );

        // Allow KIND_INTEGER with the same 2-byte budget: resource limit must trigger.
        let allow_int_tight = NumericRegistry::new(NumericNamespacePolicy::with_limits(
            1 << KIND_INTEGER,
            NumericLimits {
                max_magnitude_bytes: 2,
            },
        ));
        match allow_int_tight.admit(big) {
            Err(NumericRegistryError::Numeric(err)) => {
                prop_assert!(!err.code().is_empty());
            }
            other => {
                prop_assert!(false, "expected Numeric resource limit error, got {other:?}");
            }
        }
    }

    #[test]
    fn unbounded_integers_respect_exact_byte_budget_boundary(
        negative in any::<bool>(),
        lead_byte in 1u8..=u8::MAX,
        tail_bytes in prop::collection::vec(any::<u8>(), 0..=48),
    ) {
        let mut mag = Vec::with_capacity(1 + tail_bytes.len());
        mag.push(lead_byte);
        mag.extend_from_slice(&tail_bytes);
        let exact_len = mag.len();
        let val = NumericValue::integer(BigInt::from_be_magnitude(negative, &mag));

        let exact_budget = NumericRegistry::new(NumericNamespacePolicy::with_limits(
            ALL_KINDS,
            NumericLimits {
                max_magnitude_bytes: exact_len,
            },
        ));
        let admitted = exact_budget.admit(val.clone()).unwrap();
        prop_assert_eq!(admitted.value(), &val);

        let under_budget = NumericRegistry::new(NumericNamespacePolicy::with_limits(
            ALL_KINDS,
            NumericLimits {
                max_magnitude_bytes: exact_len - 1,
            },
        ));
        prop_assert!(matches!(
            under_budget.admit(val),
            Err(NumericRegistryError::Numeric(_))
        ));
    }
}
