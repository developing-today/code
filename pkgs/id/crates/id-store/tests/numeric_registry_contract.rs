#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::numeric_value::{BigInt, KIND_INTEGER, NumericLimits, NumericValue};
use id_store::numeric_registry::{
    ALL_KINDS, NumericNamespacePolicy, NumericRegistry, POLICY_VERSION,
};

#[test]
fn numeric_registry_admits_allowed_kinds_and_rejects_disallowed_kinds() {
    assert!(POLICY_VERSION >= 1);
    assert_ne!(ALL_KINDS, 0);

    let ordered = NumericRegistry::new(NumericNamespacePolicy::ordered());
    assert_eq!(ordered.policy().allowed_kinds, ALL_KINDS);

    let int_val = NumericValue::integer(BigInt::from_i64(42));
    let admitted = ordered.admit(int_val.clone()).unwrap();
    assert_eq!(admitted.value(), &int_val);

    let int_only = NumericRegistry::new(NumericNamespacePolicy::with_limits(
        1 << KIND_INTEGER,
        NumericLimits::default(),
    ));
    assert!(int_only.admit(int_val).is_ok());

    let dec_val = NumericValue::decimal(&BigInt::from_i64(15), &BigInt::from_i64(-1));
    assert!(int_only.admit(dec_val).is_err());
}
