#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::key_envelope::decrypt;

fn envelope_with_kdf(mem: u32, iters: u32, lanes: u32) -> Vec<u8> {
    let mut env = vec![0u8; 108];
    env[..5].copy_from_slice(b"IDKEY");
    env[5..8].copy_from_slice(&[1, 1, 1]);
    env[8..12].copy_from_slice(&mem.to_le_bytes());
    env[12..16].copy_from_slice(&iters.to_le_bytes());
    env[16..20].copy_from_slice(&lanes.to_le_bytes());
    env
}

#[test]
fn out_of_range_kdf_parameters_are_rejected_before_running_argon2() {
    let bad_cases = [
        (19_455, 2, 1),   // memory below floor
        (262_145, 2, 1),  // memory above ceiling
        (19_456, 1, 1),   // iterations below floor
        (19_456, 11, 1),  // iterations above ceiling
        (19_456, 2, 0),   // lanes below floor
        (19_456, 2, 5),   // lanes above ceiling
    ];

    for (mem, iters, lanes) in bad_cases {
        let env = envelope_with_kdf(mem, iters, lanes);
        let err = decrypt(b"passphrase", &env).unwrap_err().to_string();
        assert!(
            err.contains("outside the supported range"),
            "unexpected error for ({mem}, {iters}, {lanes}): {err}"
        );
    }
}
