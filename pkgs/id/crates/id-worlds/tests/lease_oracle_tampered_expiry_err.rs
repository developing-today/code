//! World admission lease oracle: tampered expiry fails signature check.
//!
//! Refs #10192

#![expect(clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_worlds::world::{AdmissionLeaseError, SignedAdmissionLease};

#[test]
fn extending_expiry_after_signing_returns_bad_signature() {
    let writer = SigningKey::from_bytes(&[37_u8; 32]);
    let pinned = *writer.verifying_key().as_bytes();
    let now = 1_700_000_000_000;

    let mut lease =
        SignedAdmissionLease::issue("world-tamp", &writer, now, 30_000).expect("issue lease");
    lease.lease.expires_at_unix_ms += 60_000;

    assert_eq!(
        lease.verify(pinned, "world-tamp", now + 1_000),
        Err(AdmissionLeaseError::BadSignature)
    );
}
