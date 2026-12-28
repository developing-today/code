//! Defensive offline-replay verification tests for `id_core::graph::journal_batch`.
//!
//! Covers rejection of all 8 `EIGHT_TORSION` weak Ed25519 keys, mixed-order
//! torsion-contaminated keys, non-canonical signature scalars `s >= L`,
//! small-order `R` points, deterministic bisected first-failing-index reporting,
//! and chunk-size clamping parity (`IDEA-0558`, `#6487`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use curve25519_dalek::constants::{ED25519_BASEPOINT_POINT, EIGHT_TORSION};
use ed25519_dalek::{Signer as _, SigningKey};

use id_core::graph::journal::JournalError;
use id_core::graph::journal_batch::{
    BatchVerifyFailure, BatchVerifyFailureKind, Ed25519BatchItem, validate_ed25519_public_key,
    verify_ed25519_batch, verify_ed25519_batch_with_chunk_size,
};

fn key_from_seed(seed: u8) -> SigningKey {
    let mut bytes = [0u8; 32];
    bytes[0] = seed.wrapping_mul(31).wrapping_add(7);
    bytes[1] = seed;
    bytes[31] = seed ^ 0x3C;
    SigningKey::from_bytes(&bytes)
}

#[test]
fn offline_replay_rejects_all_eight_torsion_small_order_keys() {
    for torsion_point in EIGHT_TORSION {
        let pk_bytes = torsion_point.compress().to_bytes();
        let err = validate_ed25519_public_key(&pk_bytes, "witness").unwrap_err();
        assert!(matches!(err, JournalError::WeakKey { field: "witness" }));
    }
}

#[test]
fn offline_replay_rejects_mixed_order_basepoint_plus_torsion_keys() {
    // Skip index 0 (identity); indices 1..8 add non-trivial small-order torsion.
    for torsion_point in &EIGHT_TORSION[1..] {
        let mixed = ED25519_BASEPOINT_POINT + torsion_point;
        let pk_bytes = mixed.compress().to_bytes();
        let err = validate_ed25519_public_key(&pk_bytes, "mixed_key").unwrap_err();
        assert!(matches!(err, JournalError::WeakKey { field: "mixed_key" }));
    }
}

#[test]
fn offline_replay_rejects_non_canonical_scalar_s_in_batch() {
    let sk = key_from_seed(1);
    let pk = sk.verifying_key().to_bytes();
    let msg = b"offline-replay-non-canonical-s";
    let mut sig = sk.sign(msg).to_bytes();
    // Set the upper 32 bytes (s) to all 0xFF, which is strictly >= group order L.
    sig[32..64].fill(0xFF);

    let items = [Ed25519BatchItem {
        message: msg,
        signature: &sig,
        public_key: &pk,
    }];
    let err = verify_ed25519_batch(&items).unwrap_err();
    assert_eq!(
        err,
        BatchVerifyFailure {
            index: 0,
            kind: BatchVerifyFailureKind::BadSignature,
        }
    );
}

#[test]
fn offline_replay_rejects_small_order_r_point_in_signature() {
    let sk = key_from_seed(2);
    let pk = sk.verifying_key().to_bytes();
    let msg = b"offline-replay-small-order-r";
    let mut sig = sk.sign(msg).to_bytes();
    // Replace R (first 32 bytes) with the compressed identity point (order 1).
    let identity_r = EIGHT_TORSION[0].compress().to_bytes();
    sig[..32].copy_from_slice(&identity_r);

    let items = [Ed25519BatchItem {
        message: msg,
        signature: &sig,
        public_key: &pk,
    }];
    let err = verify_ed25519_batch(&items).unwrap_err();
    assert_eq!(
        err,
        BatchVerifyFailure {
            index: 0,
            kind: BatchVerifyFailureKind::BadSignature,
        }
    );
}

#[test]
fn offline_replay_bisection_reports_exact_first_failing_index_deterministically() {
    let keys: Vec<SigningKey> = (1u8..=8).map(key_from_seed).collect();
    let pks: Vec<[u8; 32]> = keys.iter().map(|k| k.verifying_key().to_bytes()).collect();
    let msgs: Vec<Vec<u8>> = (0..8)
        .map(|i| format!("entry-seq-{i}").into_bytes())
        .collect();
    let mut sigs: Vec<[u8; 64]> = keys
        .iter()
        .zip(msgs.iter())
        .map(|(k, m)| k.sign(m).to_bytes())
        .collect();

    // Corrupt items 3 and 6: bisection must deterministically report index 3 (first failure).
    sigs[3][0] ^= 0x01;
    sigs[6][0] ^= 0x02;

    let items: Vec<Ed25519BatchItem<'_>> = (0..8)
        .map(|i| Ed25519BatchItem {
            message: &msgs[i],
            signature: &sigs[i],
            public_key: &pks[i],
        })
        .collect();

    let err_default = verify_ed25519_batch(&items).unwrap_err();
    let err_chunked = verify_ed25519_batch_with_chunk_size(&items, 3).unwrap_err();
    assert_eq!(
        err_default,
        BatchVerifyFailure {
            index: 3,
            kind: BatchVerifyFailureKind::BadSignature,
        }
    );
    assert_eq!(err_chunked, err_default);
}

#[test]
fn offline_replay_valid_batch_passes_across_chunk_size_clamping() {
    let keys: Vec<SigningKey> = (10u8..=19).map(key_from_seed).collect();
    let pks: Vec<[u8; 32]> = keys.iter().map(|k| k.verifying_key().to_bytes()).collect();
    let msgs: Vec<Vec<u8>> = (0..10)
        .map(|i| format!("valid-msg-{i}").into_bytes())
        .collect();
    let sigs: Vec<[u8; 64]> = keys
        .iter()
        .zip(msgs.iter())
        .map(|(k, m)| k.sign(m).to_bytes())
        .collect();

    let items: Vec<Ed25519BatchItem<'_>> = (0..10)
        .map(|i| Ed25519BatchItem {
            message: &msgs[i],
            signature: &sigs[i],
            public_key: &pks[i],
        })
        .collect();

    assert!(verify_ed25519_batch(&[]).is_ok());
    assert!(verify_ed25519_batch(&items).is_ok());
    // Out-of-range chunk sizes (0 and 10_000) clamp safely to [1, 256].
    assert!(verify_ed25519_batch_with_chunk_size(&items, 0).is_ok());
    assert!(verify_ed25519_batch_with_chunk_size(&items, 10_000).is_ok());
}
