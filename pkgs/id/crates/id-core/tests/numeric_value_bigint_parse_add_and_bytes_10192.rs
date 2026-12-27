#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::numeric_value::BigInt;

#[test]
fn bigint_parses_adds_and_formats_arbitrarily_large_values() {
    assert_eq!(BigInt::parse("-0").unwrap(), BigInt::zero());
    assert_eq!(BigInt::parse("+0042").unwrap().to_i128(), Some(42));
    assert_eq!(BigInt::parse(""), None);
    assert_eq!(BigInt::parse("-"), None);
    assert_eq!(BigInt::parse("12a3"), None);

    let huge_str = "12345678901234567890123456789012345678901234567890";
    let huge = BigInt::parse(huge_str).unwrap();
    assert_eq!(huge.to_i128(), None);
    assert_eq!(huge.to_decimal_string(), huge_str);
    assert_eq!(huge.to_string(), huge_str);

    let neg_huge = BigInt::parse(&format!("-{huge_str}")).unwrap();
    assert!(neg_huge.is_negative());
    assert_eq!(neg_huge.abs(), huge);
    assert_eq!(huge.add(&neg_huge), BigInt::zero());

    let mag = huge.magnitude_be_bytes();
    assert_eq!(mag.len(), huge.magnitude_len());
    assert_ne!(mag.first(), Some(&0));
    assert_eq!(BigInt::from_be_magnitude(false, &mag), huge);
    assert_eq!(BigInt::from_be_magnitude(true, &[]), BigInt::zero());
}
