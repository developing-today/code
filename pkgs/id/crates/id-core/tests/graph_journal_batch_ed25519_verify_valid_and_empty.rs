#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::{Signer as _, SigningKey};
use id_core::graph::journal_batch::{
    Ed25519BatchItem, verify_ed25519_batch, verify_ed25519_batch_with_chunk_size,
};

#[test]
fn verify_ed25519_batch_accepts_empty_single_and_chunked_valid_batches() {
    assert!(verify_ed25519_batch(&[]).is_ok());
    assert!(verify_ed25519_batch_with_chunk_size(&[], 0).is_ok());

    let keys: Vec<SigningKey> = (0u8..7)
        .map(|i| SigningKey::from_bytes(&[i.wrapping_add(90); 32]))
        .collect();
    let pks: Vec<[u8; 32]> = keys.iter().map(|k| k.verifying_key().to_bytes()).collect();
    let msgs: Vec<Vec<u8>> = (0..7)
        .map(|i| format!("journal-msg-{i}").into_bytes())
        .collect();
    let sigs: Vec<[u8; 64]> = keys
        .iter()
        .zip(msgs.iter())
        .map(|(k, m)| k.sign(m).to_bytes())
        .collect();

    let items: Vec<Ed25519BatchItem<'_>> = (0..7)
        .map(|i| Ed25519BatchItem {
            message: &msgs[i],
            signature: &sigs[i],
            public_key: &pks[i],
        })
        .collect();

    assert!(verify_ed25519_batch(&items[..1]).is_ok());
    assert!(verify_ed25519_batch(&items).is_ok());
    assert!(verify_ed25519_batch_with_chunk_size(&items, 0).is_ok()); // clamped to 1
    assert!(verify_ed25519_batch_with_chunk_size(&items, 3).is_ok());
    assert!(verify_ed25519_batch_with_chunk_size(&items, 1024).is_ok()); // clamped to 256
}
