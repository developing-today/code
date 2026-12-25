#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::content_id::raw_content_id;
use id_core::graph::journal::{
    JournalCheckpoint, JournalError, WitnessAttestation, advance_chain_acc, genesis_chain_acc,
};
use id_core::graph::journal_batch::{
    open_checkpoints_batch, open_checkpoints_batch_with_chunk_size,
};
use id_core::hash_profile::ProfileDispatch;
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};

#[test]
fn open_checkpoints_batch_opens_valid_and_reports_failing_index() {
    let writer = SigningKey::from_bytes(&[131u8; 32]);
    let witness = SigningKey::from_bytes(&[132u8; 32]);
    let graph = LogicalGraphId::new([13u8; 32]);
    let journal_id = EnvelopeId::from_content_id(raw_content_id(b"genesis-cp-batch"));
    let dispatch = ProfileDispatch::default();

    assert_eq!(
        open_checkpoints_batch(Vec::new(), &dispatch)
            .unwrap(), [] as [id_core::graph::journal::OpenedJournalCheckpoint; 0]
    );

    let e1 = EnvelopeId::from_content_id(raw_content_id(b"e1"));
    let e2 = EnvelopeId::from_content_id(raw_content_id(b"e2"));
    let acc1 = advance_chain_acc(&genesis_chain_acc(&journal_id), &e1);
    let acc2 = advance_chain_acc(&acc1, &e2);

    let mut cp1 = JournalCheckpoint {
        journal_id,
        checkpoint_seq: 1,
        entry_id: e1,
        prev_checkpoint_id: None,
        chain_acc_hash: acc1,
        state_snapshot: None,
        witness_sigs: Vec::new(),
    };
    let d1 = cp1.attestation_digest();
    cp1.witness_sigs
        .push(WitnessAttestation::sign(&witness, &d1));
    let opened1 = cp1.sign(graph, "ctx", "writer", &writer).unwrap();

    let mut cp2 = JournalCheckpoint {
        journal_id,
        checkpoint_seq: 2,
        entry_id: e2,
        prev_checkpoint_id: Some(opened1.id),
        chain_acc_hash: acc2,
        state_snapshot: None,
        witness_sigs: Vec::new(),
    };
    let d2 = cp2.attestation_digest();
    cp2.witness_sigs
        .push(WitnessAttestation::sign(&witness, &d2));
    let opened2 = cp2.sign(graph, "ctx", "writer", &writer).unwrap();

    let ok = open_checkpoints_batch_with_chunk_size(
        vec![opened1.envelope.clone(), opened2.envelope.clone()],
        &dispatch,
        1,
    )
    .unwrap();
    assert_eq!(ok.len(), 2);
    assert_eq!(ok[0].id, opened1.id);
    assert_eq!(ok[1].id, opened2.id);

    let mut wrong_domain = opened2.envelope;
    wrong_domain.body.domain = "id/not-checkpoint".to_owned();
    let err = open_checkpoints_batch(vec![opened1.envelope, wrong_domain], &dispatch).unwrap_err();
    assert!(matches!(
        err,
        JournalError::BatchItemFailed { index: 1, ref source }
            if matches!(**source, JournalError::WrongDomain(_))
    ));
}
