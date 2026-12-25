//! World admission lease oracle: existing participants bypass lease expiry.
//!
//! Refs #10192

#![expect(clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_worlds::world::{ReplicaAdmissionGate, SignedAdmissionLease};

#[test]
fn existing_participants_are_admitted_without_valid_lease() {
    let writer = SigningKey::from_bytes(&[40_u8; 32]);
    let pinned = *writer.verifying_key().as_bytes();
    let issued_at = 1_700_000_000_000;
    let mut present = BTreeSet::new();
    present.insert(7);

    let no_lease_gate = ReplicaAdmissionGate::new(None, pinned, "world-g1", present.clone());
    assert!(no_lease_gate.is_existing(7));
    assert!(no_lease_gate.admit(7, issued_at + 999_999).is_ok());

    let lease =
        SignedAdmissionLease::issue("world-g1", &writer, issued_at, 5_000).expect("issue lease");
    let expired_gate = ReplicaAdmissionGate::new(Some(lease), pinned, "world-g1", present);
    assert!(expired_gate.admit(7, issued_at + 50_000).is_ok());
}
