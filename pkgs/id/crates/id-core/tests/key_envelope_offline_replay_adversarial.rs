//! Defensive offline-replay adversarial verification tests for
//! `id_core::key_envelope` (Refs #30150).
//!
//! Exercises fixed-size envelope length/magic/version/KDF/cipher framing checks,
//! Argon2id resource floor and ceiling enforcement prior to KDF execution,
//! full-header AEAD associated-data authentication (salt, nonce, ciphertext,
//! Poly1305 tag bit-flip rejection), passphrase mismatch handling, and
//! randomized envelope uniqueness.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::key_envelope::{MIN_PASSPHRASE_BYTES, decrypt, encrypt};

const EXPECTED_ENVELOPE_LEN: usize = 5 + 3 + 12 + 16 + 24 + 32 + 16;
const PASSPHRASE: &[u8] = b"offline-replay-synthetic-passphrase";
const TEST_KEY: [u8; 32] = [0xA7; 32];

#[test]
fn offline_replay_key_envelope_rejects_bad_length_magic_version_kdf_and_cipher() {
    assert_eq!(MIN_PASSPHRASE_BYTES, 8);
    let env = encrypt(PASSPHRASE, &TEST_KEY).unwrap();
    assert_eq!(env.len(), EXPECTED_ENVELOPE_LEN);
    assert_eq!(decrypt(PASSPHRASE, &env).unwrap(), TEST_KEY);

    // Empty, truncated, and trailing-byte inputs fail closed.
    assert!(decrypt(PASSPHRASE, &[]).is_err());
    assert!(decrypt(PASSPHRASE, &env[..env.len() - 1]).is_err());
    let mut extended = env.clone();
    extended.push(0x00);
    assert!(decrypt(PASSPHRASE, &extended).is_err());

    // Mutated magic (bytes 0..5), version (byte 5), KDF (byte 6), and cipher (byte 7) fail closed.
    for offset in [0usize, 4, 5, 6, 7] {
        let mut mutated = env.clone();
        mutated[offset] ^= 0x01;
        assert!(
            decrypt(PASSPHRASE, &mutated).is_err(),
            "expected header mutation at offset {offset} to fail closed"
        );
    }
}

#[test]
fn offline_replay_key_envelope_enforces_argon2id_resource_floor_and_ceiling() {
    let base = encrypt(PASSPHRASE, &TEST_KEY).unwrap();

    // Memory KiB below floor (19_455) and above ceiling (262_145) fail before Argon2id runs.
    for bad_mem in [0u32, 19_455, 262_145, u32::MAX] {
        let mut env = base.clone();
        env[8..12].copy_from_slice(&bad_mem.to_le_bytes());
        assert!(
            decrypt(PASSPHRASE, &env).is_err(),
            "expected memory_kib={bad_mem} to fail closed"
        );
    }

    // Iterations below floor (1) and above ceiling (11) fail before Argon2id runs.
    for bad_iters in [0u32, 1, 11, u32::MAX] {
        let mut env = base.clone();
        env[12..16].copy_from_slice(&bad_iters.to_le_bytes());
        assert!(
            decrypt(PASSPHRASE, &env).is_err(),
            "expected iterations={bad_iters} to fail closed"
        );
    }

    // Lanes below floor (0) and above ceiling (5) fail before Argon2id runs.
    for bad_lanes in [0u32, 5, u32::MAX] {
        let mut env = base.clone();
        env[16..20].copy_from_slice(&bad_lanes.to_le_bytes());
        assert!(
            decrypt(PASSPHRASE, &env).is_err(),
            "expected lanes={bad_lanes} to fail closed"
        );
    }
}

#[test]
fn offline_replay_key_envelope_authenticates_aad_ciphertext_tag_and_uniqueness() {
    let env_a = encrypt(PASSPHRASE, &TEST_KEY).unwrap();
    let env_b = encrypt(PASSPHRASE, &TEST_KEY).unwrap();

    // Fresh random salt + nonce on every encryption prevents deterministic ciphertext replay.
    assert_ne!(env_a, env_b);
    assert_eq!(decrypt(PASSPHRASE, &env_a).unwrap(), TEST_KEY);
    assert_eq!(decrypt(PASSPHRASE, &env_b).unwrap(), TEST_KEY);

    // Wrong passphrase fails closed.
    assert!(decrypt(b"wrong-synthetic-passphrase", &env_a).is_err());

    // Single-bit flips in salt (20), nonce (36), ciphertext (60), and Poly1305 tag (92, 107) fail closed.
    for offset in [20usize, 35, 36, 59, 60, 91, 92, 107] {
        let mut tampered = env_a.clone();
        tampered[offset] ^= 0x80;
        assert!(
            decrypt(PASSPHRASE, &tampered).is_err(),
            "expected bit-flip at offset {offset} to fail closed"
        );
    }
}
