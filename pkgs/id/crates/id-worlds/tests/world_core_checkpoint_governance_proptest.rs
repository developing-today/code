//! Property-based tests for `world::core::checkpoint_parts` and `world::core::governance_replay` (Refs #20785).

use id_worlds::world::{
    JOURNAL_VERSION_ADMISSION_LOCKS, JOURNAL_VERSION_CHECKPOINT_PARTS, JOURNAL_VERSION_MEMBERSHIP,
    JournalEntry, WorldCore, WorldEvent, WorldEventKind, WorldLimits, journal_version_required_by,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn governance_replay_expulsion_admission_and_tag_roundtrip(
        subject in "[a-z0-9_-]{1,24}",
        tag in "[a-z0-9_-]{1,16}",
        at_ms in any::<u64>(),
    ) {
        let entries_expelled = vec![
            JournalEntry::Created {
                world_id: "w-gov".to_owned(),
                version: JOURNAL_VERSION_ADMISSION_LOCKS,
            },
            JournalEntry::Expelled {
                subject: subject.clone(),
                by: None,
                at_ms: Some(at_ms),
            },
            JournalEntry::TagAdded {
                subject: subject.clone(),
                tag: tag.clone(),
                by: None,
                at_ms: Some(at_ms),
            },
        ];

        let restored_expelled = match WorldCore::restore("w-gov", WorldLimits::default(), entries_expelled) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("restore expelled subject with tag: {err}"))),
        };
        prop_assert!(restored_expelled.core.is_expelled(&subject));
        prop_assert!(restored_expelled.core.tags_of(&subject).contains(&tag));

        let entries_admitted = vec![
            JournalEntry::Created {
                world_id: "w-gov".to_owned(),
                version: JOURNAL_VERSION_ADMISSION_LOCKS,
            },
            JournalEntry::Expelled {
                subject: subject.clone(),
                by: None,
                at_ms: Some(at_ms),
            },
            JournalEntry::TagAdded {
                subject: subject.clone(),
                tag: tag.clone(),
                by: None,
                at_ms: Some(at_ms),
            },
            JournalEntry::Admitted {
                subject: subject.clone(),
                by: None,
                at_ms: Some(at_ms.saturating_add(1)),
            },
            JournalEntry::TagRemoved {
                subject: subject.clone(),
                tag: tag.clone(),
                by: None,
                at_ms: Some(at_ms.saturating_add(1)),
            },
        ];

        let restored_admitted = match WorldCore::restore("w-gov", WorldLimits::default(), entries_admitted) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("restore re-admitted subject: {err}"))),
        };
        prop_assert!(!restored_admitted.core.is_expelled(&subject));
        prop_assert!(restored_admitted.core.tags_of(&subject).is_empty());

        // Admitting a subject that was never expelled must be rejected during replay.
        let bad_admit = vec![
            JournalEntry::Created {
                world_id: "w-gov".to_owned(),
                version: JOURNAL_VERSION_MEMBERSHIP,
            },
            JournalEntry::Admitted {
                subject,
                by: None,
                at_ms: None,
            },
        ];
        prop_assert!(WorldCore::restore("w-gov", WorldLimits::default(), bad_admit).is_err());
    }

    #[test]
    fn checkpoint_parts_malformed_and_orphaned_streams_fail_closed(
        sequence in 1u64..=10_000,
        part_count in 2u32..=8,
        payload in "[a-zA-Z0-9 _-]{0,64}",
    ) {
        // 1. Zero part_count is invalid.
        let zero_count = vec![
            JournalEntry::Created {
                world_id: "w-ckpt".to_owned(),
                version: JOURNAL_VERSION_CHECKPOINT_PARTS,
            },
            JournalEntry::CheckpointSnapshotPart {
                sequence,
                part_index: 0,
                part_count: 0,
                bytes: payload.clone(),
            },
        ];
        prop_assert!(WorldCore::restore("w-ckpt", WorldLimits::default(), zero_count).is_err());

        // 2. Out-of-order first part (part_index = 1 instead of 0) is rejected.
        let out_of_order = vec![
            JournalEntry::Created {
                world_id: "w-ckpt".to_owned(),
                version: JOURNAL_VERSION_CHECKPOINT_PARTS,
            },
            JournalEntry::CheckpointSnapshotPart {
                sequence,
                part_index: 1,
                part_count,
                bytes: payload.clone(),
            },
        ];
        prop_assert!(WorldCore::restore("w-ckpt", WorldLimits::default(), out_of_order).is_err());

        // 3. Orphaned trailing checkpoint parts without a concluding Checkpoint entry fail closed.
        let orphaned = vec![
            JournalEntry::Created {
                world_id: "w-ckpt".to_owned(),
                version: JOURNAL_VERSION_CHECKPOINT_PARTS,
            },
            JournalEntry::CheckpointSnapshotPart {
                sequence,
                part_index: 0,
                part_count: 1,
                bytes: payload,
            },
        ];
        prop_assert!(WorldCore::restore("w-ckpt", WorldLimits::default(), orphaned).is_err());
    }

    #[test]
    fn checkpoint_parts_and_membership_entries_serde_and_version_invariants(
        sequence in 1u64..=50_000,
        part_index in 0u32..=16,
        part_count in 1u32..=32,
        bytes in r"\PC{0,64}",
        participant_id in 1u64..=1_000,
        chat_text in "[a-zA-Z0-9 ]{0,32}",
        subject in "[a-z0-9_-]{1,24}",
    ) {
        let ev = WorldEvent {
            sequence,
            participant_id,
            kind: WorldEventKind::Chat(chat_text),
        };
        let ckpt_entries = [
            JournalEntry::CheckpointSnapshotPart {
                sequence,
                part_index,
                part_count,
                bytes,
            },
            JournalEntry::CheckpointEventsPart {
                sequence,
                part_index,
                part_count,
                events: vec![ev.clone()],
            },
            JournalEntry::CheckpointAdminPart {
                sequence,
                part_index,
                part_count,
                events: vec![ev],
            },
        ];
        for entry in &ckpt_entries {
            prop_assert!(journal_version_required_by(entry) >= JOURNAL_VERSION_CHECKPOINT_PARTS);
            let encoded = match serde_json::to_string(entry) {
                Ok(v) => v,
                Err(err) => return Err(TestCaseError::fail(format!("serialize checkpoint part: {err}"))),
            };
            let decoded: JournalEntry = match serde_json::from_str(&encoded) {
                Ok(v) => v,
                Err(err) => return Err(TestCaseError::fail(format!("deserialize checkpoint part: {err}"))),
            };
            prop_assert_eq!(&decoded, entry);
        }

        let gov_entries = [
            JournalEntry::Expelled {
                subject: subject.clone(),
                by: None,
                at_ms: Some(sequence),
            },
            JournalEntry::Admitted {
                subject,
                by: None,
                at_ms: Some(sequence),
            },
        ];
        for entry in &gov_entries {
            prop_assert!(journal_version_required_by(entry) >= JOURNAL_VERSION_MEMBERSHIP);
            let encoded = match serde_json::to_string(entry) {
                Ok(v) => v,
                Err(err) => return Err(TestCaseError::fail(format!("serialize governance entry: {err}"))),
            };
            let decoded: JournalEntry = match serde_json::from_str(&encoded) {
                Ok(v) => v,
                Err(err) => return Err(TestCaseError::fail(format!("deserialize governance entry: {err}"))),
            };
            prop_assert_eq!(&decoded, entry);
        }
    }
}
