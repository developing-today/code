#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Cross-module property-based tests for `graph_journal_store`,
//! `graph_journal_maintenance`, and `cold_compactor`.

use id_store::cold_compactor::{
    ColdEvent, CompactionConfig, MAX_BLOOM_HASHES, MAX_BLOOM_WORDS, MIN_BLOOM_HASHES,
    MIN_BLOOM_WORDS, SubjectBloom, plan,
};
use id_store::graph_journal_maintenance::MAX_RETENTION_PIN_ID_BYTES;
use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::graph::journal::{
    CheckpointTrustPolicy, JournalCheckpointPolicy, JournalGenesis, JournalMode, JournalScope,
    WriterSetSpec,
};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::LogicalGraphId;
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
        .prop_map(
            move |(tenant, graph, predicate, subject, encoded_bytes, hash)| ColdEvent {
                tenant,
                graph,
                predicate,
                subject,
                seq,
                encoded_bytes,
                hash,
            },
        )
}

proptest! {
    #[test]
    fn graph_journal_store_open_and_verify_integrity_on_fresh_redb(
        stem in "[a-z0-9_-]{1,24}",
    ) {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join(format!("{stem}.journal.redb"));
        let store = GraphJournalStore::open(&db_path).unwrap();
        // verify_integrity now audits one journal from its genesis id
        // (graph_journal_store.rs:218): sign and store a genesis first.
        let writer = SigningKey::from_bytes(&[0x51u8; 32]);
        let witness = SigningKey::from_bytes(&[0x52u8; 32]);
        let genesis = JournalGenesis {
            scope: JournalScope::WorldRun {
                world_id: "world-cold".to_owned(),
                run_id: "run-cold".to_owned(),
            },
            mode: JournalMode::StrictChain,
            app_module_hash: ContentId::new(HashProfile::RawBlake3_256, [0x19; 32]),
            initial_writer_set: WriterSetSpec {
                epoch: 0,
                writers: BTreeSet::from([writer.verifying_key().to_bytes()]),
            },
            checkpoint_policy: JournalCheckpointPolicy {
                max_entries: 64,
                quorum_m: 1,
                witness_keys: BTreeSet::from([witness.verifying_key().to_bytes()]),
            },
        }
        .sign(LogicalGraphId::new([1u8; 32]), "test/genesis", "owner", &writer)
        .unwrap();
        store.put_genesis(&genesis).unwrap();
        prop_assert!(store
            .verify_integrity(&genesis.id, CheckpointTrustPolicy::FullChainOnly)
            .is_ok());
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
        prop_assert!(bloom.word_len() >= MIN_BLOOM_WORDS);
        prop_assert!(bloom.word_len() <= MAX_BLOOM_WORDS);
        prop_assert!(bloom.hash_count() >= MIN_BLOOM_HASHES);
        prop_assert!(bloom.hash_count() <= MAX_BLOOM_HASHES);
        for s in &subjects {
            prop_assert!(bloom.may_contain(s));
        }

        let cfg = CompactionConfig {
            min_bytes: 256,
            target_bytes: 1_024,
            max_bytes: 4_096,
        };
        prop_assert!(cfg.is_valid());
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
