//! Property-based tests for checkpoint parts and membership/governance
//! journal replay contracts (`src/world/core/checkpoint_parts.rs`,
//! `src/world/core/governance_replay.rs`, `id-worlds` audit wave 50, Refs #20785).

use id_worlds::world::{
    JOURNAL_VERSION_CHECKPOINT_PARTS, JOURNAL_VERSION_MEMBERSHIP, JournalEntry,
    MAX_CHECKPOINT_PART_BYTES, MAX_JOURNAL_VERSION, journal_version_required_by,
};
use proptest::prelude::*;

fn arb_subject() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,20}"
}

fn arb_hex_opt() -> impl Strategy<Value = Option<String>> {
    prop::option::of("[0-9a-f]{64}")
}

proptest! {
    #[test]
    fn checkpoint_snapshot_part_roundtrips_and_requires_checkpoint_parts_version(
        sequence in 0u64..100_000,
        part_count in 1u32..64,
        part_offset in 0u32..64,
        bytes in "[a-zA-Z0-9 _.,:;\\-]{0,128}",
    ) {
        let part_index = part_offset % part_count;
        prop_assert!(MAX_CHECKPOINT_PART_BYTES > 0);

        let entry = JournalEntry::CheckpointSnapshotPart {
            sequence,
            part_index,
            part_count,
            bytes,
        };
        let required = journal_version_required_by(&entry);
        prop_assert!(required >= JOURNAL_VERSION_CHECKPOINT_PARTS);
        prop_assert!(required <= MAX_JOURNAL_VERSION);

        let encoded = serde_json::to_string(&entry)
            .map_err(|err| TestCaseError::fail(format!("encode CheckpointSnapshotPart: {err}")))?;
        let decoded: JournalEntry = serde_json::from_str(&encoded)
            .map_err(|err| TestCaseError::fail(format!("decode CheckpointSnapshotPart: {err}")))?;
        prop_assert_eq!(decoded, entry);
    }

    #[test]
    fn checkpoint_event_and_admin_parts_roundtrip_and_preserve_metadata(
        sequence in 0u64..100_000,
        part_count in 1u32..32,
        part_offset in 0u32..32,
    ) {
        let part_index = part_offset % part_count;

        let ev_part = JournalEntry::CheckpointEventsPart {
            sequence,
            part_index,
            part_count,
            events: Vec::new(),
        };
        let admin_part = JournalEntry::CheckpointAdminPart {
            sequence,
            part_index,
            part_count,
            events: Vec::new(),
        };

        for entry in [ev_part, admin_part] {
            let required = journal_version_required_by(&entry);
            prop_assert!(required >= JOURNAL_VERSION_CHECKPOINT_PARTS);
            prop_assert!(required <= MAX_JOURNAL_VERSION);

            let encoded = serde_json::to_string(&entry)
                .map_err(|err| TestCaseError::fail(format!("encode checkpoint part: {err}")))?;
            let decoded: JournalEntry = serde_json::from_str(&encoded)
                .map_err(|err| TestCaseError::fail(format!("decode checkpoint part: {err}")))?;
            prop_assert_eq!(decoded, entry);
        }
    }

    #[test]
    fn membership_expelled_and_admitted_entries_roundtrip_and_require_membership_version(
        subject in arb_subject(),
        by in arb_hex_opt(),
        at_ms in prop::option::of(0u64..2_000_000_000_000),
    ) {
        let expelled = JournalEntry::Expelled {
            subject: subject.clone(),
            by: by.clone(),
            at_ms,
        };
        let admitted = JournalEntry::Admitted { subject, by, at_ms };

        for entry in [expelled, admitted] {
            let required = journal_version_required_by(&entry);
            prop_assert!(required >= JOURNAL_VERSION_MEMBERSHIP);
            prop_assert!(required <= MAX_JOURNAL_VERSION);

            let encoded = serde_json::to_string(&entry)
                .map_err(|err| TestCaseError::fail(format!("encode membership entry: {err}")))?;
            let decoded: JournalEntry = serde_json::from_str(&encoded)
                .map_err(|err| TestCaseError::fail(format!("decode membership entry: {err}")))?;
            prop_assert_eq!(decoded, entry);
        }
    }
}
