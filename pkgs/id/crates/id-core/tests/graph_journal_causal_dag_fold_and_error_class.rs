#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::content_id::raw_content_id;
use id_core::graph::journal::{
    CheckpointTrustPolicy, JournalCheckpointPolicy, JournalEntry, JournalError, JournalGenesis,
    JournalMode, JournalPayload, JournalScope, JournalStatus, WriterSetSpec, fold_causal_dag,
    fold_strict_chain,
};
use id_core::signed_envelope::LogicalGraphId;

#[test]
fn causal_dag_admits_concurrent_writers_and_freezes_same_author_equivocation() {
    let w1 = SigningKey::from_bytes(&[71u8; 32]);
    let w2 = SigningKey::from_bytes(&[72u8; 32]);
    let witness = SigningKey::from_bytes(&[73u8; 32]);
    let graph = LogicalGraphId::new([7u8; 32]);

    let genesis = JournalGenesis {
        scope: JournalScope::WorldRun {
            world_id: "w".to_owned(),
            run_id: "r".to_owned(),
        },
        mode: JournalMode::CausalDag,
        app_module_hash: raw_content_id(b"mod"),
        initial_writer_set: WriterSetSpec {
            epoch: 0,
            writers: [w1.verifying_key().to_bytes(), w2.verifying_key().to_bytes()]
                .into_iter()
                .collect(),
        },
        checkpoint_policy: JournalCheckpointPolicy {
            max_entries: 16,
            quorum_m: 1,
            witness_keys: std::iter::once(witness.verifying_key().to_bytes()).collect(),
        },
    }
    .sign(graph, "ctx", "w1", &w1)
    .unwrap();

    // Calling fold_strict_chain on a CausalDag genesis returns ModeMismatch.
    assert!(matches!(
        fold_strict_chain(
            &genesis,
            &[],
            None,
            None,
            None,
            CheckpointTrustPolicy::FullChainOnly,
        ),
        Err(JournalError::ModeMismatch)
    ));

    let a1 = JournalEntry {
        journal_id: genesis.id,
        seq: 1,
        prev: vec![genesis.id],
        skip_prev: None,
        writer_set_epoch: 0,
        payload: JournalPayload::InlineCbor(
            encode_canonical(&Value::Text("a1".to_owned())).unwrap(),
        ),
    }
    .sign(graph, "ctx", "w1", &w1)
    .unwrap();

    let b1 = JournalEntry {
        journal_id: genesis.id,
        seq: 1,
        prev: vec![genesis.id],
        skip_prev: None,
        writer_set_epoch: 0,
        payload: JournalPayload::InlineCbor(
            encode_canonical(&Value::Text("b1".to_owned())).unwrap(),
        ),
    }
    .sign(graph, "ctx", "w2", &w2)
    .unwrap();

    let res = fold_causal_dag(&genesis, &[a1.clone(), b1.clone()], None, None).unwrap();
    assert_eq!(res.applied_entries.len(), 2);
    match res.status {
        JournalStatus::Clean { heads, .. } => {
            assert_eq!(heads.len(), 2);
            assert!(heads.contains(&a1.id));
            assert!(heads.contains(&b1.id));
        }
        other => panic!("expected Clean status, got {other:?}"),
    }

    // Same author w1 equivocating at seq 1 freezes cleanly.
    let a1_dup = JournalEntry {
        journal_id: genesis.id,
        seq: 1,
        prev: vec![genesis.id],
        skip_prev: None,
        writer_set_epoch: 0,
        payload: JournalPayload::InlineCbor(
            encode_canonical(&Value::Text("a1-fork".to_owned())).unwrap(),
        ),
    }
    .sign(graph, "ctx", "w1", &w1)
    .unwrap();

    let forked = fold_causal_dag(&genesis, &[a1, a1_dup, b1], None, None).unwrap();
    assert!(matches!(
        forked.status,
        JournalStatus::Forked { fork_seq: 1, .. }
    ));

    assert_eq!(JournalError::ModeMismatch.class(), "mode_mismatch");
    assert_eq!(
        JournalError::UnauthorizedSigner.class(),
        "unauthorized_signer"
    );
    assert_eq!(JournalError::WeakKey { field: "k" }.class(), "weak_key");
    assert_eq!(JournalError::DuplicateWitness.class(), "bad_witness");
}
