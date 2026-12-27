//! `AccessPolicy` oracle: default policy fails closed.
//!
//! Refs #10192

use id_core::access::AccessPolicy;
use iroh_base::SecretKey;

#[test]
fn default_policy_is_closed_and_denies_arbitrary_peer() {
    let policy = AccessPolicy::default();
    let peer = SecretKey::from_bytes(&[1_u8; 32]).public();
    assert!(!policy.is_open());
    assert!(!policy.can_write(&peer));
    assert_eq!(policy.writers(), [] as [iroh_base::PublicKey; 0]);
}
