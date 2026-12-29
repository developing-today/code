//! `AccessPolicy` oracle: runtime `allow()` shares state across clones.
//!
//! Refs #10192

use id_core::access::AccessPolicy;
use iroh_base::SecretKey;

#[test]
fn runtime_allow_mutates_shared_state_across_clones() {
    let policy = AccessPolicy::restricted([]);
    let clone = policy.clone();
    let peer = SecretKey::from_bytes(&[6_u8; 32]).public();

    assert!(!clone.can_write(&peer));
    policy.allow(peer);
    assert!(clone.can_write(&peer));
}
