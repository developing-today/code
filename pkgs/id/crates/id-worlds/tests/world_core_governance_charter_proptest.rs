//! Property-based tests for `WorldCore` charter adoption/amendment lifecycle,
//! journal version requirements, and admission tags (Refs #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_caps::constitution::{Charter, Power, Proposal, Tally};
use id_worlds::world::{
    JOURNAL_VERSION_CONSTITUTION, JournalEntry, WorldCore, WorldLimits,
    journal_version_required_by,
};
use proptest::prelude::*;

const DAY_MS: u64 = 24 * 60 * 60 * 1000;

proptest! {
    #[test]
    fn world_core_first_charter_adopt_and_duplicate_refusal(
        t0 in DAY_MS..(1_000_000 * DAY_MS),
        appeal_levels in 1u8..=5,
        by in prop::option::of("[0-9a-f]{16}"),
    ) {
        let mut core = WorldCore::new("w-charter", WorldLimits::default()).unwrap();
        prop_assert_eq!(core.charter_at(t0), Charter::default());

        let first = Charter {
            notice_ms: DAY_MS,
            amendment_delay_ms: 2 * DAY_MS,
            appeal_levels,
            ..Charter::default()
        };
        let entry = core.prepare_first_charter(first.clone(), t0, by.clone()).unwrap();
        prop_assert!(journal_version_required_by(&entry) >= JOURNAL_VERSION_CONSTITUTION);
        match &entry {
            JournalEntry::CharterAdopted {
                version,
                effective_at_ms,
                ..
            } => {
                prop_assert_eq!(*version, 1);
                prop_assert_eq!(*effective_at_ms, t0);
            }
            other => prop_assert!(false, "expected CharterAdopted, got {other:?}"),
        }

        core.apply_charter_adopted(entry, t0).unwrap();
        prop_assert_eq!(core.charter_at(t0), first.clone());

        // A second first-charter adoption must always be refused.
        prop_assert!(core.prepare_first_charter(first, t0 + 1, by).is_err());
    }

    #[test]
    fn world_core_charter_amendment_delay_and_empty_amendment_refusal(
        t0 in (10 * DAY_MS)..(500_000 * DAY_MS),
        extra_notice_ms in 0u64..DAY_MS,
        new_appeal_levels in 1u8..=5,
    ) {
        let mut core = WorldCore::new("w-amend", WorldLimits::default()).unwrap();
        let first = Charter {
            notice_ms: DAY_MS,
            amendment_delay_ms: 2 * DAY_MS,
            appeal_levels: 1,
            ..Charter::default()
        };
        let first_entry = core.prepare_first_charter(first.clone(), t0, None).unwrap();
        core.apply_charter_adopted(first_entry, t0).unwrap();

        let next = Charter {
            appeal_levels: new_appeal_levels,
            ..first.clone()
        };
        let ratify_at = t0 + DAY_MS + extra_notice_ms;
        let tally = Tally {
            eligible: 10,
            approve: 9,
            reject: 0,
        };

        // Missing amended charter payload must be refused.
        let missing_payload = Proposal {
            power: Power::AmendCharter,
            opened_at_ms: t0,
            amended: None,
        };
        prop_assert!(
            core.prepare_charter_amendment(&missing_payload, tally, ratify_at, None)
                .is_err()
        );

        let proposal = Proposal {
            power: Power::AmendCharter,
            opened_at_ms: t0,
            amended: Some(next.clone()),
        };
        let entry = core
            .prepare_charter_amendment(&proposal, tally, ratify_at, None)
            .unwrap();
        let expected_effective = ratify_at + 2 * DAY_MS;
        match &entry {
            JournalEntry::CharterAdopted {
                version,
                effective_at_ms,
                ..
            } => {
                prop_assert_eq!(*version, 2);
                prop_assert_eq!(*effective_at_ms, expected_effective);
            }
            other => prop_assert!(false, "expected CharterAdopted, got {other:?}"),
        }

        core.apply_charter_adopted(entry, ratify_at).unwrap();
        prop_assert_eq!(core.charter_at(expected_effective - 1), first);
        prop_assert_eq!(core.charter_at(expected_effective), next);
    }

    #[test]
    fn world_core_fresh_world_has_no_subject_tags(
        world_name in "[a-z0-9_-]{1,24}",
        subject in "[a-z0-9_-]{1,24}",
    ) {
        let core = WorldCore::new(&world_name, WorldLimits::default()).unwrap();
        prop_assert!(core.tags_of(&subject).is_empty());
    }
}
