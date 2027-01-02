//! Property-based tests for federation slice `b04_signature_suites`.

#[allow(
    dead_code,
    missing_docs,
    clippy::all,
    clippy::pedantic,
    clippy::nursery
)]
#[path = "../src/federation/slices/b04_signature_suites.rs"]
mod b04;

use b04::{
    ED25519_PUBLIC_KEY_LEN, ED25519_SIGNATURE_LEN, KNOWN_SUITES, SIGNATURE_DOMAIN_PREFIX,
    SUITE_ED25519_DET_CBOR_V1, SuiteRegistry, known_suite, signing_preimage,
};
use proptest::prelude::*;

#[test]
fn b04_constants_and_v1_registry_are_consistent() {
    assert_eq!(ED25519_PUBLIC_KEY_LEN, 32);
    assert_eq!(ED25519_SIGNATURE_LEN, 64);
    assert_eq!(SIGNATURE_DOMAIN_PREFIX, b"id/atlas/sig/v1");
    assert_eq!(KNOWN_SUITES.len(), 1);
    assert_eq!(
        known_suite(SUITE_ED25519_DET_CBOR_V1).map(|s| s.name),
        Some("ed25519-det-cbor-v1")
    );

    let v1 = SuiteRegistry::v1();
    assert!(!v1.is_empty());
    assert_eq!(v1.len(), 1);
    assert!(v1.allows(SUITE_ED25519_DET_CBOR_V1));
    assert_eq!(v1.allowed(), &[SUITE_ED25519_DET_CBOR_V1]);

    let empty = SuiteRegistry::with_allowlist(&[]);
    assert!(empty.is_empty());
    assert_eq!(empty.len(), 0);
    assert!(!empty.allows(SUITE_ED25519_DET_CBOR_V1));
}

proptest! {
    #[test]
    fn unknown_suite_ids_are_never_known_or_allowed_by_v1(
        id in any::<u16>().prop_filter("non-v1 suite id", |v| *v != SUITE_ED25519_DET_CBOR_V1),
    ) {
        prop_assert_eq!(known_suite(id), None);
        prop_assert!(!SuiteRegistry::v1().allows(id));
        prop_assert!(!SuiteRegistry::with_allowlist(&[]).allows(id));
    }

    #[test]
    fn signing_preimage_has_domain_prefix_zero_separator_and_exact_body(
        body in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        let preimage = signing_preimage(&body);
        let prefix_len = SIGNATURE_DOMAIN_PREFIX.len();
        prop_assert_eq!(preimage.len(), prefix_len.saturating_add(1).saturating_add(body.len()));
        prop_assert_eq!(&preimage[..prefix_len], SIGNATURE_DOMAIN_PREFIX);
        prop_assert_eq!(preimage[prefix_len], 0_u8);
        prop_assert_eq!(&preimage[prefix_len.saturating_add(1)..], body.as_slice());
    }
}
