//! World admission lease oracle: NotYetValid before issued_at.
//!
//! Refs #10192

#![expect(clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_worlds::world::{AdmissionLeaseError, SignedAdmissionLease};

#[test]
fn lease_before_issued_at_returns_not_yet_valid() {
    let writer = SigningKey::from_bytes(&[38_u8; 32]);
    let pinned = *writer.verifying_key().as_bytes();
    let issued_at = 1_700_000_100_000;

    let lease = SignedAdmissionLease::issue("world-early", &writer, issued_at, 30_000)
        .expect("issue lease");

    assert_eq!(
        lease.verify(pinned, "world-early", issued_at - 1),
        Err(AdmissionLeaseError::NotYetValid)
    );
}
