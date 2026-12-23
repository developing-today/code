//! Integration oracle verifying that `key_envelope::decrypt` rejects
//! `iterations` outside 2..=10 and `lanes` outside 1..=4 before KDF work.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::key_envelope::decrypt;

fn stub_with_params(iterations: u32, lanes: u32) -> [u8; 108] {
    let mut buf = [0_u8; 108];
    buf[..5].copy_from_slice(b"IDKEY");
    buf[5] = 1;
    buf[6] = 1;
    buf[7] = 1;
    buf[8..12].copy_from_slice(&19_456_u32.to_le_bytes());
    buf[12..16].copy_from_slice(&iterations.to_le_bytes());
    buf[16..20].copy_from_slice(&lanes.to_le_bytes());
    buf
}

#[test]
fn decrypt_rejects_out_of_range_iterations_and_lanes() {
    for (iters, lanes) in [(1, 1), (11, 1), (2, 0), (2, 5)] {
        let buf = stub_with_params(iters, lanes);
        assert!(
            decrypt(b"passphrase", &buf).is_err(),
            "iterations={iters}, lanes={lanes} must fail"
        );
    }
}
