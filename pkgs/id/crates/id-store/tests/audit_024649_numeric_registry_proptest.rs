#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit tests for `id_store::numeric_registry` (run 024649).
//!
//! Covers kind-mask filtering, kind-before-budget error precedence, operational
//! magnitude-byte budget boundaries across integer/decimal/binary-float kinds,
//! canonical zero admission under a zero-byte budget, and error code stability.

use id_core::numeric_value::{
    BigInt, KIND_BINARY_FLOAT, KIND_DECIMAL, KIND_INTEGER, NumericError, NumericLimits,
    NumericValue,
};
use id_store::numeric_registry::{
    ALL_KINDS, NumericNamespacePolicy, NumericRegistry, NumericRegistryError, POLICY_VERSION,
};
use proptest::prelude::*;

fn any_numeric_value() -> impl Strategy<Value = NumericValue> {
    prop_oneof![
        any::<i128>().prop_map(|v| NumericValue::integer(BigInt::from_i128(v))),
        (any::<i64>(), -1000i64..=1000i64).prop_map(|(c, e)| {
            NumericValue::decimal(&BigInt::from_i64(c), &BigInt::from_i64(e))
        }),
        (any::<bool>(), any::<u64>(), -1000i64..=1000i64).prop_map(|(neg, sig, exp)| {
            NumericValue::binary_float(neg, &BigInt::from_u64(sig), &BigInt::from_i64(exp))
                .unwrap()
        }),
    ]
}

proptest! {
    #[test]
    fn ordered_policy_admits_all_standard_numeric_values(value in any_numeric_value()) {
        let policy = NumericNamespacePolicy::ordered();
        prop_assert_eq!(policy.version, POLICY_VERSION);
        prop_assert_eq!(policy.allowed_kinds, ALL_KINDS);

        let registry = NumericRegistry::new(policy);
        prop_assert_eq!(registry.policy(), policy);

        let key = registry.admit(value.clone()).unwrap();
        prop_assert_eq!(key.value(), &value);
    }

    #[test]
    fn kind_mask_controls_admission_and_ignores_unused_high_bits(
        value in any_numeric_value(),
        low_mask in 0u8..=ALL_KINDS,
        high_bits in any::<u8>(),
    ) {
        let mask = low_mask | (high_bits & !ALL_KINDS);
        let policy = NumericNamespacePolicy::with_limits(mask, NumericLimits::default());
        let registry = NumericRegistry::new(policy);
        let expected_allowed = (low_mask & (1 << value.kind_tag())) != 0;

        match registry.admit(value.clone()) {
            Ok(key) => {
                prop_assert!(expected_allowed);
                prop_assert_eq!(key.value(), &value);
            }
            Err(NumericRegistryError::KindNotAllowed { kind }) => {
                prop_assert!(!expected_allowed);
                prop_assert_eq!(kind, value.kind_tag());
                prop_assert_eq!(
                    NumericRegistryError::KindNotAllowed { kind }.code(),
                    "kind_not_allowed"
                );
            }
            Err(NumericRegistryError::Numeric(err)) => {
                prop_assert!(false, "unexpected budget error under default limits: {err}");
            }
        }
    }

    #[test]
    fn kind_validation_takes_precedence_over_budget_limit(
        extra_bytes in 1usize..=16,
        limit in 0usize..=8,
        kind_choice in 0u8..3u8,
    ) {
        let mag = vec![0xffu8; limit + extra_bytes];
        let big = BigInt::from_be_magnitude(false, &mag);
        let value = match kind_choice {
            0 => NumericValue::integer(big),
            1 => {
                // Ensure not divisible by 10 so magnitude stays above limit.
                let mut odd_mag = mag;
                if let Some(last) = odd_mag.last_mut() {
                    *last |= 0x01;
                }
                let coeff = BigInt::from_be_magnitude(false, &odd_mag);
                NumericValue::decimal(&coeff, &BigInt::zero())
            }
            _ => {
                // Ensure odd significand so trailing zeros are not stripped.
                let mut odd_mag = mag;
                if let Some(last) = odd_mag.last_mut() {
                    *last |= 0x01;
                }
                let sig = BigInt::from_be_magnitude(false, &odd_mag);
                NumericValue::binary_float(false, &sig, &BigInt::zero()).unwrap()
            }
        };

        let disallowed_mask = ALL_KINDS & !(1 << value.kind_tag());
        let policy = NumericNamespacePolicy::with_limits(
            disallowed_mask,
            NumericLimits {
                max_magnitude_bytes: limit,
            },
        );
        let registry = NumericRegistry::new(policy);

        prop_assert_eq!(
            registry.admit(value.clone()),
            Err(NumericRegistryError::KindNotAllowed {
                kind: value.kind_tag(),
            })
        );
    }

    #[test]
    fn allowed_integer_respects_exact_magnitude_byte_budget(
        negative in any::<bool>(),
        byte_len in 1usize..=24,
        limit in 0usize..=24,
    ) {
        let mut mag = vec![0xabu8; byte_len];
        // Leading byte is nonzero (0xab), so magnitude_len() == byte_len exactly.
        mag[0] = 0xab;
        let big = BigInt::from_be_magnitude(negative, &mag);
        prop_assert_eq!(big.magnitude_len(), byte_len);

        let value = NumericValue::integer(big);
        let policy = NumericNamespacePolicy::with_limits(
            1 << KIND_INTEGER,
            NumericLimits {
                max_magnitude_bytes: limit,
            },
        );
        let registry = NumericRegistry::new(policy);

        if byte_len <= limit {
            let key = registry.admit(value.clone()).unwrap();
            prop_assert_eq!(key.value(), &value);
        } else {
            let err = registry.admit(value).unwrap_err();
            prop_assert!(matches!(
                err,
                NumericRegistryError::Numeric(NumericError::ResourceLimit {
                    field: "integer",
                    len,
                    limit: observed_limit,
                }) if len == byte_len as u64 && observed_limit == limit
            ), "expected the asserted condition to hold");
            prop_assert_eq!(err.code(), "resource_limit");
        }
    }

    #[test]
    fn canonical_zeros_pass_even_with_zero_byte_budget(kind_idx in 0u8..3u8) {
        let zero = match kind_idx {
            0 => NumericValue::integer(BigInt::zero()),
            1 => NumericValue::decimal(&BigInt::zero(), &BigInt::from_i64(42)),
            _ => NumericValue::binary_float(true, &BigInt::zero(), &BigInt::from_i64(-9)).unwrap(),
        };
        let expected_tag = match kind_idx {
            0 => KIND_INTEGER,
            1 => KIND_DECIMAL,
            _ => KIND_BINARY_FLOAT,
        };
        prop_assert_eq!(zero.kind_tag(), expected_tag);

        let policy = NumericNamespacePolicy::with_limits(
            ALL_KINDS,
            NumericLimits {
                max_magnitude_bytes: 0,
            },
        );
        let registry = NumericRegistry::new(policy);
        let key = registry.admit(zero.clone()).unwrap();
        prop_assert_eq!(key.value(), &zero);
    }
}
