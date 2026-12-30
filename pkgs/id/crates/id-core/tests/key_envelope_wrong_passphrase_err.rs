//! Integration oracle verifying that `key_envelope::decrypt` rejects wrong
//! and empty passphrases against a valid encrypted envelope.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::key_envelope::{decrypt, encrypt};

#[test]
fn decrypt_fails_for_wrong_and_empty_passphrases() {
    let key = [0x7c_u8; 32];
    let env = encrypt(b"right-passphrase", &key).expect("encrypt");

    assert!(decrypt(b"wrong-passphrase", &env).is_err());
    assert!(decrypt(b"", &env).is_err());
}
