//! World admission lease oracle: valid issue and verify round-trip.
//!
//! Refs #10192

#![expect(clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_worlds::world::SignedAdmissionLease;

#[test]
fn issued_lease_verifies_across_half_open_window() {
    let writer = SigningKey::from_bytes(&[31_u8; 32]);
    let pinned = *writer.verifying_key().as_bytes();
    let issued_at = 1_700_000_000_000;
    let duration_ms = 60_000;

    let lease = SignedAdmissionLease::issue("world-alpha", &writer, issued_at, duration_ms)
        .expect("issue lease");

    assert_eq!(lease.lease.duration_ms(), duration_ms);
    assert!(lease.verify(pinned, "world-alpha", issued_at).is_ok());
    assert!(lease.admits_new_spectator(pinned, "world-alpha", issued_at + duration_ms - 1));
    assert_eq!(lease.remaining_ms(issued_at + 10_000), 50_000);
}
