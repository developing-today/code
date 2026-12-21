#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::key_envelope::{decrypt, encrypt};

#[test]
fn wrong_length_envelopes_fail_with_length_error() {
    for len in [0usize, 1, 59, 107, 109, 256] {
        let buf = vec![0u8; len];
        let err = decrypt(b"passphrase", &buf).unwrap_err().to_string();
        assert!(
            err.contains("length"),
            "expected length error for len={len}, got {err}"
        );
    }
}

#[test]
fn wrong_passphrase_fails_decryption() {
    let key = [0x11u8; 32];
    let env = encrypt(b"right-passphrase", &key).unwrap();
    assert!(decrypt(b"wrong-passphrase", &env).is_err());
}
