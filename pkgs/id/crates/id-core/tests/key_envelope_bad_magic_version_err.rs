//! Integration oracle verifying that `key_envelope::decrypt` rejects
//! envelopes with wrong magic bytes or an unsupported version byte.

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
fn decrypt_rejects_bad_magic_and_unsupported_version() {
    let mut bad_magic = valid_header_stub();
    bad_magic[0] = b'X';
    let err = decrypt(b"passphrase", &bad_magic).expect_err("bad magic must fail");
    assert!(err.to_string().contains("magic"), "{err}");

    let mut bad_ver = valid_header_stub();
    bad_ver[5] = 2;
    let err = decrypt(b"passphrase", &bad_ver).expect_err("bad version must fail");
    assert!(err.to_string().contains("version"), "{err}");
}
