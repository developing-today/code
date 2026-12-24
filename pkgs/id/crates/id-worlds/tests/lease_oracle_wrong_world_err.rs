//! World admission lease oracle: wrong world id refusal.
//!
//! Refs #10192

#![expect(clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_worlds::world::{AdmissionLeaseError, SignedAdmissionLease};

#[test]
fn lease_for_different_world_returns_wrong_world() {
    let writer = SigningKey::from_bytes(&[35_u8; 32]);
    let pinned = *writer.verifying_key().as_bytes();
    let now = 1_700_000_000_000;

    let lease = SignedAdmissionLease::issue("world-a", &writer, now, 30_000).expect("issue lease");

    assert_eq!(
        lease.verify(pinned, "world-b", now + 500),
        Err(AdmissionLeaseError::WrongWorld)
    );
}
