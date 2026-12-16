#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::{Signer as _, SigningKey};
use id_core::graph::journal_batch::{
    BatchVerifyFailure, BatchVerifyFailureKind, Ed25519BatchItem,
    verify_ed25519_batch_with_chunk_size,
};

#[test]
fn verify_ed25519_batch_pinpoints_exact_first_failing_index_and_kind() {
    let keys: Vec<SigningKey> = (0u8..5)
        .map(|i| SigningKey::from_bytes(&[i.wrapping_add(100); 32]))
        .collect();
    let pks: Vec<[u8; 32]> = keys.iter().map(|k| k.verifying_key().to_bytes()).collect();
    let msgs: Vec<Vec<u8>> = (0..5).map(|i| format!("msg-{i}").into_bytes()).collect();
    let sigs: Vec<[u8; 64]> = keys
        .iter()
        .zip(msgs.iter())
        .map(|(k, m)| k.sign(m).to_bytes())
        .collect();

    // Tampered signature at index 3 (in second chunk when chunk_size = 2)
    let mut bad_sig = sigs[3];
    bad_sig[0] ^= 0x01;
    let mut items: Vec<Ed25519BatchItem<'_>> = (0..5)
        .map(|i| Ed25519BatchItem {
            message: &msgs[i],
            signature: &sigs[i],
            public_key: &pks[i],
        })
        .collect();
    items[3].signature = &bad_sig;

    assert_eq!(
        verify_ed25519_batch_with_chunk_size(&items, 2),
        Err(BatchVerifyFailure {
            index: 3,
            kind: BatchVerifyFailureKind::BadSignature,
        })
    );

    // Weak key at index 2 precedes bad signature at index 3.
    let mut weak_pk = [0u8; 32];
    weak_pk[0] = 1;
    items[2].public_key = &weak_pk;
    assert_eq!(
        verify_ed25519_batch_with_chunk_size(&items, 2),
        Err(BatchVerifyFailure {
            index: 2,
            kind: BatchVerifyFailureKind::WeakKey,
        })
    );

    // Invalid key bytes at index 1 precede weak key at index 2.
    let bad_pk = [0xFFu8; 32];
    items[1].public_key = &bad_pk;
    assert_eq!(
        verify_ed25519_batch_with_chunk_size(&items, 2),
        Err(BatchVerifyFailure {
            index: 1,
            kind: BatchVerifyFailureKind::BadKey,
        })
    );
}
