#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::content_id::raw_content_id;
use id_core::graph::journal::{JournalEntry, JournalPayload, open_entry};
use id_core::graph::journal_batch::{open_entries_batch, open_entries_batch_with_chunk_size};
use id_core::hash_profile::ProfileDispatch;
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};

#[test]
fn open_entries_batch_matches_single_open_entry_across_chunk_sizes() {
    let key = SigningKey::from_bytes(&[111u8; 32]);
    let graph = LogicalGraphId::new([11u8; 32]);
    let journal_id = EnvelopeId::from_content_id(raw_content_id(b"genesis-batch"));
    let dispatch = ProfileDispatch::default();

    assert_eq!(
        open_entries_batch(Vec::new(), &dispatch)
            .unwrap(), [] as [id_core::graph::journal::OpenedJournalEntry; 0]
    );

    let mut prev = journal_id;
    let mut envelopes = Vec::new();
    let mut expected_ids = Vec::new();
    for seq in 1..=5u64 {
        let opened = JournalEntry {
            journal_id,
            seq,
            prev: vec![prev],
            skip_prev: None,
            writer_set_epoch: 0,
            payload: JournalPayload::InlineCbor(encode_canonical(&Value::UInt(seq)).unwrap()),
        }
        .sign(graph, "ctx", "writer", &key)
        .unwrap();
        prev = opened.id;
        expected_ids.push(opened.id);
        envelopes.push(opened.envelope);
    }

    let batch_default = open_entries_batch(envelopes.clone(), &dispatch).unwrap();
    let batch_chunked =
        open_entries_batch_with_chunk_size(envelopes.clone(), &dispatch, 2).unwrap();
    assert_eq!(batch_default.len(), 5);
    assert_eq!(batch_chunked, batch_default);

    for (idx, opened) in batch_default.iter().enumerate() {
        assert_eq!(opened.id, expected_ids[idx]);
        let single = open_entry(envelopes[idx].clone(), &dispatch).unwrap();
        assert_eq!(opened, &single);
    }
}
