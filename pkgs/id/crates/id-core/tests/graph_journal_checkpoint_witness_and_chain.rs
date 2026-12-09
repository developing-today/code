#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::content_id::raw_content_id;
use id_core::graph::journal::{
    JournalCheckpoint, JournalCheckpointPolicy, JournalError, JournalGenesis, JournalMode,
    JournalScope, WitnessAttestation, WriterSetSpec, advance_chain_acc, genesis_chain_acc,
    verify_checkpoint_attestations, verify_checkpoint_chain,
};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};

#[test]
fn checkpoint_witness_attestations_and_chain_verification() {
    let writer = SigningKey::from_bytes(&[41u8; 32]);
    let w1 = SigningKey::from_bytes(&[42u8; 32]);
    let w2 = SigningKey::from_bytes(&[43u8; 32]);
    let graph = LogicalGraphId::new([4u8; 32]);

    let genesis = JournalGenesis {
        scope: JournalScope::Session {
            session_id: "cp-test".to_owned(),
        },
        mode: JournalMode::StrictChain,
        app_module_hash: raw_content_id(b"mod"),
        initial_writer_set: WriterSetSpec {
            epoch: 0,
            writers: [writer.verifying_key().to_bytes()].into_iter().collect(),
        },
        checkpoint_policy: JournalCheckpointPolicy {
            max_entries: 4,
            quorum_m: 2,
            witness_keys: [
                w1.verifying_key().to_bytes(),
                w2.verifying_key().to_bytes(),
            ]
            .into_iter()
            .collect(),
        },
    }
    .sign(graph, "ctx", "writer", &writer)
    .unwrap();

    let e1_id = EnvelopeId::from_content_id(raw_content_id(b"e1"));
    let e2_id = EnvelopeId::from_content_id(raw_content_id(b"e2"));
    let acc1 = advance_chain_acc(&genesis_chain_acc(&genesis.id), &e1_id);
    let acc2 = advance_chain_acc(&acc1, &e2_id);

    let mut cp1 = JournalCheckpoint {
        journal_id: genesis.id,
        checkpoint_seq: 1,
        entry_id: e1_id,
        prev_checkpoint_id: None,
        chain_acc_hash: acc1,
        state_snapshot: None,
        witness_sigs: Vec::new(),
    };
    let d1 = cp1.attestation_digest();
    let att1 = WitnessAttestation::sign(&w1, &d1);
    assert!(att1.verify(&d1).is_ok());

    // Only 1 witness fails quorum_m = 2.
    cp1.witness_sigs = vec![att1];
    let opened_insufficient = cp1.sign(graph, "ctx", "writer", &writer).unwrap();
    assert!(matches!(
        verify_checkpoint_attestations(&opened_insufficient, &genesis),
        Err(JournalError::InsufficientQuorum { required: 2, verified: 1 })
    ));

    // Adding second distinct witness passes.
    cp1.witness_sigs.push(WitnessAttestation::sign(&w2, &d1));
    let opened_cp1 = cp1.sign(graph, "ctx", "writer", &writer).unwrap();
    assert!(verify_checkpoint_attestations(&opened_cp1, &genesis).is_ok());

    let mut cp2 = JournalCheckpoint {
        journal_id: genesis.id,
        checkpoint_seq: 2,
        entry_id: e2_id,
        prev_checkpoint_id: Some(opened_cp1.id),
        chain_acc_hash: acc2,
        state_snapshot: None,
        witness_sigs: Vec::new(),
    };
    let d2 = cp2.attestation_digest();
    cp2.witness_sigs = vec![
        WitnessAttestation::sign(&w1, &d2),
        WitnessAttestation::sign(&w2, &d2),
    ];
    let opened_cp2 = cp2.sign(graph, "ctx", "writer", &writer).unwrap();

    assert!(verify_checkpoint_chain(&[opened_cp1.clone(), opened_cp2.clone()], &genesis).is_ok());
    // Passing cp2 without cp1 breaks prev_checkpoint_id chain.
    assert!(matches!(
        verify_checkpoint_chain(&[opened_cp2], &genesis),
        Err(JournalError::BrokenCheckpointChain(_))
    ));
}
