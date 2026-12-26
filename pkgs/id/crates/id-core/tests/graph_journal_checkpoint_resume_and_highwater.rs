#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::content_id::raw_content_id;
use id_core::graph::journal::{
    CheckpointTrustPolicy, JournalCheckpoint, JournalCheckpointPolicy, JournalEntry, JournalError,
    JournalGenesis, JournalHighWater, JournalMode, JournalPayload, JournalScope, JournalStatus,
    VerificationMode, WitnessAttestation, WriterSetSpec, advance_chain_acc, fold_strict_chain,
    genesis_chain_acc,
};
use id_core::signed_envelope::LogicalGraphId;

#[test]
fn highwater_roundtrips_and_defeats_rollback_while_trusted_quorum_resumes_tail() {
    let writer = SigningKey::from_bytes(&[61u8; 32]);
    let witness = SigningKey::from_bytes(&[62u8; 32]);
    let graph = LogicalGraphId::new([6u8; 32]);

    let genesis = JournalGenesis {
        scope: JournalScope::Session {
            session_id: "resume".to_owned(),
        },
        mode: JournalMode::StrictChain,
        app_module_hash: raw_content_id(b"mod"),
        initial_writer_set: WriterSetSpec {
            epoch: 0,
            writers: std::iter::once(writer.verifying_key().to_bytes()).collect(),
        },
        checkpoint_policy: JournalCheckpointPolicy {
            max_entries: 1,
            quorum_m: 1,
            witness_keys: std::iter::once(witness.verifying_key().to_bytes()).collect(),
        },
    }
    .sign(graph, "ctx", "writer", &writer)
    .unwrap();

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

    let e2 = JournalEntry {
        journal_id: genesis.id,
        seq: 2,
        prev: vec![e1.id],
        skip_prev: None,
        writer_set_epoch: 0,
        payload: JournalPayload::InlineCbor(encode_canonical(&Value::UInt(2)).unwrap()),
    }
    .sign(graph, "ctx", "writer", &writer)
    .unwrap();

    let acc1 = advance_chain_acc(&genesis_chain_acc(&genesis.id), &e1.id);
    let acc2 = advance_chain_acc(&acc1, &e2.id);

    let hw = JournalHighWater {
        seq: 2,
        entry_id: e2.id,
        chain_acc_hash: acc2,
    };
    let hw_bytes = hw.to_cbor_bytes().unwrap();
    assert_eq!(JournalHighWater::from_cbor_bytes(&hw_bytes).unwrap(), hw);

    // Presenting only e1 when local high-water is pinned at seq 2 triggers RollbackDetected.
    assert!(matches!(
        fold_strict_chain(
            &genesis,
            &[e1.clone()],
            None,
            None,
            Some(&hw),
            CheckpointTrustPolicy::FullChainOnly,
        ),
        Err(JournalError::RollbackDetected { pinned_seq: 2, .. })
    ));

    // TrustedQuorum checkpoint at e1 allows resuming with only tail entry e2.
    let mut cp1 = JournalCheckpoint {
        journal_id: genesis.id,
        checkpoint_seq: 1,
        entry_id: e1.id,
        prev_checkpoint_id: None,
        chain_acc_hash: acc1,
        state_snapshot: None,
        witness_sigs: Vec::new(),
    };
    let digest = cp1.attestation_digest();
    cp1.witness_sigs
        .push(WitnessAttestation::sign(&witness, &digest));
    let opened_cp1 = cp1.sign(graph, "ctx", "writer", &writer).unwrap();

    let resumed = fold_strict_chain(
        &genesis,
        &[e2.clone()],
        None,
        Some(&opened_cp1),
        Some(&hw),
        CheckpointTrustPolicy::TrustedQuorum,
    )
    .unwrap();
    assert_eq!(resumed.applied_entries.len(), 1);
    assert_eq!(resumed.applied_entries[0].id, e2.id);
    assert_eq!(
        resumed.status,
        JournalStatus::Clean {
            head_seq: 2,
            heads: vec![e2.id],
            chain_acc_hash: acc2,
            verified_mode: VerificationMode::CheckpointTrusted {
                checkpoint_id: opened_cp1.id,
                checkpoint_seq: 1,
            },
        }
    );
}
