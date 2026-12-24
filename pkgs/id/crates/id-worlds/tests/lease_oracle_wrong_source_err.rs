//! World admission lease oracle: wrong source key refusal.
//!
//! Refs #10192

#![expect(clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_worlds::world::{AdmissionLeaseError, SignedAdmissionLease};

#[test]
fn lease_from_unpinned_writer_returns_wrong_source() {
    let pinned_writer = SigningKey::from_bytes(&[33_u8; 32]);
    let rogue_writer = SigningKey::from_bytes(&[34_u8; 32]);
    let pinned = *pinned_writer.verifying_key().as_bytes();
    let now = 1_700_000_000_000;

    let lease = SignedAdmissionLease::issue("world-beta", &rogue_writer, now, 30_000)
        .expect("rogue lease issued");

    assert_eq!(
        lease.verify(pinned, "world-beta", now + 1_000),
        Err(AdmissionLeaseError::WrongSource)
    );
    assert!(!lease.admits_new_spectator(pinned, "world-beta", now + 1_000));
}
