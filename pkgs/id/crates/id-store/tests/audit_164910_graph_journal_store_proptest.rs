//! Property-based audit tests for `id_store::graph_journal_store` (run 164910).
//!
//! Refs #4405 (`IDEA-0449`, `IDEA-0558`, `IDEA-0655`, `IDEA-0656`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::content_id::raw_content_id;
use id_core::graph::journal::{
    CheckpointTrustPolicy, JournalCheckpointPolicy, JournalEntry, JournalError, JournalGenesis,
    JournalHighWater, JournalMode, JournalPayload, JournalScope, JournalStatus,
    OpenedJournalEntry, OpenedJournalGenesis, WriterSetSpec, advance_chain_acc,
    expected_skip_target, genesis_chain_acc,
};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};
use id_store::graph_journal_store::{GraphJournalStore, GraphJournalStoreError, IngestOutcome};
use proptest::prelude::*;
use tempfile::tempdir;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn inline_u64(n: u64) -> JournalPayload {
    JournalPayload::InlineCbor(encode_canonical(&Value::UInt(n)).unwrap())
}

fn make_strict_genesis(
    graph: LogicalGraphId,
    writer: &SigningKey,
    run_tag: &str,
) -> OpenedJournalGenesis {
    JournalGenesis {
        scope: JournalScope::WorldRun {
            world_id: "audit-world".to_owned(),
            run_id: run_tag.to_owned(),
        },
        mode: JournalMode::StrictChain,
        app_module_hash: raw_content_id(b"audit-mod"),
        initial_writer_set: WriterSetSpec {
            epoch: 0,
            writers: BTreeSet::from([writer.verifying_key().to_bytes()]),
        },
        checkpoint_policy: JournalCheckpointPolicy {
            max_entries: 16,
            quorum_m: 0,
            witness_keys: BTreeSet::new(),
        },
    }
    .sign(graph, "ctx", "writer", writer)
    .unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    /// `put_genesis`, `ingest_entry`, and `ingest_entries_batch` are idempotent,
    /// round-trip through `get_genesis`/`get_entry`, and `open_journal` replays
    /// the exact authorized chain regardless of injected unauthorized spam.
    #[test]
    fn strict_chain_ingest_idempotence_and_anti_spam_isolation(
        chain_len in 1usize..=8usize,
        spam_count in 0usize..=12usize,
        writer_seed in 1u8..=50u8,
    ) {
        let dir = tempdir().unwrap();
        let store = GraphJournalStore::open(dir.path().join("journal.redb")).unwrap();
        let graph = LogicalGraphId::new([writer_seed; 32]);
        let writer = signing_key(writer_seed);

        let genesis = make_strict_genesis(graph, &writer, "strict-spam");
        prop_assert_eq!(store.put_genesis(&genesis).unwrap(), IngestOutcome::Inserted);
        prop_assert_eq!(store.put_genesis(&genesis).unwrap(), IngestOutcome::AlreadyPresent);
        prop_assert_eq!(store.get_genesis(&genesis.id).unwrap().unwrap().id, genesis.id);

        let mut prev_id = genesis.id;
        let mut auth_entries: Vec<OpenedJournalEntry> = Vec::with_capacity(chain_len);
        for seq in 1..=(chain_len as u64) {
            let entry = JournalEntry {
                journal_id: genesis.id,
                seq,
                prev: vec![prev_id],
                skip_prev: None,
                writer_set_epoch: 0,
                payload: inline_u64(seq),
            }
            .sign(graph, "ctx", "writer", &writer)
            .unwrap();
            prev_id = entry.id;
            auth_entries.push(entry);
        }

        // Batch ingest first time -> all Inserted; second time -> all AlreadyPresent.
        let first = store.ingest_entries_batch(&auth_entries).unwrap();
        prop_assert!(first.iter().all(|&o| o == IngestOutcome::Inserted));
        let second = store.ingest_entries_batch(&auth_entries).unwrap();
        prop_assert!(second.iter().all(|&o| o == IngestOutcome::AlreadyPresent));

        // Inject unauthorized spam entries targeting genesis.id and auth_entries[0].id.
        let mut spam_entries = Vec::with_capacity(spam_count);
        for i in 0..spam_count {
            let attacker_seed = writer_seed.wrapping_add(100).wrapping_add(i as u8);
            let attacker = signing_key(attacker_seed);
            let spam = JournalEntry {
                journal_id: genesis.id,
                seq: 1,
                prev: vec![genesis.id],
                skip_prev: None,
                writer_set_epoch: 0,
                payload: inline_u64(10_000 + i as u64),
            }
            .sign(graph, "ctx", "attacker", &attacker)
            .unwrap();
            spam_entries.push(spam);
        }
        let _ = store.ingest_entries_batch(&spam_entries).unwrap();

        let succs = store
            .authorized_successors(
                &genesis.id,
                &genesis.genesis.initial_writer_set.writers,
                &genesis.id,
            )
            .unwrap();
        prop_assert_eq!(succs.len(), 1);
        prop_assert_eq!(succs[0].id, auth_entries[0].id);

        let replay = store
            .open_journal(&genesis.id, None, CheckpointTrustPolicy::FullChainOnly)
            .unwrap();
        prop_assert_eq!(replay.applied_entries.len(), chain_len);
        prop_assert!(matches!(
            replay.status,
            JournalStatus::Clean { head_seq, .. } if head_seq == chain_len as u64
        ), "expected JournalStatus::Clean");
    }

    /// `pin_high_water` enforces strict monotonicity and rejects any rollback or
    /// same-seq equivocation with `JournalError::RollbackDetected`.
    #[test]
    fn pin_high_water_enforces_monotonicity_and_rejects_equivocation(
        seq_low in 1u64..=100u64,
        delta in 1u64..=100u64,
        writer_seed in 51u8..=100u8,
    ) {
        let dir = tempdir().unwrap();
        let store = GraphJournalStore::open(dir.path().join("hw.redb")).unwrap();
        let graph = LogicalGraphId::new([writer_seed; 32]);
        let writer = signing_key(writer_seed);
        let genesis = make_strict_genesis(graph, &writer, "hw-pin");
        store.put_genesis(&genesis).unwrap();

        let seq_high = seq_low + delta;
        let hw_high = JournalHighWater {
            seq: seq_high,
            entry_id: genesis.id,
            chain_acc_hash: [0x11; 32],
        };
        let hw_low = JournalHighWater {
            seq: seq_low,
            entry_id: genesis.id,
            chain_acc_hash: [0x22; 32],
        };
        let hw_equiv = JournalHighWater {
            seq: seq_high,
            entry_id: genesis.id,
            chain_acc_hash: [0x33; 32],
        };

        store.pin_high_water(&genesis.id, hw_high.clone()).unwrap();
        // Exact repeat pin succeeds.
        store.pin_high_water(&genesis.id, hw_high.clone()).unwrap();
        prop_assert_eq!(store.get_high_water(&genesis.id).unwrap(), Some(hw_high));

        // Lower seq rejected.
        let low_err = store.pin_high_water(&genesis.id, hw_low).unwrap_err();
        prop_assert!(matches!(
            low_err,
            GraphJournalStoreError::Journal(JournalError::RollbackDetected { pinned_seq, .. })
                if pinned_seq == seq_high
        ), "expected GraphJournalStoreError::Journal");

        // Same seq with different accumulator rejected.
        let equiv_err = store.pin_high_water(&genesis.id, hw_equiv).unwrap_err();
        prop_assert!(matches!(
            equiv_err,
            GraphJournalStoreError::Journal(JournalError::RollbackDetected { pinned_seq, .. })
                if pinned_seq == seq_high
        ), "expected GraphJournalStoreError::Journal");
    }

    /// `bisect_to_seq_with_hops` finds every `target_seq` in `1..=chain_len`
    /// using `expected_skip_target` links and returns `None` for out-of-range
    /// targets (`0` or `chain_len + 1`).
    #[test]
    fn bisect_to_seq_finds_all_in_range_and_rejects_out_of_range(
        chain_len in 2u64..=18u64,
        target_offset in 0u64..=17u64,
        writer_seed in 101u8..=150u8,
    ) {
        let dir = tempdir().unwrap();
        let store = GraphJournalStore::open(dir.path().join("bisect.redb")).unwrap();
        let graph = LogicalGraphId::new([writer_seed; 32]);
        let writer = signing_key(writer_seed);
        let genesis = make_strict_genesis(graph, &writer, "bisect");
        store.put_genesis(&genesis).unwrap();

        let mut prev_id: EnvelopeId = genesis.id;
        let mut acc = genesis_chain_acc(&genesis.id);
        let mut by_seq: BTreeMap<u64, OpenedJournalEntry> = BTreeMap::new();
        for seq in 1..=chain_len {
            let skip_prev = expected_skip_target(seq).map(|t| (t, by_seq[&t].id));
            let entry = JournalEntry {
                journal_id: genesis.id,
                seq,
                prev: vec![prev_id],
                skip_prev,
                writer_set_epoch: 0,
                payload: inline_u64(seq),
            }
            .sign(graph, "ctx", "writer", &writer)
            .unwrap();
            store.ingest_entry(&entry).unwrap();
            acc = advance_chain_acc(&acc, &entry.id);
            let _ = acc;
            prev_id = entry.id;
            by_seq.insert(seq, entry);
        }

        let tip_id = by_seq[&chain_len].id;
        let target_seq = (target_offset % chain_len) + 1;
        let (found, hops) = store
            .bisect_to_seq_with_hops(&genesis.id, &tip_id, target_seq)
            .unwrap()
            .unwrap();
        prop_assert_eq!(found.entry.seq, target_seq);
        prop_assert_eq!(found.id, by_seq[&target_seq].id);
        prop_assert!(hops <= (chain_len as usize));

        // Boundary checks: seq 0 and seq > tip.seq return Ok(None).
        prop_assert!(store.bisect_to_seq(&genesis.id, &tip_id, 0).unwrap().is_none());
        prop_assert!(store.bisect_to_seq(&genesis.id, &tip_id, chain_len + 1).unwrap().is_none());
    }
}
