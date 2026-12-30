//! Defensive offline-replay verification guards for `id_core::graph::journal_batch`.
//!
//! Covers weak-key / small-order torsion pre-filtering (`validate_ed25519_public_key`),
//! non-canonical scalar `s >= L` rejection, small-order `R` rejection, deterministic
//! bisected first-failure index reporting across chunk boundaries, and chunk-size
//! clamping (`MIN_ED25519_BATCH_SIZE..=MAX_ED25519_BATCH_SIZE`).
//!
//! Refs #4404

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::{Signer as _, SigningKey};
use id_core::graph::journal::JournalError;
use id_core::graph::journal_batch::{
    BatchVerifyFailure, BatchVerifyFailureKind, DEFAULT_ED25519_BATCH_SIZE, Ed25519BatchItem,
    MAX_ED25519_BATCH_SIZE, MIN_ED25519_BATCH_SIZE, validate_ed25519_public_key,
    verify_ed25519_batch, verify_ed25519_batch_with_chunk_size,
};

fn signing_key(seed: u8) -> SigningKey {
    let mut bytes = [0u8; 32];
    bytes[0] = seed.wrapping_mul(37).wrapping_add(11);
    bytes[1] = seed;
    bytes[31] = seed ^ 0xA5;
    SigningKey::from_bytes(&bytes)
}

#[test]
fn empty_batch_and_chunk_size_clamping_succeed_for_valid_items() {
    assert_eq!(verify_ed25519_batch(&[]), Ok(()));
    assert_eq!(verify_ed25519_batch_with_chunk_size(&[], 0), Ok(()));
    assert_eq!(
        verify_ed25519_batch_with_chunk_size(&[], MAX_ED25519_BATCH_SIZE + 64),
        Ok(())
    );
    assert!(MIN_ED25519_BATCH_SIZE >= 1);
    assert!(DEFAULT_ED25519_BATCH_SIZE >= MIN_ED25519_BATCH_SIZE);
    assert!(DEFAULT_ED25519_BATCH_SIZE <= MAX_ED25519_BATCH_SIZE);

    let keys: Vec<SigningKey> = (1..=5).map(signing_key).collect();
    let msgs: Vec<Vec<u8>> = (1..=5)
        .map(|i| format!("offline-replay-entry-{i}").into_bytes())
        .collect();
    let pks: Vec<[u8; 32]> = keys.iter().map(|k| k.verifying_key().to_bytes()).collect();
    let sigs: Vec<[u8; 64]> = keys
        .iter()
        .zip(msgs.iter())
        .map(|(k, m)| k.sign(m).to_bytes())
        .collect();
    let items: Vec<Ed25519BatchItem<'_>> = (0..5)
        .map(|i| Ed25519BatchItem {
            message: &msgs[i],
            signature: &sigs[i],
            public_key: &pks[i],
        })
        .collect();

    assert_eq!(verify_ed25519_batch(&items), Ok(()));
    assert_eq!(verify_ed25519_batch_with_chunk_size(&items, 0), Ok(()));
    assert_eq!(verify_ed25519_batch_with_chunk_size(&items, 2), Ok(()));
    assert_eq!(
        verify_ed25519_batch_with_chunk_size(&items, MAX_ED25519_BATCH_SIZE + 512),
        Ok(())
    );
}

#[test]
fn weak_identity_public_key_is_rejected_before_batch_math() {
    // Compressed Ed25519 identity point (order 1): y = 1, sign = 0.
    let mut identity_pk = [0u8; 32];
    identity_pk[0] = 1;

    let err = validate_ed25519_public_key(&identity_pk, "writer_key")
        .expect_err("identity point must be rejected as weak key");
    assert!(matches!(
        err,
        JournalError::WeakKey {
            field: "writer_key"
        }
    ));

    let valid_key = signing_key(9);
    let valid_pk = valid_key.verifying_key().to_bytes();
    let valid_msg = b"valid-entry";
    let valid_sig = valid_key.sign(valid_msg).to_bytes();
    let dummy_sig = [0u8; 64];

    let items = [
        Ed25519BatchItem {
            message: valid_msg,
            signature: &valid_sig,
            public_key: &valid_pk,
        },
        Ed25519BatchItem {
            message: b"forged-under-weak-key",
            signature: &dummy_sig,
            public_key: &identity_pk,
        },
    ];

    assert_eq!(
        verify_ed25519_batch(&items),
        Err(BatchVerifyFailure {
            index: 1,
            kind: BatchVerifyFailureKind::WeakKey,
        })
    );
}

#[test]
fn non_canonical_s_and_small_order_r_fail_deterministically_at_first_bad_index() {
    let key = signing_key(17);
    let pk = key.verifying_key().to_bytes();
    let msg0 = b"entry-0";
    let msg1 = b"entry-1";
    let msg2 = b"entry-2";
    let sig0 = key.sign(msg0).to_bytes();
    let mut non_canonical_s_sig = key.sign(msg1).to_bytes();
    // Fill scalar `s` with 0xFF bytes (>= group order L) to force non-canonical rejection.
    non_canonical_s_sig[32..].fill(0xFF);

    let mut small_order_r_sig = key.sign(msg2).to_bytes();
    // Replace R with the compressed identity point (small-order torsion point).
    small_order_r_sig[..32].fill(0);
    small_order_r_sig[0] = 1;

    let items_non_canonical = [
        Ed25519BatchItem {
            message: msg0,
            signature: &sig0,
            public_key: &pk,
        },
        Ed25519BatchItem {
            message: msg1,
            signature: &non_canonical_s_sig,
            public_key: &pk,
        },
        Ed25519BatchItem {
            message: msg2,
            signature: &small_order_r_sig,
            public_key: &pk,
        },
    ];
    assert_eq!(
        verify_ed25519_batch(&items_non_canonical),
        Err(BatchVerifyFailure {
            index: 1,
            kind: BatchVerifyFailureKind::BadSignature,
        })
    );

    let items_small_r = [
        Ed25519BatchItem {
            message: msg0,
            signature: &sig0,
            public_key: &pk,
        },
        Ed25519BatchItem {
            message: msg2,
            signature: &small_order_r_sig,
            public_key: &pk,
        },
    ];
    assert_eq!(
        verify_ed25519_batch(&items_small_r),
        Err(BatchVerifyFailure {
            index: 1,
            kind: BatchVerifyFailureKind::BadSignature,
        })
    );
}

#[test]
fn tampered_message_reports_exact_first_failing_index_across_chunk_sizes() {
    let key = signing_key(42);
    let pk = key.verifying_key().to_bytes();
    let msgs: Vec<Vec<u8>> = (0..6)
        .map(|i| format!("chunked-replay-payload-{i}").into_bytes())
        .collect();
    let sigs: Vec<[u8; 64]> = msgs.iter().map(|m| key.sign(m).to_bytes()).collect();
    let tampered_msg_3 = b"chunked-replay-payload-3-TAMPERED".to_vec();
    let tampered_msg_5 = b"chunked-replay-payload-5-TAMPERED".to_vec();

    let items = [
        Ed25519BatchItem {
            message: &msgs[0],
            signature: &sigs[0],
            public_key: &pk,
        },
        Ed25519BatchItem {
            message: &msgs[1],
            signature: &sigs[1],
            public_key: &pk,
        },
        Ed25519BatchItem {
            message: &msgs[2],
            signature: &sigs[2],
            public_key: &pk,
        },
        Ed25519BatchItem {
            message: &tampered_msg_3,
            signature: &sigs[3],
            public_key: &pk,
        },
        Ed25519BatchItem {
            message: &msgs[4],
            signature: &sigs[4],
            public_key: &pk,
        },
        Ed25519BatchItem {
            message: &tampered_msg_5,
            signature: &sigs[5],
            public_key: &pk,
        },
    ];

    let expected = Err(BatchVerifyFailure {
        index: 3,
        kind: BatchVerifyFailureKind::BadSignature,
    });
    assert_eq!(verify_ed25519_batch(&items), expected);
    assert_eq!(verify_ed25519_batch_with_chunk_size(&items, 1), expected);
    assert_eq!(verify_ed25519_batch_with_chunk_size(&items, 2), expected);
    assert_eq!(verify_ed25519_batch_with_chunk_size(&items, 4), expected);
}
