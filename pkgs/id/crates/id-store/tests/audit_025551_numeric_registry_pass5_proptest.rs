//! Pass-5 property-based audit tests for `id_store::numeric_registry` (Refs #10277).
//!
//! Validates:
//! - `NumericNamespacePolicy::ordered()` admission across arbitrary integers, decimals,
//!   and finite binary floats with exact value preservation.
//! - Kind-mask bit filtering across all `0..=ALL_KINDS` masks and unused high bits,
//!   plus stable `code()` and `Display` output on `KindNotAllowed`.
//! - Kind-before-budget error precedence under tight `NumericLimits { max_magnitude_bytes }`.

use id_core::numeric_value::{
    BigInt, KIND_BINARY_FLOAT, KIND_DECIMAL, KIND_INTEGER, NumericLimits, NumericValue,
};
use id_store::numeric_registry::{
    ALL_KINDS, NumericNamespacePolicy, NumericRegistry, NumericRegistryError, POLICY_VERSION,
};
use proptest::prelude::*;

fn arb_numeric_value() -> impl Strategy<Value = NumericValue> {
    prop_oneof![
        any::<i128>().prop_map(|v| NumericValue::integer(BigInt::from_i128(v))),
        (any::<i64>(), -500_i64..=500_i64)
            .prop_map(|(c, e)| NumericValue::decimal(&BigInt::from_i64(c), &BigInt::from_i64(e))),
        (any::<bool>(), any::<u64>(), -500_i64..=500_i64).prop_filter_map(
            "valid finite binary float",
            |(neg, sig, exp)| {
                NumericValue::binary_float(neg, &BigInt::from_u64(sig), &BigInt::from_i64(exp))
                    .ok()
            },
        ),
    ]
}

proptest! {
    #[test]
    fn ordered_policy_admits_all_kinds_and_preserves_value(value in arb_numeric_value()) {
        let policy = NumericNamespacePolicy::ordered();
        prop_assert_eq!(policy.version, POLICY_VERSION);
        prop_assert_eq!(policy.allowed_kinds, ALL_KINDS);

        let reg = NumericRegistry::new(policy);
        prop_assert_eq!(reg.policy(), policy);

        let key = reg
            .admit(value.clone())
            .map_err(|err| TestCaseError::fail(format!("ordered policy rejected value: {err}")))?;
        prop_assert_eq!(key.value(), &value);
    }

    #[test]
    fn kind_mask_controls_admission_and_ignores_unused_high_bits(
        value in arb_numeric_value(),
        low_mask in 0_u8..=ALL_KINDS,
        high_bits in any::<u8>(),
    ) {
        let mask = low_mask | (high_bits & !ALL_KINDS);
        let policy = NumericNamespacePolicy::with_limits(mask, NumericLimits::default());
        let reg = NumericRegistry::new(policy);
        let tag = value.kind_tag();
        let allowed = (low_mask & (1_u8 << tag)) != 0;

        match reg.admit(value.clone()) {
            Ok(key) => {
                prop_assert!(allowed);
                prop_assert_eq!(key.value(), &value);
            }
            Err(err @ NumericRegistryError::KindNotAllowed { kind }) => {
                prop_assert!(!allowed);
                prop_assert_eq!(kind, tag);
                prop_assert_eq!(err.code(), "kind_not_allowed");
                prop_assert!(!err.to_string().is_empty());
            }
            Err(other) => {
                return Err(TestCaseError::fail(format!("unexpected error: {other}")));
            }
        }
    }

    #[test]
    fn kind_validation_precedes_operational_magnitude_budget(
        nonzero_mag in 1_u128..=u128::MAX,
    ) {
        let magnitude = BigInt::from_be_magnitude(false, &nonzero_mag.to_be_bytes());
        let int_val = NumericValue::integer(magnitude.clone());
        let dec_val = NumericValue::decimal(&magnitude, &BigInt::from_i64(0));

        // Zero-byte magnitude budget rejects non-zero magnitudes when kind is allowed.
        let tight = NumericLimits {
            max_magnitude_bytes: 0,
        };
        let allow_all = NumericRegistry::new(NumericNamespacePolicy::with_limits(ALL_KINDS, tight));
        prop_assert!(matches!(
            allow_all.admit(int_val.clone()),
            Err(NumericRegistryError::Numeric(_))
        ));
        prop_assert!(matches!(
            allow_all.admit(dec_val.clone()),
            Err(NumericRegistryError::Numeric(_))
        ));

        // When kind is disallowed, KindNotAllowed takes precedence over budget error.
        let float_only = NumericRegistry::new(NumericNamespacePolicy::with_limits(
            1_u8 << KIND_BINARY_FLOAT,
            tight,
        ));
        prop_assert_eq!(
            float_only.admit(int_val),
            Err(NumericRegistryError::KindNotAllowed { kind: KIND_INTEGER })
        );
        prop_assert_eq!(
            float_only.admit(dec_val),
            Err(NumericRegistryError::KindNotAllowed { kind: KIND_DECIMAL })
        );
    }
}
