#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::content_id::raw_content_id;
use id_core::graph::journal::{
    JournalCheckpoint, JournalCheckpointPolicy, JournalError, JournalGenesis, JournalMode,
    JournalScope, WitnessAttestation, WriterSetSpec, advance_chain_acc, genesis_chain_acc,
};
use id_core::graph::journal_batch::verify_checkpoint_attestations_batch;
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};

#[test]
fn verify_checkpoint_attestations_batch_enforces_journal_binding_and_witness_sigs() {
    let writer = SigningKey::from_bytes(&[141u8; 32]);
    let w1 = SigningKey::from_bytes(&[142u8; 32]);
    let graph = LogicalGraphId::new([14u8; 32]);

    let genesis = JournalGenesis {
        scope: JournalScope::Session {
            session_id: "att-batch".to_owned(),
        },
        mode: JournalMode::StrictChain,
        app_module_hash: raw_content_id(b"mod"),
        initial_writer_set: WriterSetSpec {
            epoch: 0,
            writers: std::iter::once(writer.verifying_key().to_bytes()).collect(),
        },
        checkpoint_policy: JournalCheckpointPolicy {
            max_entries: 4,
            quorum_m: 1,
            witness_keys: std::iter::once(w1.verifying_key().to_bytes()).collect(),
        },
    }
    .sign(graph, "ctx", "writer", &writer)
    .unwrap();

    assert!(verify_checkpoint_attestations_batch(&[], &genesis).is_ok());

    let e1 = EnvelopeId::from_content_id(raw_content_id(b"e1"));
    let acc1 = advance_chain_acc(&genesis_chain_acc(&genesis.id), &e1);

    let mut cp = JournalCheckpoint {
        journal_id: genesis.id,
        checkpoint_seq: 1,
        entry_id: e1,
        prev_checkpoint_id: None,
        chain_acc_hash: acc1,
        state_snapshot: None,
        witness_sigs: Vec::new(),
    };
    let d1 = cp.attestation_digest();
    let good_att = WitnessAttestation::sign(&w1, &d1);
    cp.witness_sigs = vec![good_att];
    let opened_ok = cp.sign(graph, "ctx", "writer", &writer).unwrap();
    assert!(verify_checkpoint_attestations_batch(&[opened_ok], &genesis).is_ok());

    // Tampered witness signature fails with BadWitnessSignature.
    let mut bad_att = good_att;
    bad_att.signature[0] ^= 0x55;
    cp.witness_sigs = vec![bad_att];
    let opened_bad_sig = cp.sign(graph, "ctx", "writer", &writer).unwrap();
    assert!(matches!(
        verify_checkpoint_attestations_batch(&[opened_bad_sig], &genesis),
        Err(JournalError::BadWitnessSignature)
    ));

    // Cross-journal checkpoint fails with JournalMismatch.
    let other_journal = EnvelopeId::from_content_id(raw_content_id(b"other-journal"));
    let mut wrong_cp = JournalCheckpoint {
        journal_id: other_journal,
        checkpoint_seq: 1,
        entry_id: e1,
        prev_checkpoint_id: None,
        chain_acc_hash: acc1,
        state_snapshot: None,
        witness_sigs: Vec::new(),
    };
    let dw = wrong_cp.attestation_digest();
    wrong_cp
        .witness_sigs
        .push(WitnessAttestation::sign(&w1, &dw));
    let opened_wrong = wrong_cp.sign(graph, "ctx", "writer", &writer).unwrap();
    assert!(matches!(
        verify_checkpoint_attestations_batch(&[opened_wrong], &genesis),
        Err(JournalError::JournalMismatch { expected, found })
            if expected == genesis.id && found == other_journal
    ));
}
