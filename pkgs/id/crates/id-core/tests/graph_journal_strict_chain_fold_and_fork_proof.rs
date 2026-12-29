#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::content_id::raw_content_id;
use id_core::graph::journal::{
    CheckpointTrustPolicy, JournalCheckpointPolicy, JournalEntry, JournalError, JournalForkProof,
    JournalGenesis, JournalMode, JournalPayload, JournalScope, JournalStatus, VerificationMode,
    WriterSetSpec, advance_chain_acc, fold_strict_chain, genesis_chain_acc,
};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};

#[test]
fn strict_chain_folds_cleanly_ignores_unauthorized_and_freezes_on_equivocation() {
    let writer = SigningKey::from_bytes(&[51u8; 32]);
    let rogue = SigningKey::from_bytes(&[52u8; 32]);
    let witness = SigningKey::from_bytes(&[53u8; 32]);
    let graph = LogicalGraphId::new([5u8; 32]);

    let genesis = JournalGenesis {
        scope: JournalScope::Session {
            session_id: "strict".to_owned(),
        },
        mode: JournalMode::StrictChain,
        app_module_hash: raw_content_id(b"mod"),
        initial_writer_set: WriterSetSpec {
            epoch: 0,
            writers: std::iter::once(writer.verifying_key().to_bytes()).collect(),
        },
        checkpoint_policy: JournalCheckpointPolicy {
            max_entries: 8,
            quorum_m: 1,
            witness_keys: std::iter::once(witness.verifying_key().to_bytes()).collect(),
        },
    }
    .sign(graph, "ctx", "writer", &writer)
    .unwrap();

    // Empty journal
    let empty = fold_strict_chain(
        &genesis,
        &[],
        None,
        None,
        None,
        CheckpointTrustPolicy::FullChainOnly,
    )
    .unwrap();
    assert_eq!(empty.status, JournalStatus::Empty);

    let e1 = JournalEntry {
        journal_id: genesis.id,
        seq: 1,
        prev: vec![genesis.id],
        skip_prev: None,
        writer_set_epoch: 0,
        payload: JournalPayload::InlineCbor(encode_canonical(&Value::UInt(1)).unwrap()),
    }
    .sign(graph, "ctx", "writer", &writer)
    .unwrap();

    let rogue_e1 = JournalEntry {
        journal_id: genesis.id,
        seq: 1,
        prev: vec![genesis.id],
        skip_prev: None,
        writer_set_epoch: 0,
        payload: JournalPayload::InlineCbor(encode_canonical(&Value::UInt(99)).unwrap()),
    }
    .sign(graph, "ctx", "rogue", &rogue)
    .unwrap();

    let clean = fold_strict_chain(
        &genesis,
        &[e1.clone(), rogue_e1],
        None,
        None,
        None,
        CheckpointTrustPolicy::FullChainOnly,
    )
    .unwrap();
    assert_eq!(clean.ignored_unauthorized, 1);
    assert_eq!(clean.applied_entries.len(), 1);
    let expected_acc = advance_chain_acc(&genesis_chain_acc(&genesis.id), &e1.id);
    assert_eq!(
        clean.status,
        JournalStatus::Clean {
            head_seq: 1,
            heads: vec![e1.id],
            chain_acc_hash: expected_acc,
            verified_mode: VerificationMode::FullChainVerified,
        }
    );

    // Unknown latest_id returns LatestIdNotFound.
    let missing_id = EnvelopeId::from_content_id(raw_content_id(b"missing"));
    assert!(matches!(
        fold_strict_chain(
            &genesis,
            &[e1.clone()],
            Some(&missing_id),
            None,
            None,
            CheckpointTrustPolicy::FullChainOnly,
        ),
        Err(JournalError::LatestIdNotFound(id)) if id == missing_id
    ));

    // Authorized equivocation at seq 2 freezes cleanly at e1.id.
    let e2a = JournalEntry {
        journal_id: genesis.id,
        seq: 2,
        prev: vec![e1.id],
        skip_prev: None,
        writer_set_epoch: 0,
        payload: JournalPayload::InlineCbor(
            encode_canonical(&Value::Text("a".to_owned())).unwrap(),
        ),
    }
    .sign(graph, "ctx", "writer", &writer)
    .unwrap();
    let e2b = JournalEntry {
        journal_id: genesis.id,
        seq: 2,
        prev: vec![e1.id],
        skip_prev: None,
        writer_set_epoch: 0,
        payload: JournalPayload::InlineCbor(
            encode_canonical(&Value::Text("b".to_owned())).unwrap(),
        ),
    }
    .sign(graph, "ctx", "writer", &writer)
    .unwrap();

    let forked = fold_strict_chain(
        &genesis,
        &[e1.clone(), e2a.clone(), e2b.clone()],
        None,
        None,
        None,
        CheckpointTrustPolicy::FullChainOnly,
    )
    .unwrap();
    let expected_proof = JournalForkProof::canonical(
        genesis.id,
        writer.verifying_key().to_bytes(),
        2,
        e2a.id,
        e2b.id,
    );
    assert_eq!(
        forked.status,
        JournalStatus::Forked {
            fork_seq: 2,
            fork_point: e1.id,
            proof: expected_proof,
        }
    );
    assert_eq!(forked.applied_entries.len(), 1);
}
