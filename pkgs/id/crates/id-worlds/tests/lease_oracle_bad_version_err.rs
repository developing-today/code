//! World admission lease oracle: unsupported payload version refusal.
//!
//! Refs #10192

#![expect(clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_worlds::world::{ADMISSION_LEASE_VERSION, AdmissionLeaseError, SignedAdmissionLease};

#[test]
fn lease_with_unsupported_version_is_refused() {
    let writer = SigningKey::from_bytes(&[36_u8; 32]);
    let pinned = *writer.verifying_key().as_bytes();
    let now = 1_700_000_000_000;

    let mut lease =
        SignedAdmissionLease::issue("world-ver", &writer, now, 30_000).expect("issue lease");
    lease.lease.version = ADMISSION_LEASE_VERSION + 1;

    assert_eq!(
        lease.verify(pinned, "world-ver", now + 100),
        Err(AdmissionLeaseError::UnsupportedVersion)
    );
}
