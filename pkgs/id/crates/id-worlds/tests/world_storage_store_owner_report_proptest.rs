//! Property-based tests for `world_storage`, `world_store`, and
//! `world_owner_report` (Wave 5 #1 audit, Refs #20785).

#![allow(missing_docs)]

use std::collections::{BTreeMap, BTreeSet};

use id_worlds::world_owner_report::{
    OWNER_REPORT_SCHEMA_VERSION, PreflightShortfallAccumulator, PreflightShortfallCell,
    PreflightShortfallError, PreflightShortfallKind, PreflightShortfallSample,
    aggregate_preflight_shortfalls,
};
use id_worlds::world_storage::{
    JOURNAL_FILE, MODULES_DIR, StorageError, WalkLimits, inventory,
};
use id_worlds::world_store::{
    MAX_JOURNAL_BYTES, ModuleDir, WORLD_TOMBSTONE_FILE, WorldTombstoneRecord, read_world_tombstone,
};
use proptest::prelude::*;

fn shortfall_kind(idx: u8) -> PreflightShortfallKind {
    match idx % 3 {
        0 => PreflightShortfallKind::MissingCapability,
        1 => PreflightShortfallKind::IncompatibleProvider,
        _ => PreflightShortfallKind::InsufficientBudget,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_storage_inventory_classifies_journal_modules_and_other_exact_sums(
        journal_bytes in prop::collection::vec(any::<u8>(), 0..64),
        module_blobs in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..64), 0..4),
        other_blobs in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..64), 0..4),
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            prop_assert!(false, "tempdir creation must succeed");
            return Ok(());
        };
        let root = dir.path();

        let write_j = std::fs::write(root.join(JOURNAL_FILE), &journal_bytes);
        prop_assert!(write_j.is_ok());

        let modules_dir = ModuleDir::new(root.join(MODULES_DIR));
        let mut unique_module_sizes: BTreeMap<String, u64> = BTreeMap::new();
        for blob in &module_blobs {
            let Ok(hash) = modules_dir.save(blob) else {
                prop_assert!(false, "ModuleDir::save must succeed");
                return Ok(());
            };
            unique_module_sizes.insert(hash, u64::try_from(blob.len()).unwrap_or(0));
        }

        let mut expected_other_bytes = 0u64;
        for (idx, blob) in other_blobs.iter().enumerate() {
            let p = root.join(format!("extra_{idx}.bin"));
            prop_assert!(std::fs::write(&p, blob).is_ok());
            expected_other_bytes =
                expected_other_bytes.saturating_add(u64::try_from(blob.len()).unwrap_or(0));
        }

        let inv_res = inventory(root, WalkLimits::default());
        prop_assert!(inv_res.is_ok());
        if let Ok(inv) = inv_res {
            let expected_j = u64::try_from(journal_bytes.len()).unwrap_or(0);
            let expected_m_bytes: u64 = unique_module_sizes.values().copied().sum();
            let expected_m_files = u64::try_from(unique_module_sizes.len()).unwrap_or(0);
            let expected_o_files = u64::try_from(other_blobs.len()).unwrap_or(0);

            prop_assert_eq!(inv.journal.bytes, expected_j);
            prop_assert_eq!(inv.journal.files, 1);
            prop_assert_eq!(inv.modules.bytes, expected_m_bytes);
            prop_assert_eq!(inv.modules.files, expected_m_files);
            prop_assert_eq!(inv.other.bytes, expected_other_bytes);
            prop_assert_eq!(inv.other.files, expected_o_files);
            prop_assert_eq!(
                inv.total_bytes,
                inv.journal.bytes + inv.modules.bytes + inv.other.bytes
            );
            prop_assert!(!inv.exact);
            prop_assert!(!inv.truncated);
            prop_assert_eq!(inv.symlinks_skipped, 0);
            prop_assert_eq!(inv.nested_worlds_skipped, 0);
        }

        // Missing path must return StorageError::NotFound.
        let missing = inventory(&root.join("does_not_exist"), WalkLimits::default());
        prop_assert!(matches!(missing, Err(StorageError::NotFound(_))));
    }

    #[test]
    fn prop_module_dir_save_load_idempotent_and_rejects_bad_hash_or_tamper(
        wasm in prop::collection::vec(any::<u8>(), 1..128),
        bad_hash in "[g-z]{1,20}",
    ) {
        prop_assert!(MAX_JOURNAL_BYTES > 0);
        let Ok(dir) = tempfile::tempdir() else {
            prop_assert!(false, "tempdir creation must succeed");
            return Ok(());
        };
        let modules = ModuleDir::new(dir.path().join(MODULES_DIR));

        let Ok(h1) = modules.save(&wasm) else {
            prop_assert!(false, "first save must succeed");
            return Ok(());
        };
        let Ok(h2) = modules.save(&wasm) else {
            prop_assert!(false, "idempotent second save must succeed");
            return Ok(());
        };
        prop_assert_eq!(&h1, &h2);
        prop_assert_eq!(h1.len(), 64);
        prop_assert!(h1.bytes().all(|b| b.is_ascii_hexdigit()));

        let loaded = modules.load(&h1);
        prop_assert!(loaded.is_ok());
        if let Ok(bytes) = loaded {
            prop_assert_eq!(bytes, wasm.clone());
        }

        // Invalid hash format must be refused.
        prop_assert!(modules.load(&bad_hash).is_err());

        // Tampering the stored file must fail hash verification on load.
        let mut tampered = wasm;
        tampered[0] ^= 0xFF;
        let stored_path = dir.path().join(MODULES_DIR).join(format!("{h1}.wasm"));
        prop_assert!(std::fs::write(&stored_path, &tampered).is_ok());
        prop_assert!(modules.load(&h1).is_err());
    }

    #[test]
    fn prop_world_tombstone_json_roundtrip_and_missing_returns_none(
        world_id in "[a-z0-9_-]{1,24}",
        deleted_at_secs in any::<u64>(),
        journal_entries in any::<u64>(),
        digest_bytes in any::<[u8; 32]>(),
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            prop_assert!(false, "tempdir creation must succeed");
            return Ok(());
        };
        prop_assert_eq!(read_world_tombstone(dir.path()).ok(), Some(None));

        let record = WorldTombstoneRecord {
            world_id,
            deleted_at_secs,
            journal_entries,
            journal_digest: blake3::Hash::from_bytes(digest_bytes).to_hex().to_string(),
        };
        let Ok(bytes) = serde_json::to_vec(&record) else {
            prop_assert!(false, "tombstone serialization must succeed");
            return Ok(());
        };
        prop_assert!(std::fs::write(dir.path().join(WORLD_TOMBSTONE_FILE), bytes).is_ok());
        prop_assert_eq!(read_world_tombstone(dir.path()).ok(), Some(Some(record)));
    }

    #[test]
    fn prop_preflight_shortfall_dedups_participants_and_suppresses_below_threshold(
        raw_samples in prop::collection::vec((0u8..8u8, 0u8..3u8), 0..40),
        threshold in 2usize..=5usize,
    ) {
        prop_assert_eq!(OWNER_REPORT_SCHEMA_VERSION, 1);

        let samples: Vec<PreflightShortfallSample> = raw_samples
            .iter()
            .map(|&(p, k)| PreflightShortfallSample {
                participant: [p; 16],
                kind: shortfall_kind(k),
            })
            .collect();

        // Threshold < 2 is always refused.
        prop_assert_eq!(
            aggregate_preflight_shortfalls(&samples, 1, samples.len() + 1),
            Err(PreflightShortfallError::InvalidThreshold)
        );
        prop_assert_eq!(
            aggregate_preflight_shortfalls(&samples, 0, samples.len() + 1),
            Err(PreflightShortfallError::InvalidThreshold)
        );

        let res = aggregate_preflight_shortfalls(&samples, threshold, samples.len());
        prop_assert!(res.is_ok());
        if let Ok(cells) = res {
            let mut expected: BTreeMap<PreflightShortfallKind, BTreeSet<[u8; 16]>> = BTreeMap::new();
            for s in &samples {
                expected.entry(s.kind).or_default().insert(s.participant);
            }
            let expected_cells: Vec<PreflightShortfallCell> = expected
                .into_iter()
                .filter_map(|(kind, set)| {
                    let count = set.len();
                    (count >= threshold).then_some(PreflightShortfallCell {
                        kind,
                        participants: count,
                    })
                })
                .collect();
            prop_assert_eq!(cells, expected_cells);
        }

        // Exceeding budget poisons the accumulator so finish() refuses to release any prefix.
        if !samples.is_empty() {
            let budget = samples.len() - 1;
            prop_assert_eq!(
                aggregate_preflight_shortfalls(&samples, threshold, budget),
                Err(PreflightShortfallError::TooManySamples)
            );
            let Ok(mut acc) = PreflightShortfallAccumulator::new(threshold, budget) else {
                prop_assert!(false, "valid threshold must construct accumulator");
                return Ok(());
            };
            let mut saw_err = false;
            for &s in &samples {
                if acc.observe(s).is_err() {
                    saw_err = true;
                }
            }
            prop_assert!(saw_err);
            prop_assert_eq!(acc.finish(), Err(PreflightShortfallError::TooManySamples));
        }
    }
}
