//! Integration oracle verifying that flipping a single bit in salt, nonce,
//! ciphertext, or AEAD tag causes `key_envelope::decrypt` to fail.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::key_envelope::{decrypt, encrypt};

#[test]
fn single_bit_flip_in_salt_nonce_ciphertext_or_tag_fails_decrypt() {
    let key = [0x33_u8; 32];
    let pass = b"tamper-check-passphrase";
    let env = encrypt(pass, &key).expect("encrypt");

    for offset in [20_usize, 36, 60, 107] {
        let mut tampered = env.clone();
        tampered[offset] ^= 0x01;
        assert!(
            decrypt(pass, &tampered).is_err(),
            "flip at byte offset {offset} must fail AEAD verification"
        );
    }
}
