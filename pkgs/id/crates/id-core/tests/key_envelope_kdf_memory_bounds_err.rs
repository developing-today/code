//! Integration oracle verifying that `key_envelope::decrypt` rejects
//! `memory_kib` values below `19_456` KiB or above `262_144` KiB before KDF work.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::key_envelope::decrypt;

fn stub_with_memory(memory_kib: u32) -> [u8; 108] {
    let mut buf = [0_u8; 108];
    buf[..5].copy_from_slice(b"IDKEY");
    buf[5] = 1;
    buf[6] = 1;
    buf[7] = 1;
    buf[8..12].copy_from_slice(&memory_kib.to_le_bytes());
    buf[12..16].copy_from_slice(&2_u32.to_le_bytes());
    buf[16..20].copy_from_slice(&1_u32.to_le_bytes());
    buf
}

#[test]
fn decrypt_rejects_memory_below_floor_and_above_ceiling() {
    let low = stub_with_memory(19_455);
    assert!(decrypt(b"passphrase", &low).is_err());

    let high = stub_with_memory(262_145);
    assert!(decrypt(b"passphrase", &high).is_err());
}
