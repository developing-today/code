//! World admission lease oracle: gate with no lease refuses new spectators.
//!
//! Refs #10192

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_worlds::world::{AdmissionLeaseError, ReplicaAdmissionGate};

#[test]
fn gate_without_lease_denies_new_spectator_with_no_lease() {
    let writer = SigningKey::from_bytes(&[41_u8; 32]);
    let pinned = *writer.verifying_key().as_bytes();
    let gate = ReplicaAdmissionGate::new(None, pinned, "world-g2", BTreeSet::new());

    assert!(!gate.is_existing(99));
    assert_eq!(
        gate.admit(99, 1_700_000_000_000),
        Err(AdmissionLeaseError::NoLease)
    );
}
