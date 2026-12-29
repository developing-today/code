//! World admission lease oracle: exclusive upper expiry boundary.
//!
//! Refs #10192
//!
//! ABI drift audit note (`Refs #20792`, `Refs #20785`): this oracle test
//! exercises host-side admission lease issuance and expiry enforcement in
//! `pkgs/id/crates/id-worlds/src/world/admission_lease.rs`
//! (`SignedAdmissionLease`, `AdmissionLeaseError::Expired`). It runs strictly
//! on the Rust host layer above the Wasm32 guest ABI defined in
//! `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-world/platform.roc`, and
//! `pkgs/id/crates/id-worlds/src/sandbox.rs`, with no guest FFI or Roc
//! platform binding drift.

#![expect(clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_worlds::world::{AdmissionLeaseError, SignedAdmissionLease};

#[test]
fn lease_expires_at_exclusive_upper_bound() {
    let writer = SigningKey::from_bytes(&[39_u8; 32]);
    let pinned = *writer.verifying_key().as_bytes();
    let issued_at = 1_700_000_000_000;
    let duration_ms = 10_000;
    let expires_at = issued_at + duration_ms;

    let lease = SignedAdmissionLease::issue("world-exp", &writer, issued_at, duration_ms)
        .expect("issue lease");

    assert!(lease.verify(pinned, "world-exp", expires_at - 1).is_ok());
    assert_eq!(
        lease.verify(pinned, "world-exp", expires_at),
        Err(AdmissionLeaseError::Expired)
    );
    assert_eq!(lease.remaining_ms(expires_at), 0);
    assert_eq!(lease.remaining_ms(expires_at + 500), 0);
}
