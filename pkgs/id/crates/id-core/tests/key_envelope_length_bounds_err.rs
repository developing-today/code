//! Integration oracle verifying that `key_envelope::decrypt` rejects empty,
//! truncated, and overlong envelopes before invoking Argon2id.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::key_envelope::decrypt;

#[test]
fn decrypt_rejects_invalid_envelope_lengths_immediately() {
    assert!(decrypt(b"passphrase", &[]).is_err());
    assert!(decrypt(b"passphrase", &[0_u8; 107]).is_err());
    assert!(decrypt(b"passphrase", &[0_u8; 109]).is_err());
}
