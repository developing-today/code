//! World admission lease oracle: issuance duration bounds.
//!
//! Refs #10192

use ed25519_dalek::SigningKey;
use id_worlds::world::{MAX_ADMISSION_LEASE_DURATION_MS, SignedAdmissionLease};

#[test]
fn issue_returns_none_for_invalid_or_overflowing_durations() {
    let writer = SigningKey::from_bytes(&[32_u8; 32]);
    let now = 1_700_000_000_000;

    assert!(SignedAdmissionLease::issue("w", &writer, now, 0).is_none());
    assert!(
        SignedAdmissionLease::issue("w", &writer, now, MAX_ADMISSION_LEASE_DURATION_MS + 1)
            .is_none()
    );
    assert!(SignedAdmissionLease::issue("w", &writer, u64::MAX - 5, 10).is_none());
    assert!(
        SignedAdmissionLease::issue("w", &writer, now, MAX_ADMISSION_LEASE_DURATION_MS)
            .is_some()
    );
}
