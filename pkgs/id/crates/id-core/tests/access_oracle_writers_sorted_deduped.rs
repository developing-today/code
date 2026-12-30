//! `AccessPolicy` oracle: `writers()` is sorted and deduplicated.
//!
//! Refs #10192

use id_core::access::AccessPolicy;
use iroh_base::SecretKey;

#[test]
fn writers_snapshot_is_sorted_and_deduplicated() {
    let a = SecretKey::from_bytes(&[7_u8; 32]).public();
    let b = SecretKey::from_bytes(&[8_u8; 32]).public();
    let c = SecretKey::from_bytes(&[9_u8; 32]).public();

    let policy = AccessPolicy::restricted([c, a, b, a]);
    policy.allow(b);

    let writers = policy.writers();
    assert_eq!(writers.len(), 3);
    let strs: Vec<String> = writers.iter().map(ToString::to_string).collect();
    let mut expected = strs.clone();
    expected.sort();
    assert_eq!(strs, expected);
}
