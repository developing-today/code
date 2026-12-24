#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::key_envelope::decrypt;

fn synthetic_header_envelope() -> Vec<u8> {
    let mut env = vec![0u8; 108];
    env[..5].copy_from_slice(b"IDKEY");
    env[5] = 1; // version
    env[6] = 1; // argon2id
    env[7] = 1; // xchacha20poly1305
    env[8..12].copy_from_slice(&19_456u32.to_le_bytes());
    env[12..16].copy_from_slice(&2u32.to_le_bytes());
    env[16..20].copy_from_slice(&1u32.to_le_bytes());
    env
}

#[test]
fn invalid_magic_version_kdf_or_cipher_bytes_are_rejected_immediately() {
    let mut bad_magic = synthetic_header_envelope();
    bad_magic[0] = b'X';
    assert!(
        decrypt(b"passphrase", &bad_magic)
            .unwrap_err()
            .to_string()
            .contains("magic")
    );

    let mut bad_ver = synthetic_header_envelope();
    bad_ver[5] = 2;
    assert!(
        decrypt(b"passphrase", &bad_ver)
            .unwrap_err()
            .to_string()
            .contains("version")
    );

    let mut bad_kdf = synthetic_header_envelope();
    bad_kdf[6] = 2;
    assert!(
        decrypt(b"passphrase", &bad_kdf)
            .unwrap_err()
            .to_string()
            .contains("KDF")
    );

    let mut bad_cipher = synthetic_header_envelope();
    bad_cipher[7] = 2;
    assert!(
        decrypt(b"passphrase", &bad_cipher)
            .unwrap_err()
            .to_string()
            .contains("cipher")
    );
}
