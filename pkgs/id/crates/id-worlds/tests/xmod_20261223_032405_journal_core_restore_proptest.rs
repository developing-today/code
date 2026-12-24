//! Cross-module property-based integration tests coupling `world::journal`,
//! `world::core`, and `world::replica` (`Refs #20785`).
//!
//! Run telemetry:
//! - Runtime model: `Gemini` (generic runtime identifier only)
//! - Local timestamp: `2026-12-23T03:24:05-06:00` (`America/Chicago`)
//! - UTC timestamp: `2026-12-23T09:24:05Z`
//! - Seed: `Gemini|2026-12-23T03:24:05-06:00|2026-12-23T09:24:05Z`

use std::collections::BTreeSet;

use id_worlds::world::{
    JOURNAL_VERSION, JOURNAL_VERSION_SAFETY_RECORDS, JournalAdminHistory, JournalEntry,
    MAX_JOURNAL_VERSION, WorldCore, WorldLimits, journal_version_required_by,
    parse_replica_journal, restore_replica_entries, restore_replica_journal,
};
use proptest::prelude::*;

fn encode_entries(entries: &[JournalEntry]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    for entry in entries {
        let line = serde_json::to_string(entry).ok()?;
        out.extend_from_slice(line.as_bytes());
        out.push(b'\n');
    }
    Some(out)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `parse_replica_journal`, `restore_replica_journal`, and `restore_replica_entries`
    /// agree on `ReplicaCursor` (`entries`, `sequence`, `header_version`) across
    /// arbitrary supported journal versions and block/safety audit entries.
    #[test]
    fn replica_parse_and_restore_roundtrip_consistency(
        world_id in "[a-z][a-z0-9-]{1,14}",
        version in 1u32..=MAX_JOURNAL_VERSION,
        block_count in 0usize..=6,
        blocked_flag in any::<bool>(),
        ts_ms in 1_000u64..=2_000_000_000_000,
    ) {
        let Ok(source) = WorldCore::new(&world_id, WorldLimits::default()) else {
            return Err(TestCaseError::fail("WorldCore::new must succeed for valid world_id"));
        };

        // A journal's header version must cover every entry kind it
        // contains (journal.rs upgrade contract): BlockRecorded entries
        // require JOURNAL_VERSION_SAFETY_RECORDS, so the header rises.
        let version = if block_count > 0 {
            version.max(JOURNAL_VERSION_SAFETY_RECORDS)
        } else {
            version
        };
        let mut entries = Vec::with_capacity(1 + block_count);
        entries.push(JournalEntry::Created {
            world_id: world_id.clone(),
            version,
        });
        for i in 0..block_count {
            let value = format!("peer-{i}");
            let entry = JournalEntry::block_recorded(
                "peer",
                value.as_bytes(),
                blocked_flag,
                ts_ms.saturating_add(i as u64),
            );
            prop_assert!(journal_version_required_by(&entry) >= JOURNAL_VERSION_SAFETY_RECORDS);
            prop_assert!(journal_version_required_by(&entry) <= MAX_JOURNAL_VERSION);
            entries.push(entry);
        }

        let Some(bytes) = encode_entries(&entries) else {
            return Err(TestCaseError::fail("JournalEntry serialization must succeed"));
        };

        let parsed = parse_replica_journal(&bytes, &world_id);
        prop_assert!(parsed.is_ok());
        if let Ok(parsed_entries) = parsed {
            prop_assert_eq!(parsed_entries.len(), entries.len());

            let empty_subjects = BTreeSet::new();
            let from_bytes = restore_replica_journal(
                &world_id,
                WorldLimits::default(),
                &bytes,
                source.directory(),
                &empty_subjects,
            );
            let from_entries = restore_replica_entries(
                &world_id,
                WorldLimits::default(),
                parsed_entries,
                source.directory(),
                &empty_subjects,
            );
            prop_assert!(from_bytes.is_ok());
            prop_assert!(from_entries.is_ok());
            if let (Ok(rb), Ok(re)) = (from_bytes, from_entries) {
                prop_assert_eq!(rb.cursor, re.cursor);
                prop_assert_eq!(rb.cursor.entries, entries.len() as u64);
                prop_assert_eq!(rb.cursor.header_version, version);
                prop_assert!(rb.program.is_none());
                prop_assert!(rb.replay.is_empty());
            }
        }
    }

    /// `parse_replica_journal` fails closed on empty journals, missing trailing
    /// newline, unsupported versions (0 or > MAX_JOURNAL_VERSION), wrong world IDs,
    /// and duplicate `Created` headers.
    #[test]
    fn replica_journal_rejects_corrupt_headers_and_boundaries(
        world_id in "[a-z][a-z0-9-]{2,10}",
        other_world in "[a-z][a-z0-9-]{2,10}",
        extra_ver in 1u32..=100,
    ) {
        // Empty bytes rejected
        prop_assert!(parse_replica_journal(b"", &world_id).is_err());

        // Missing trailing newline rejected
        let header = JournalEntry::Created {
            world_id: world_id.clone(),
            version: JOURNAL_VERSION,
        };
        if let Ok(line) = serde_json::to_string(&header) {
            prop_assert!(parse_replica_journal(line.as_bytes(), &world_id).is_err());
        }

        // Version 0 and > MAX_JOURNAL_VERSION rejected
        for bad_ver in [0u32, MAX_JOURNAL_VERSION.saturating_add(extra_ver)] {
            let bad = vec![JournalEntry::Created {
                world_id: world_id.clone(),
                version: bad_ver,
            }];
            if let Some(bytes) = encode_entries(&bad) {
                prop_assert!(parse_replica_journal(&bytes, &world_id).is_err());
            }
        }

        // Wrong world_id rejected
        if other_world != world_id {
            let wrong = vec![JournalEntry::Created {
                world_id: other_world,
                version: JOURNAL_VERSION,
            }];
            if let Some(bytes) = encode_entries(&wrong) {
                prop_assert!(parse_replica_journal(&bytes, &world_id).is_err());
            }
        }

        // Duplicate Created header rejected
        let dup = vec![
            JournalEntry::Created {
                world_id: world_id.clone(),
                version: JOURNAL_VERSION,
            },
            JournalEntry::Created {
                world_id: world_id.clone(),
                version: JOURNAL_VERSION,
            },
        ];
        if let Some(bytes) = encode_entries(&dup) {
            prop_assert!(parse_replica_journal(&bytes, &world_id).is_err());
        }
    }

    /// `journal_version_required_by` returns valid bounded versions (`1..=MAX_JOURNAL_VERSION`)
    /// and `JournalAdminHistory` preserves completeness and empty-event invariants.
    #[test]
    fn journal_version_bounds_and_admin_history_invariants(
        world_id in "[a-z][a-z0-9-]{1,12}",
        version in 1u32..=MAX_JOURNAL_VERSION,
        complete in any::<bool>(),
    ) {
        let created = JournalEntry::Created { world_id, version };
        let req = journal_version_required_by(&created);
        prop_assert!(req >= JOURNAL_VERSION);
        prop_assert!(req <= MAX_JOURNAL_VERSION);

        let history = JournalAdminHistory::new(Vec::new(), complete);
        prop_assert_eq!(history.is_complete(), complete);
        prop_assert!(history.events().is_empty());
        prop_assert!(history.into_events().is_empty());
    }
}
