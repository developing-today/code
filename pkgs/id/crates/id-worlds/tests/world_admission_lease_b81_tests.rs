#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_worlds::world::{
    ADMISSION_LEASE_DOMAIN, ADMISSION_LEASE_VERSION, AdmissionLeaseError,
    MAX_ADMISSION_LEASE_DURATION_MS, ReplicaAdmissionGate, SignedAdmissionLease,
};

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

#[test]
fn signed_admission_lease_issue_verify_and_remaining_ms() {
    assert!(!ADMISSION_LEASE_DOMAIN.is_empty());
    assert_eq!(ADMISSION_LEASE_VERSION, 1);

    let key = signing_key(11);
    let source = key.verifying_key().to_bytes();
    let now = 1_700_000_000_000_u64;
    let lease = SignedAdmissionLease::issue("world-a", &key, now, 60_000).unwrap();

    assert_eq!(lease.lease.duration_ms(), 60_000);
    assert!(lease.verify(source, "world-a", now + 10_000).is_ok());
    assert!(lease.admits_new_spectator(source, "world-a", now + 10_000));
    assert_eq!(lease.remaining_ms(now + 10_000), 50_000);
}

#[test]
fn signed_admission_lease_rejects_excessive_duration_and_wrong_bindings() {
    let key = signing_key(12);
    let other = signing_key(13);
    let now = 1_700_000_000_000_u64;

    assert!(
        SignedAdmissionLease::issue("world-a", &key, now, MAX_ADMISSION_LEASE_DURATION_MS + 1)
            .is_none()
    );
    assert!(SignedAdmissionLease::issue("world-a", &key, now, 0).is_none());

    let lease = SignedAdmissionLease::issue("world-a", &key, now, 30_000).unwrap();
    assert_eq!(
        lease.verify(other.verifying_key().to_bytes(), "world-a", now),
        Err(AdmissionLeaseError::WrongSource)
    );
    assert_eq!(
        lease.verify(key.verifying_key().to_bytes(), "world-b", now),
        Err(AdmissionLeaseError::WrongWorld)
    );
    assert_eq!(
        lease.verify(key.verifying_key().to_bytes(), "world-a", now - 1),
        Err(AdmissionLeaseError::NotYetValid)
    );
    assert_eq!(
        lease.verify(key.verifying_key().to_bytes(), "world-a", now + 30_001),
        Err(AdmissionLeaseError::Expired)
    );
}

#[test]
fn replica_admission_gate_allows_existing_participants_without_lease() {
    let key = signing_key(14);
    let source = key.verifying_key().to_bytes();
    let existing: BTreeSet<u64> = [7_u64, 9_u64].into_iter().collect();
    let gate = ReplicaAdmissionGate::new(None, source, "world-a".to_owned(), existing);

    assert!(gate.is_existing(7));
    assert!(!gate.is_existing(99));
    assert!(gate.admit(7, 1_700_000_000_000).is_ok());
    assert_eq!(
        gate.admit(99, 1_700_000_000_000),
        Err(AdmissionLeaseError::NoLease)
    );
}
