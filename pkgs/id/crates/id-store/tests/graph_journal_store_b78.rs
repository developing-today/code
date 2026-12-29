//! Integration contract tests for `id_store::graph_journal_store` (Batch 78, Refs #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_core::graph::journal::JournalHighWater;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::EnvelopeId;
use id_store::graph_journal_store::{
    GraphJournalStore, IngestOutcome, JOURNAL_STORE_SCHEMA_VERSION,
};
use tempfile::tempdir;

#[test]
fn open_missing_genesis_and_high_water_roundtrip() {
    assert_eq!(JOURNAL_STORE_SCHEMA_VERSION, 1);
    assert_ne!(IngestOutcome::Inserted, IngestOutcome::AlreadyPresent);

    let dir = tempdir().unwrap();
    let db_path = dir.path().join("journal.redb");
    let store = GraphJournalStore::open(&db_path).unwrap();

    let jid = EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [0x33u8; 32]));
    assert!(store.get_genesis(&jid).unwrap().is_none());
    assert!(store.list_checkpoints(&jid).unwrap().is_empty());
    assert!(store.get_high_water(&jid).unwrap().is_none());

    let hw = JournalHighWater {
        seq: 42,
        entry_id: jid,
        chain_acc_hash: [0u8; 32],
    };
    store.pin_high_water(&jid, hw).unwrap();
    assert_eq!(store.get_high_water(&jid).unwrap(), Some(hw));
    drop(store);

    let reopened = GraphJournalStore::open(&db_path).unwrap();
    assert_eq!(reopened.get_high_water(&jid).unwrap(), Some(hw));
}
