#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::key_envelope::{decrypt, encrypt};

#[test]
fn flipping_salt_nonce_ciphertext_or_tag_fails_authentication() {
    let key = [0x99u8; 32];
    let pass = b"correct horse battery staple";
    let env = encrypt(pass, &key).unwrap();

    for offset in [20usize, 36, 60, 107] {
        let mut tampered = env.clone();
        tampered[offset] ^= 0x01;
        assert!(
            decrypt(pass, &tampered).is_err(),
            "tampering byte {offset} must fail decryption"
        );
    }
}
