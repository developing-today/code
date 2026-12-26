//! `AccessPolicy` oracle: restricted allowlist permits only listed peers.
//!
//! Refs #10192

use id_core::access::AccessPolicy;
use iroh_base::SecretKey;

#[test]
fn restricted_policy_allows_listed_peer_and_denies_unlisted() {
    let allowed = SecretKey::from_bytes(&[2_u8; 32]).public();
    let denied = SecretKey::from_bytes(&[3_u8; 32]).public();
    let policy = AccessPolicy::restricted([allowed]);

    assert!(!policy.is_open());
    assert!(policy.can_write(&allowed));
    assert!(!policy.can_write(&denied));
}
