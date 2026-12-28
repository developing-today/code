//! Property-based tests for `world::core::charter` and
//! `world::core::checkpoint_parts` public `WorldCore` and `JournalEntry`
//! contracts.
//!
//! ABI scope: host-side native Rust property test exercising world charter
//! adoption/amendment timelines and checkpoint-part journal serialization
//! in-process. Does not export or invoke Wasm32 guest `plaza_*`
//! (`../../../examples/roc-world/ABI.md`), browser Wasm32 `web_*`
//! (`../../../examples/roc-web-wasm/ABI.md`), or native `x64musl` stdio
//! (`../../../examples/roc-stdio/platform.roc`) FFI symbols directly.

use id_caps::constitution::{Charter, Power, Proposal, Tally};
use id_worlds::world::{
    JOURNAL_VERSION_CHECKPOINT_PARTS, JOURNAL_VERSION_CONSTITUTION, JournalEntry,
    MAX_JOURNAL_VERSION, WorldCore, WorldLimits, journal_version_required_by,
};
use proptest::prelude::*;

const DAY_MS: u64 = 24 * 60 * 60 * 1000;

fn valid_charter_strategy() -> impl Strategy<Value = Charter> {
    (1u64..=7u64, 1u64..=14u64, 1u8..=4u8).prop_map(|(notice_days, delay_days, appeal_levels)| {
        Charter {
            notice_ms: notice_days.saturating_mul(DAY_MS),
            amendment_delay_ms: delay_days.saturating_mul(DAY_MS),
            appeal_levels,
            ..Charter::default()
        }
    })
}

proptest! {
    #[test]
    fn prop_charter_adopted_journal_roundtrip_and_version(
        charter in valid_charter_strategy(),
        version in 1u64..=10_000u64,
        effective_at_ms in 1_000_000u64..=10_000_000_000u64,
        at_ms in prop::option::of(1_000_000u64..=10_000_000_000u64),
    ) {
        let entry = JournalEntry::CharterAdopted {
            charter,
            version,
            effective_at_ms,
            by: None,
            at_ms,
        };
        let req_ver = journal_version_required_by(&entry);
        prop_assert_eq!(req_ver, JOURNAL_VERSION_CONSTITUTION);
        prop_assert!(req_ver <= MAX_JOURNAL_VERSION);

        let encoded = serde_json::to_value(&entry);
        prop_assert!(encoded.is_ok());
        if let Ok(val) = encoded {
            let decoded: Result<JournalEntry, _> = serde_json::from_value(val);
            prop_assert!(decoded.is_ok());
            if let Ok(back) = decoded {
                prop_assert_eq!(back, entry);
            }
        }
    }

    #[test]
    fn prop_first_charter_adoption_is_one_shot_and_effective_immediately(
        first in valid_charter_strategy(),
        second in valid_charter_strategy(),
        t0 in (100u64..=5_000u64).prop_map(|d| d.saturating_mul(DAY_MS)),
    ) {
        let core_res = WorldCore::new("charter-first-prop", WorldLimits::default());
        prop_assert!(core_res.is_ok());
        let Ok(mut core) = core_res else {
            return Ok(());
        };

        prop_assert_eq!(core.charter_at(t0), Charter::default());

        let prepared = core.prepare_first_charter(first.clone(), t0, None);
        prop_assert!(prepared.is_ok());
        let Ok(entry) = prepared else {
            return Ok(());
        };
        prop_assert!(matches!(
            &entry,
            JournalEntry::CharterAdopted {
                version: 1,
                effective_at_ms,
                ..
            } if *effective_at_ms == t0
        ), "assertion failed");

        prop_assert!(core.apply_charter_adopted(entry, t0).is_ok());
        prop_assert_eq!(core.charter_at(t0), first);
        prop_assert!(core.prepare_first_charter(second, t0, None).is_err());
    }

    #[test]
    fn prop_charter_amendment_respects_delay_and_supersedes_at_effective_ms(
        notice_days in 1u64..=5u64,
        delay_days in 1u64..=7u64,
        new_appeal_levels in 1u8..=4u8,
    ) {
        let core_res = WorldCore::new("charter-amend-prop", WorldLimits::default());
        prop_assert!(core_res.is_ok());
        let Ok(mut core) = core_res else {
            return Ok(());
        };

        let t0 = 1_000u64.saturating_mul(DAY_MS);
        let notice_ms = notice_days.saturating_mul(DAY_MS);
        let delay_ms = delay_days.saturating_mul(DAY_MS);
        let first = Charter {
            notice_ms,
            amendment_delay_ms: delay_ms,
            ..Charter::default()
        };
        let amended = Charter {
            appeal_levels: new_appeal_levels,
            ..first.clone()
        };

        let Ok(first_entry) = core.prepare_first_charter(first.clone(), t0, None) else {
            prop_assert!(false, "prepare_first_charter failed");
            return Ok(());
        };
        prop_assert!(core.apply_charter_adopted(first_entry, t0).is_ok());

        let now = t0.saturating_add(notice_ms);
        let proposal = Proposal {
            power: Power::AmendCharter,
            opened_at_ms: t0,
            amended: Some(amended.clone()),
        };
        let tally = Tally {
            eligible: 10,
            approve: 9,
            reject: 0,
        };
        let amend_res = core.prepare_charter_amendment(&proposal, tally, now, None);
        prop_assert!(amend_res.is_ok());
        let Ok(amend_entry) = amend_res else {
            return Ok(());
        };

        let expected_effective = now.saturating_add(delay_ms);
        prop_assert!(matches!(
            &amend_entry,
            JournalEntry::CharterAdopted {
                version: 2,
                effective_at_ms,
                ..
            } if *effective_at_ms == expected_effective
        ), "assertion failed");
        prop_assert!(core.apply_charter_adopted(amend_entry, now).is_ok());
        prop_assert_eq!(core.charter_at(now), first);
        prop_assert_eq!(core.charter_at(expected_effective), amended);
    }

    #[test]
    fn prop_checkpoint_snapshot_part_journal_roundtrip_and_version(
        sequence in any::<u64>(),
        part_count in 1u32..=64u32,
        offset in 0u32..=63u32,
        bytes in "[a-zA-Z0-9 _\\-\u{00E9}\u{2603}]{0,128}",
    ) {
        let part_index = offset % part_count;
        let entry = JournalEntry::CheckpointSnapshotPart {
            sequence,
            part_index,
            part_count,
            bytes,
        };
        let req_ver = journal_version_required_by(&entry);
        prop_assert_eq!(req_ver, JOURNAL_VERSION_CHECKPOINT_PARTS);
        prop_assert!(req_ver <= MAX_JOURNAL_VERSION);

        let encoded = serde_json::to_value(&entry);
        prop_assert!(encoded.is_ok());
        if let Ok(val) = encoded {
            let decoded: Result<JournalEntry, _> = serde_json::from_value(val);
            prop_assert!(decoded.is_ok());
            if let Ok(back) = decoded {
                prop_assert_eq!(back, entry);
            }
        }
    }

    #[test]
    fn prop_checkpoint_events_and_admin_parts_roundtrip_and_version(
        sequence in any::<u64>(),
        part_count in 1u32..=32u32,
        offset in 0u32..=31u32,
    ) {
        let part_index = offset % part_count;
        let retained = JournalEntry::CheckpointEventsPart {
            sequence,
            part_index,
            part_count,
            events: Vec::new(),
        };
        let admin = JournalEntry::CheckpointAdminPart {
            sequence,
            part_index,
            part_count,
            events: Vec::new(),
        };

        for entry in [retained, admin] {
            let req_ver = journal_version_required_by(&entry);
            prop_assert_eq!(req_ver, JOURNAL_VERSION_CHECKPOINT_PARTS);
            prop_assert!(req_ver <= MAX_JOURNAL_VERSION);

            let encoded = serde_json::to_value(&entry);
            prop_assert!(encoded.is_ok());
            if let Ok(val) = encoded {
                let decoded: Result<JournalEntry, _> = serde_json::from_value(val);
                prop_assert!(decoded.is_ok());
                if let Ok(back) = decoded {
                    prop_assert_eq!(back, entry);
                }
            }
        }
    }
}
