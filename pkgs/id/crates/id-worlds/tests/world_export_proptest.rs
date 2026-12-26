//! Property-based tests for `id_worlds::world_export`.
//!
//! Covers `journal_digest_bytes` determinism and avalanche sensitivity,
//! `ExportManifest` serde round-trips and legacy default fields,
//! `check_set_chain` custody continuity and tamper/gap rejection, and
//! `prune_export_sets` retention safety invariants.

use std::collections::BTreeSet;

use id_worlds::world::ReplicationCursor;
use id_worlds::world_export::{
    CustodySet, EXPORT_FORMAT, ExportManifest, ExportSetKind, VerifiedExportSet, check_set_chain,
    journal_digest_bytes, prune_export_sets,
};
use proptest::prelude::*;

fn make_manifest(
    world: &str,
    source: &str,
    header_version: u32,
    set_kind: ExportSetKind,
    base_ordinal: u64,
    entries: u64,
) -> ExportManifest {
    ExportManifest {
        format: EXPORT_FORMAT.to_owned(),
        world: world.to_owned(),
        source: source.to_owned(),
        header_version,
        entries,
        journal_digest: "ab".repeat(32),
        nonce: "cd".repeat(16),
        set_kind,
        base_ordinal,
    }
}

proptest! {
    #[test]
    fn journal_digest_bytes_is_canonical_hex_and_bit_sensitive(
        bytes in prop::collection::vec(any::<u8>(), 1..256),
        flip_idx in any::<usize>(),
        flip_bit in 0u8..8u8,
    ) {
        let digest = journal_digest_bytes(&bytes);
        prop_assert_eq!(digest.len(), 64);
        prop_assert!(digest.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        prop_assert_eq!(&digest, &journal_digest_bytes(&bytes));

        let mut mutated = bytes;
        let idx = flip_idx % mutated.len();
        mutated[idx] ^= 1u8 << flip_bit;
        prop_assert_ne!(digest, journal_digest_bytes(&mutated));
    }

    #[test]
    fn export_manifest_round_trips_and_legacy_json_uses_snapshot_defaults(
        world in "[a-z0-9-]{1,20}",
        header_version in 1u32..32u32,
        entries in any::<u64>(),
        base_ordinal in any::<u64>(),
        is_incremental in any::<bool>(),
    ) {
        let set_kind = if is_incremental {
            ExportSetKind::Incremental
        } else {
            ExportSetKind::Snapshot
        };
        let manifest = make_manifest(
            &world,
            &"11".repeat(32),
            header_version,
            set_kind,
            base_ordinal,
            entries,
        );
        let Ok(encoded) = serde_json::to_vec(&manifest) else {
            return Err(TestCaseError::fail("ExportManifest serialize failed"));
        };
        let Ok(decoded) = serde_json::from_slice::<ExportManifest>(&encoded) else {
            return Err(TestCaseError::fail("ExportManifest deserialize failed"));
        };
        prop_assert_eq!(decoded, manifest);

        // Legacy manifest JSON without journal_digest, set_kind, base_ordinal.
        let legacy = serde_json::json!({
            "format": EXPORT_FORMAT,
            "world": world,
            "source": "22".repeat(32),
            "header_version": header_version,
            "entries": entries,
            "nonce": "33".repeat(16),
        });
        let Ok(parsed_legacy) = serde_json::from_value::<ExportManifest>(legacy) else {
            return Err(TestCaseError::fail("legacy ExportManifest parse failed"));
        };
        prop_assert!(parsed_legacy.journal_digest.is_empty());
        prop_assert_eq!(parsed_legacy.set_kind, ExportSetKind::Snapshot);
        prop_assert_eq!(parsed_legacy.base_ordinal, 0);
    }

    #[test]
    fn check_set_chain_validates_continuous_chains_and_rejects_breaks(
        deltas in prop::collection::vec(0u64..50u64, 1..8),
        header_version in 1u32..30u32,
        seed_digest in any::<[u8; 32]>(),
    ) {
        // Empty chain is always rejected.
        prop_assert!(check_set_chain(&[]).is_err());

        let source = "aa".repeat(32);
        let mut sets = Vec::with_capacity(deltas.len());
        let mut cur_ordinal = 0u64;
        let mut cur_digest = seed_digest;

        for (i, delta) in deltas.into_iter().enumerate() {
            let next_ordinal = cur_ordinal.saturating_add(delta);
            let mut next_digest = cur_digest;
            next_digest[i % 32] = next_digest[i % 32].wrapping_add(1);
            let set_kind = if i == 0 {
                ExportSetKind::Snapshot
            } else {
                ExportSetKind::Incremental
            };
            sets.push(VerifiedExportSet {
                manifest: make_manifest(
                    "world-chain",
                    &source,
                    header_version,
                    set_kind,
                    cur_ordinal,
                    next_ordinal,
                ),
                cursor_before: ReplicationCursor {
                    ordinal: cur_ordinal,
                    digest: cur_digest,
                },
                cursor_after: ReplicationCursor {
                    ordinal: next_ordinal,
                    digest: next_digest,
                },
            });
            cur_ordinal = next_ordinal;
            cur_digest = next_digest;
        }

        // Valid chain passes.
        prop_assert!(check_set_chain(&sets).is_ok());

        // Chain starting with Incremental fails.
        let mut bad_start = sets.clone();
        bad_start[0].manifest.set_kind = ExportSetKind::Incremental;
        prop_assert!(check_set_chain(&bad_start).is_err());

        // If at least 2 sets, breaking digest, ordinal, or world must fail.
        if sets.len() >= 2 {
            let mut bad_digest = sets.clone();
            bad_digest[1].cursor_before.digest[0] ^= 0xff;
            prop_assert!(check_set_chain(&bad_digest).is_err());

            let mut bad_ordinal = sets.clone();
            bad_ordinal[1].manifest.base_ordinal =
                bad_ordinal[1].manifest.base_ordinal.wrapping_add(1);
            prop_assert!(check_set_chain(&bad_ordinal).is_err());

            let mut bad_world = sets;
            bad_world[1].manifest.world = "other-world".to_owned();
            prop_assert!(check_set_chain(&bad_world).is_err());
        }
    }

    #[test]
    fn prune_export_sets_protects_live_chain_snapshots_and_malformed_entries(
        raw in prop::collection::vec((any::<bool>(), 0u64..100u64, 0u64..100u64), 0..25),
        keep_snapshots in 0usize..6usize,
    ) {
        let sets: Vec<CustodySet> = raw
            .into_iter()
            .enumerate()
            .map(|(i, (is_snap, base, entries))| CustodySet {
                name: format!("set-{i:02}.export"),
                set_kind: if is_snap {
                    ExportSetKind::Snapshot
                } else {
                    ExportSetKind::Incremental
                },
                base_ordinal: if is_snap && i % 3 != 0 { 0 } else { base },
                entries,
            })
            .collect();

        let deletable = prune_export_sets(&sets, keep_snapshots);

        // Output is sorted.
        for pair in deletable.windows(2) {
            if let [a, b] = pair {
                prop_assert!(a <= b);
            }
        }

        let deletable_set: BTreeSet<&str> = deletable.iter().map(String::as_str).collect();
        let mut valid_snapshots: Vec<&CustodySet> = sets
            .iter()
            .filter(|s| s.set_kind == ExportSetKind::Snapshot && s.base_ordinal == 0)
            .collect();

        if valid_snapshots.is_empty() {
            prop_assert!(deletable.is_empty());
        } else {
            valid_snapshots.sort_by_key(|s| s.entries);
            let keep_n = keep_snapshots.max(1);
            let cutoff = valid_snapshots.len().saturating_sub(keep_n);
            let threshold = valid_snapshots[cutoff].entries;

            // Every valid snapshot at or above threshold is preserved.
            for snap in &valid_snapshots {
                if snap.entries >= threshold {
                    prop_assert!(!deletable_set.contains(snap.name.as_str()));
                }
            }
            // No malformed entry (entries < base_ordinal) or live-chain entry (> threshold) is deleted.
            for set in &sets {
                if set.entries < set.base_ordinal || set.entries > threshold {
                    prop_assert!(!deletable_set.contains(set.name.as_str()));
                }
            }
        }
    }
}
