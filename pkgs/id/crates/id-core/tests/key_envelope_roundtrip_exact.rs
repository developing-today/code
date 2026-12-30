//! Integration oracle verifying `key_envelope::encrypt` and `decrypt`
//! round-trip a 32-byte key with the expected 108-byte `IDKEY` v1 layout.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::key_envelope::{MIN_PASSPHRASE_BYTES, decrypt, encrypt};

#[test]
fn encrypt_and_decrypt_round_trip_with_v1_header_layout() {
    assert_eq!(MIN_PASSPHRASE_BYTES, 8);
    let key = [0x42_u8; 32];
    let pass = b"correct horse battery staple";
    let env = encrypt(pass, &key).expect("encrypt key");

    assert_eq!(env.len(), 108);
    assert_eq!(&env[..5], b"IDKEY");
    assert_eq!(env[5], 1);
    assert_eq!(env[6], 1);
    assert_eq!(env[7], 1);
    assert_eq!(decrypt(pass, &env).expect("decrypt key"), key);
}
