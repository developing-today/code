//! Integration oracle verifying that `key_envelope::decrypt` rejects
//! envelopes with unsupported KDF or cipher algorithm tags.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::key_envelope::decrypt;

fn valid_header_stub() -> [u8; 108] {
    let mut buf = [0_u8; 108];
    buf[..5].copy_from_slice(b"IDKEY");
    buf[5] = 1;
    buf[6] = 1;
    buf[7] = 1;
    buf[8..12].copy_from_slice(&19_456_u32.to_le_bytes());
    buf[12..16].copy_from_slice(&2_u32.to_le_bytes());
    buf[16..20].copy_from_slice(&1_u32.to_le_bytes());
    buf
}

#[test]
fn decrypt_rejects_unsupported_kdf_and_cipher_tags() {
    let mut bad_kdf = valid_header_stub();
    bad_kdf[6] = 9;
    let err = decrypt(b"passphrase", &bad_kdf).expect_err("bad KDF must fail");
    assert!(err.to_string().contains("KDF"), "{err}");

    let mut bad_cipher = valid_header_stub();
    bad_cipher[7] = 9;
    let err = decrypt(b"passphrase", &bad_cipher).expect_err("bad cipher must fail");
    assert!(err.to_string().contains("cipher"), "{err}");
}
