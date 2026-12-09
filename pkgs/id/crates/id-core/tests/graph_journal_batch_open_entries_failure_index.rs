#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::content_id::raw_content_id;
use id_core::graph::journal::{JournalEntry, JournalError, JournalPayload};
use id_core::graph::journal_batch::open_entries_batch_with_chunk_size;
use id_core::hash_profile::ProfileDispatch;
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};

#[test]
fn open_entries_batch_reports_exact_index_for_domain_and_signature_errors() {
    let key = SigningKey::from_bytes(&[121u8; 32]);
    let graph = LogicalGraphId::new([12u8; 32]);
    let journal_id = EnvelopeId::from_content_id(raw_content_id(b"genesis-err"));
    let dispatch = ProfileDispatch::default();

    let e1 = JournalEntry {
        journal_id,
        seq: 1,
        prev: vec![journal_id],
        skip_prev: None,
        writer_set_epoch: 0,
        payload: JournalPayload::InlineCbor(encode_canonical(&Value::UInt(1)).unwrap()),
    }
    .sign(graph, "ctx", "writer", &key)
    .unwrap();

    let e2 = JournalEntry {
        journal_id,
        seq: 2,
        prev: vec![e1.id],
        skip_prev: None,
        writer_set_epoch: 0,
        payload: JournalPayload::InlineCbor(encode_canonical(&Value::UInt(2)).unwrap()),
    }
    .sign(graph, "ctx", "writer", &key)
    .unwrap();

    // Wrong domain at index 1
    let mut wrong_domain = e2.envelope.clone();
    wrong_domain.body.domain = "id/wrong".to_owned();
    let err = open_entries_batch_with_chunk_size(
        vec![e1.envelope.clone(), wrong_domain],
        &dispatch,
        2,
    )
    .unwrap_err();
    assert!(matches!(
        err,
        JournalError::BatchItemFailed { index: 1, ref source }
            if matches!(**source, JournalError::WrongDomain(_))
    ));

    // Tampered signature at index 1
    let mut bad_sig = e2.envelope;
    bad_sig.signature[0] ^= 0xFF;
    let err_sig = open_entries_batch_with_chunk_size(vec![e1.envelope, bad_sig], &dispatch, 2)
        .unwrap_err();
    assert!(matches!(
        err_sig,
        JournalError::BatchItemFailed { index: 1, .. }
    ));
}
