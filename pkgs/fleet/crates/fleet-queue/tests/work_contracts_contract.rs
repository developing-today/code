use std::cmp::Ordering;

use fleet_queue::work::contracts::{
    COMMAND_SCHEMA_VERSION, DIGEST_DOMAINS, INTENT_SCHEMA_VERSION, RESULT_SCHEMA_VERSION, WorkRef,
    cmp_canonical_decimal, is_canonical_decimal,
};

#[test]
fn contract_schema_versions_and_digest_domains_are_pinned() {
    assert_eq!(COMMAND_SCHEMA_VERSION, "fleet.command/v1");
    assert_eq!(RESULT_SCHEMA_VERSION, "fleet.result/v1");
    assert_eq!(INTENT_SCHEMA_VERSION, "fleet.command-intent/v1");
    assert_eq!(DIGEST_DOMAINS.len(), 3);
    assert!(DIGEST_DOMAINS.contains(&INTENT_SCHEMA_VERSION));
}

#[test]
fn canonical_decimal_validation_and_numeric_ordering() {
    assert!(is_canonical_decimal("0"));
    assert!(is_canonical_decimal("42"));
    assert!(!is_canonical_decimal(""));
    assert!(!is_canonical_decimal("01"));
    assert!(!is_canonical_decimal("-5"));
    assert!(!is_canonical_decimal("12a"));

    assert_eq!(cmp_canonical_decimal("9", "10"), Ordering::Less);
    assert_eq!(cmp_canonical_decimal("100", "20"), Ordering::Greater);
    assert_eq!(cmp_canonical_decimal("42", "42"), Ordering::Equal);
}

#[test]
fn work_ref_validates_and_orders_canonically() {
    let a = WorkRef::new("local", "9").expect("valid work ref");
    let b = WorkRef::new("local", "10").expect("valid work ref");
    assert!(a.validate().is_ok());
    assert!(a.qualified_uri().contains("local"));
    assert!(a.qualified_uri().contains("9"));
    assert!(a < b);

    assert!(WorkRef::new("", "1").is_err());
    assert!(WorkRef::new("local", "").is_err());
}
