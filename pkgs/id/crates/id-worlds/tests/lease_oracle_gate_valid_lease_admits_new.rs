//! World admission lease oracle: gate admits new spectator while lease valid.
//!
//! Refs #10192

#![expect(clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_worlds::world::{AdmissionLeaseError, ReplicaAdmissionGate, SignedAdmissionLease};

#[test]
fn gate_admits_new_spectator_during_window_and_denies_after_expiry() {
    let writer = SigningKey::from_bytes(&[42_u8; 32]);
    let pinned = *writer.verifying_key().as_bytes();
    let issued_at = 1_700_000_000_000;
    let lease =
        SignedAdmissionLease::issue("world-g3", &writer, issued_at, 15_000).expect("issue lease");
    let gate = ReplicaAdmissionGate::new(Some(lease), pinned, "world-g3", BTreeSet::new());

    assert!(gate.admit(101, issued_at + 10_000).is_ok());
    assert_eq!(
        gate.admit(101, issued_at + 15_000),
        Err(AdmissionLeaseError::Expired)
    );
}
