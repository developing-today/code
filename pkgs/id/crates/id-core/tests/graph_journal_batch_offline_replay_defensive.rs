//! Defensive offline-replay rejection integration tests for
//! `id_core::graph::journal_batch` (#20785).
//!
//! Covers all 8 `EIGHT_TORSION` small-order public keys, non-canonical `s >= L`
//! scalar and small-order `R` point rejection, chunk-size-independent first-
//! failing-index determinism, and checkpoint witness batch quorum enforcement.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use curve25519_dalek::constants::EIGHT_TORSION;
use ed25519_dalek::{Signer as _, SigningKey};
use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::graph::journal::{
    JournalCheckpoint, JournalCheckpointPolicy, JournalEntry, JournalError, JournalGenesis,
    JournalMode, JournalPayload, JournalScope, WitnessAttestation, WriterSetSpec,
    advance_chain_acc, genesis_chain_acc,
};
use id_core::graph::journal_batch::{
    BatchVerifyFailure, BatchVerifyFailureKind, Ed25519BatchItem, validate_ed25519_public_key,
    verify_checkpoint_attestations_batch, verify_ed25519_batch,
    verify_ed25519_batch_with_chunk_size,
};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::LogicalGraphId;

fn key_from_seed(seed: u8) -> SigningKey {
    let mut bytes = [0u8; 32];
    bytes[0] = seed.wrapping_mul(53).wrapping_add(7);
    bytes[1] = seed;
    bytes[31] = seed ^ 0x69;
    SigningKey::from_bytes(&bytes)
}

#[test]
fn all_eight_torsion_public_keys_fail_closed_as_weak_key() {
    let zero_sig = [0u8; 64];
    let msg = b"journal-batch-weak-key-test";

    for torsion_point in EIGHT_TORSION {
        let pk_bytes = torsion_point.compress().to_bytes();
        assert!(matches!(
            validate_ed25519_public_key(&pk_bytes, "body.key"),
            Err(JournalError::WeakKey { field: "body.key" })
        ));

        let items = [Ed25519BatchItem {
            message: msg.as_slice(),
            signature: &zero_sig,
            public_key: &pk_bytes,
        }];
        assert_eq!(
            verify_ed25519_batch(&items),
            Err(BatchVerifyFailure {
                index: 0,
                kind: BatchVerifyFailureKind::WeakKey,
            })
        );
    }
}

#[test]
fn non_canonical_scalar_and_small_order_r_fail_at_exact_index() {
    let sk = key_from_seed(3);
    let pk = sk.verifying_key().to_bytes();
    let msg = b"canonical-sig-check";
    let valid_sig = sk.sign(msg).to_bytes();

    // Non-canonical scalar s >= L at index 1.
    let mut bad_s = valid_sig;
    bad_s[32..64].fill(0xFF);
    let items_bad_s = [
        Ed25519BatchItem {
            message: msg.as_slice(),
            signature: &valid_sig,
            public_key: &pk,
        },
        Ed25519BatchItem {
            message: msg.as_slice(),
            signature: &bad_s,
            public_key: &pk,
        },
    ];
    assert_eq!(
        verify_ed25519_batch(&items_bad_s),
        Err(BatchVerifyFailure {
            index: 1,
            kind: BatchVerifyFailureKind::BadSignature,
        })
    );

    // Small-order R component (identity point EIGHT_TORSION[0]) at index 1.
    let mut bad_r = valid_sig;
    bad_r[..32].copy_from_slice(&EIGHT_TORSION[0].compress().to_bytes());
    let items_bad_r = [
        Ed25519BatchItem {
            message: msg.as_slice(),
            signature: &valid_sig,
            public_key: &pk,
        },
        Ed25519BatchItem {
            message: msg.as_slice(),
            signature: &bad_r,
            public_key: &pk,
        },
    ];
    assert_eq!(
        verify_ed25519_batch(&items_bad_r),
        Err(BatchVerifyFailure {
            index: 1,
            kind: BatchVerifyFailureKind::BadSignature,
        })
    );
}

#[test]
fn multi_failure_batch_reports_exact_lowest_failing_index_across_all_chunk_sizes() {
    let sk = key_from_seed(9);
    let pk = sk.verifying_key().to_bytes();
    let messages: Vec<Vec<u8>> = (0u8..8).map(|i| vec![b'm', i]).collect();
    let mut sigs: Vec<[u8; 64]> = messages.iter().map(|m| sk.sign(m).to_bytes()).collect();

    // Corrupt messages at indices 2 and 5 (signatures remain structurally valid
    // canonical Ed25519 signatures over different messages, exercising bisection).
    sigs[2] = sk.sign(b"wrong-message-2").to_bytes();
    sigs[5] = sk.sign(b"wrong-message-5").to_bytes();

    let items: Vec<Ed25519BatchItem<'_>> = messages
        .iter()
        .zip(sigs.iter())
        .map(|(m, s)| Ed25519BatchItem {
            message: m.as_slice(),
            signature: s,
            public_key: &pk,
        })
        .collect();

    // Across clamped chunk sizes (0 -> 1, 512 -> 256) and intermediate splits,
    // the exact first failing index must always be 2.
    for chunk_size in [0usize, 1, 2, 3, 4, 8, 128, 512] {
        assert_eq!(
            verify_ed25519_batch_with_chunk_size(&items, chunk_size),
            Err(BatchVerifyFailure {
                index: 2,
                kind: BatchVerifyFailureKind::BadSignature,
            })
        );
    }
}

#[test]
fn checkpoint_attestations_batch_rejects_unauthorized_duplicate_quorum_and_forged_sigs() {
    let writer = key_from_seed(40);
    let w1 = key_from_seed(41);
    let w2 = key_from_seed(42);
    let outsider = key_from_seed(43);

    let mut writers = BTreeSet::new();
    writers.insert(writer.verifying_key().to_bytes());
    let policy = JournalCheckpointPolicy {
        max_entries: 10,
        quorum_m: 2,
        witness_keys: [w1.verifying_key().to_bytes(), w2.verifying_key().to_bytes()]
            .into_iter()
            .collect(),
    };
    let genesis = JournalGenesis {
        scope: JournalScope::Session {
            session_id: "batch-cp-defensive".to_owned(),
        },
        mode: JournalMode::StrictChain,
        app_module_hash: ContentId::new(HashProfile::RawBlake3_256, [0x33; 32]),
        initial_writer_set: WriterSetSpec { epoch: 0, writers },
        checkpoint_policy: policy,
    }
    .sign(LogicalGraphId::new([1u8; 32]), "test/genesis", "w", &writer)
    .unwrap();

    let payload = encode_canonical(&Value::UInt(1)).unwrap();
    let entry = JournalEntry {
        journal_id: genesis.id,
        seq: 1,
        prev: vec![genesis.id],
        skip_prev: None,
        writer_set_epoch: 0,
        payload: JournalPayload::InlineCbor(payload),
    }
    .sign(LogicalGraphId::new([1u8; 32]), "test/entry", "w", &writer)
    .unwrap();
    let acc = advance_chain_acc(&genesis_chain_acc(&genesis.id), &entry.id);

    let build_cp = |witnesses: &[(&SigningKey, &[u8])]| {
        let mut cp = JournalCheckpoint {
            journal_id: genesis.id,
            checkpoint_seq: 1,
            entry_id: entry.id,
            prev_checkpoint_id: None,
            chain_acc_hash: acc,
            state_snapshot: None,
            witness_sigs: Vec::new(),
        };
        let digest = cp.attestation_digest();
        cp.witness_sigs = witnesses
            .iter()
            .map(|(k, custom_msg)| {
                if custom_msg.is_empty() {
                    // Public attestation constructor: builds the (now
                    // crate-private) witness preimage internally.
                    WitnessAttestation::sign(k, &digest)
                } else {
                    WitnessAttestation {
                        key: k.verifying_key().to_bytes(),
                        signature: k.sign(custom_msg).to_bytes(),
                    }
                }
            })
            .collect();
        // Return the `sign` result instead of unwrapping it here:
        // `JournalCheckpoint::sign` validates the witness set (via
        // `payload_bytes` -> `validate`), so the duplicate-witness
        // scenario below is rejected with `DuplicateWitness` at sign
        // time and can no longer be constructed as an opened
        // checkpoint for batch-verify-time rejection. Callers that
        // expect a valid checkpoint unwrap at the call site.
        cp.sign(LogicalGraphId::new([1u8; 32]), "test/cp", "w", &writer)
    };

    // Valid 2-of-2 quorum passes.
    let valid_cp = build_cp(&[(&w1, b""), (&w2, b"")]).unwrap();
    assert!(
        verify_checkpoint_attestations_batch(std::slice::from_ref(&valid_cp), &genesis).is_ok()
    );

    // 1-of-2 fails closed with InsufficientQuorum.
    let under_quorum = build_cp(&[(&w1, b"")]).unwrap();
    assert!(matches!(
        verify_checkpoint_attestations_batch(std::slice::from_ref(&under_quorum), &genesis),
        Err(JournalError::InsufficientQuorum {
            required: 2,
            verified: 1
        })
    ));

    // Duplicate witness key fails closed with DuplicateWitness.
    // As noted above, this rejection now happens at checkpoint sign
    // time (`validate` rejects a repeated witness key before an
    // opened checkpoint can exist), which is the same fail-closed
    // `DuplicateWitness` outcome the batch verifier would report.
    assert!(matches!(
        build_cp(&[(&w1, b""), (&w1, b"")]),
        Err(JournalError::DuplicateWitness)
    ));

    // Unauthorized witness key fails closed with BadWitnessKey.
    let unauth_cp = build_cp(&[(&w1, b""), (&outsider, b"")]).unwrap();
    assert!(matches!(
        verify_checkpoint_attestations_batch(std::slice::from_ref(&unauth_cp), &genesis),
        Err(JournalError::BadWitnessKey)
    ));

    // Forged signature over wrong message fails closed with BadWitnessSignature.
    let forged_cp = build_cp(&[(&w1, b""), (&w2, b"wrong-digest")]).unwrap();
    assert!(matches!(
        verify_checkpoint_attestations_batch(std::slice::from_ref(&forged_cp), &genesis),
        Err(JournalError::BadWitnessSignature)
    ));
}
