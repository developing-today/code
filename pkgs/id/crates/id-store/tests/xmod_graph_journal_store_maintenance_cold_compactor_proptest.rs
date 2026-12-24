#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Cross-module property-based tests for `graph_journal_store`,
//! `graph_journal_maintenance`, and `cold_compactor`.

use id_store::cold_compactor::{
    ColdEvent, CompactionConfig, MAX_BLOOM_HASHES, MAX_BLOOM_WORDS, MIN_BLOOM_HASHES,
    MIN_BLOOM_WORDS, SubjectBloom, plan,
};
use id_store::graph_journal_maintenance::MAX_RETENTION_PIN_ID_BYTES;
use id_core::graph::journal::{CheckpointTrustPolicy, JournalId};
use id_store::graph_journal_store::{GraphJournalStore, JOURNAL_STORE_SCHEMA_VERSION};
use proptest::prelude::*;

fn arb_cold_event(seq: u64) -> impl Strategy<Value = ColdEvent> {
    (
        prop_oneof![Just("tenant-a".to_owned()), Just("tenant-b".to_owned())],
        prop_oneof![Just("graph-1".to_owned()), Just("graph-2".to_owned())],
        "[a-z]{1,8}",
        "[a-z0-9:/_-]{1,16}",
        1u64..=2_048u64,
        any::<[u8; 32]>(),
    )
        .prop_map(move |(tenant, graph, predicate, subject, encoded_bytes, hash)| ColdEvent {
            tenant,
            graph,
            predicate,
            subject,
            seq,
            encoded_bytes,
            hash,
        })
}

proptest! {
    #[test]
    fn graph_journal_store_open_and_verify_integrity_on_fresh_redb(
        stem in "[a-z0-9_-]{1,24}",
    ) {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join(format!("{stem}.journal.redb"));
        let store = GraphJournalStore::open(&db_path).unwrap();
        // Current contract: verify_integrity(starting_id, trust_policy) replays from a
        // stored genesis (graph_journal_store.rs verify_integrity -> open_journal);
        // a fresh store has no genesis, so verification must fail closed.
        prop_assert!(store.verify_integrity(&JournalId::from_content_id([0u8; 32]), CheckpointTrustPolicy::FullChainOnly).is_err(), "assertion failed");
        let _maint = store.maintenance();
    }

    #[test]
    fn cold_compactor_bloom_and_plan_preserve_subject_membership_and_totals(
        events in prop::collection::vec(0u64..=5_000, 1..=20)
            .prop_flat_map(|seqs| {
                let mut unique = seqs;
                unique.sort_unstable();
                unique.dedup();
                unique.into_iter().map(arb_cold_event).collect::<Vec<_>>()
            }),
    ) {
        let subjects: Vec<&str> = events.iter().map(|e| e.subject.as_str()).collect();
        let bloom = SubjectBloom::from_subjects(subjects.iter().copied());
        prop_assert!(bloom.word_len() >= MIN_BLOOM_WORDS, "assertion failed");
        prop_assert!(bloom.word_len() <= MAX_BLOOM_WORDS, "assertion failed");
        prop_assert!(bloom.hash_count() >= MIN_BLOOM_HASHES, "assertion failed");
        prop_assert!(bloom.hash_count() <= MAX_BLOOM_HASHES, "assertion failed");
        for s in &subjects {
            prop_assert!(bloom.may_contain(s), "assertion failed");
        }

        let cfg = CompactionConfig {
            min_bytes: 256,
            target_bytes: 1_024,
            max_bytes: 4_096,
        };
        prop_assert!(cfg.is_valid(), "assertion failed");
        let planned = plan(&events, &cfg);
        prop_assert_eq!(planned.total_events(), u64::try_from(events.len()).unwrap());
        let expected_bytes: u64 = events.iter().map(|e| e.encoded_bytes).sum();
        prop_assert_eq!(planned.total_bytes(), expected_bytes);
    }
}

#[test]
fn journal_store_and_maintenance_constants_match_contract() {
    assert_eq!(JOURNAL_STORE_SCHEMA_VERSION, 1);
    assert!(MAX_RETENTION_PIN_ID_BYTES > 0);
}
