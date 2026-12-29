//! `AccessPolicy` oracle: open policy permits any peer.
//!
//! Refs #10192

use id_core::access::AccessPolicy;
use iroh_base::SecretKey;

#[test]
fn open_policy_allows_arbitrary_peers() {
    let policy = AccessPolicy::open();
    let p1 = SecretKey::from_bytes(&[4_u8; 32]).public();
    let p2 = SecretKey::from_bytes(&[5_u8; 32]).public();

    assert!(policy.is_open());
    assert!(policy.can_write(&p1));
    assert!(policy.can_write(&p2));
    assert_eq!(policy.writers(), [] as [iroh_base::PublicKey; 0]);
}
