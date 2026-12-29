//! Property-based integration tests for `WorldCore` charter adoption and
//! amendment lifecycle (`pkgs/id/crates/id-worlds/src/world/core/charter.rs`).
//!
//! Exercises public `WorldCore::charter_at`, `prepare_first_charter`,
//! `prepare_charter_amendment`, and `apply_charter_adopted` invariants.

use id_caps::constitution::{Charter, Power, Proposal, Tally};
use id_worlds::world::{JournalEntry, WorldCore, WorldLimits};
use proptest::prelude::*;

const DAY_MS: u64 = 24 * 60 * 60 * 1000;

fn valid_charter(appeal_levels: u8, notice_days: u64, delay_days: u64) -> Charter {
    Charter {
        appeal_levels,
        notice_ms: notice_days * DAY_MS,
        amendment_delay_ms: delay_days * DAY_MS,
        ..Charter::default()
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// A freshly constructed world always returns `Charter::default()` at any
    /// timestamp, and adopting a first charter takes effect at `t0` while
    /// refusing any second `prepare_first_charter` call.
    #[test]
    fn first_charter_adopts_at_t0_and_blocks_second_first_charter(
        t0 in 1_u64..=1_000_000_u64,
        probe_before in 0_u64..=1_000_000_u64,
        probe_after_delta in 0_u64..=1_000_000_u64,
        appeal_levels in 1_u8..=4_u8,
    ) {
        let mut core = WorldCore::new("charter-world", WorldLimits::default())
            .map_err(|err| TestCaseError::fail(format!("WorldCore::new: {err}")))?;
        prop_assert_eq!(core.charter_at(t0), Charter::default());

        let first = valid_charter(appeal_levels, 1, 2);
        let entry = core
            .prepare_first_charter(first.clone(), t0, None)
            .map_err(|err| TestCaseError::fail(format!("prepare_first_charter: {err}")))?;
        core.apply_charter_adopted(entry, t0)
            .map_err(|err| TestCaseError::fail(format!("apply_charter_adopted: {err}")))?;

        // At and after `t0`, the adopted charter is in force.
        prop_assert_eq!(core.charter_at(t0), first.clone());
        prop_assert_eq!(core.charter_at(t0.saturating_add(probe_after_delta)), first.clone());

        // Strictly before `t0`, the world falls back to `Charter::default()`.
        if probe_before < t0 {
            prop_assert_eq!(core.charter_at(probe_before), Charter::default());
        }

        // A second first-charter attempt must always be refused.
        prop_assert!(core.prepare_first_charter(first, t0.saturating_add(1), None).is_err());
    }

    /// `apply_charter_adopted` rejects any `JournalEntry::CharterAdopted`
    /// whose version is less than or equal to the latest adopted version, and
    /// rejects non-charter journal entries.
    #[test]
    fn apply_charter_adopted_enforces_strictly_increasing_versions(
        t0 in 1_000_u64..=100_000_u64,
        v1 in 1_u64..=50_u64,
        v2_delta in 1_u64..=50_u64,
        non_monotonic_offset in 0_u64..=50_u64,
    ) {
        let mut core = WorldCore::new("charter-versions", WorldLimits::default())
            .map_err(|err| TestCaseError::fail(format!("WorldCore::new: {err}")))?;

        // Non-charter entry must fail.
        let wrong_entry = JournalEntry::CapsGranted {
            granted: vec!["chat".to_owned()],
        };
        prop_assert!(core.apply_charter_adopted(wrong_entry, t0).is_err());

        let c1 = valid_charter(2, 1, 2);
        let e1 = JournalEntry::CharterAdopted {
            charter: c1.clone(),
            version: v1,
            effective_at_ms: t0,
            by: None,
            at_ms: Some(t0),
        };
        core.apply_charter_adopted(e1, t0)
            .map_err(|err| TestCaseError::fail(format!("apply v1: {err}")))?;
        prop_assert_eq!(core.charter_at(t0), c1);

        // Any version <= v1 must be refused.
        let stale_version = v1.saturating_sub(non_monotonic_offset);
        let stale_entry = JournalEntry::CharterAdopted {
            charter: valid_charter(3, 1, 2),
            version: stale_version,
            effective_at_ms: t0.saturating_add(10),
            by: None,
            at_ms: Some(t0),
        };
        prop_assert!(core.apply_charter_adopted(stale_entry, t0).is_err());

        // Strictly larger version succeeds and takes effect at its effective_at_ms.
        let v2 = v1.saturating_add(v2_delta);
        let c2 = valid_charter(3, 1, 2);
        let t2 = t0.saturating_add(DAY_MS);
        let e2 = JournalEntry::CharterAdopted {
            charter: c2.clone(),
            version: v2,
            effective_at_ms: t2,
            by: None,
            at_ms: Some(t0),
        };
        core.apply_charter_adopted(e2, t0)
            .map_err(|err| TestCaseError::fail(format!("apply v2: {err}")))?;
        prop_assert_eq!(core.charter_at(t2), c2);
    }

    /// A ratified charter amendment becomes effective only after the active
    /// charter's `amendment_delay_ms`, and proposals without `Power::AmendCharter`
    /// or without `amended: Some(_)` are always refused.
    #[test]
    fn charter_amendment_ratification_and_delay_boundary(
        base_appeals in 1_u8..=3_u8,
        new_appeals in 1_u8..=4_u8,
        eligible in 4_u64..=100_u64,
    ) {
        let mut core = WorldCore::new("charter-amend", WorldLimits::default())
            .map_err(|err| TestCaseError::fail(format!("WorldCore::new: {err}")))?;
        let t0 = 100 * DAY_MS;
        let base = valid_charter(base_appeals, 1, 2);
        let first = core
            .prepare_first_charter(base.clone(), t0, None)
            .map_err(|err| TestCaseError::fail(format!("prepare_first_charter: {err}")))?;
        core.apply_charter_adopted(first, t0)
            .map_err(|err| TestCaseError::fail(format!("apply first: {err}")))?;

        let vote_at = t0 + DAY_MS;
        let unanimous = Tally {
            eligible,
            approve: eligible,
            reject: 0,
        };

        // Missing `amended` payload must fail.
        let missing_charter = Proposal {
            power: Power::AmendCharter,
            opened_at_ms: t0,
            amended: None,
        };
        prop_assert!(
            core.prepare_charter_amendment(&missing_charter, unanimous, vote_at, None)
                .is_err()
        );

        // Valid unanimous amendment passes and takes effect at `vote_at + amendment_delay_ms`.
        let next = valid_charter(new_appeals, 1, 2);
        let proposal = Proposal {
            power: Power::AmendCharter,
            opened_at_ms: t0,
            amended: Some(next.clone()),
        };
        let amended_entry = core
            .prepare_charter_amendment(&proposal, unanimous, vote_at, None)
            .map_err(|err| TestCaseError::fail(format!("prepare_charter_amendment: {err}")))?;

        let expected_effective = vote_at + base.amendment_delay_ms;
        if let JournalEntry::CharterAdopted {
            version,
            effective_at_ms,
            ..
        } = &amended_entry
        {
            prop_assert_eq!(*version, 2);
            prop_assert_eq!(*effective_at_ms, expected_effective);
        } else {
            return Err(TestCaseError::fail("expected CharterAdopted entry"));
        }

        core.apply_charter_adopted(amended_entry, vote_at)
            .map_err(|err| TestCaseError::fail(format!("apply amended: {err}")))?;

        // Before the effective timestamp, base charter remains in force; at it, next takes over.
        prop_assert_eq!(core.charter_at(expected_effective - 1), base);
        prop_assert_eq!(core.charter_at(expected_effective), next);
    }

    /// Pending charter adoptions are capped at 8 (`MAX_PENDING_CHARTERS`); a
    /// 9th pending amendment before any earlier one takes effect is refused.
    #[test]
    fn pending_charter_cap_enforced_at_eight(
        extra_delay_ms in 1_u64..=1_000_u64,
    ) {
        let mut core = WorldCore::new("charter-cap", WorldLimits::default())
            .map_err(|err| TestCaseError::fail(format!("WorldCore::new: {err}")))?;
        let t0 = 100 * DAY_MS;
        let base = valid_charter(1, 1, 2);
        let first = core
            .prepare_first_charter(base, t0, None)
            .map_err(|err| TestCaseError::fail(format!("prepare_first_charter: {err}")))?;
        core.apply_charter_adopted(first, t0)
            .map_err(|err| TestCaseError::fail(format!("apply first: {err}")))?;

        let vote_at = t0 + DAY_MS;
        let tally = Tally {
            eligible: 10,
            approve: 10,
            reject: 0,
        };

        // Schedule 8 strictly later pending adoptions directly.
        for idx in 1_u64..=8_u64 {
            let entry = JournalEntry::CharterAdopted {
                charter: valid_charter(2, 1, 2),
                version: 1 + idx,
                effective_at_ms: vote_at + idx * extra_delay_ms + DAY_MS,
                by: None,
                at_ms: Some(vote_at),
            };
            core.apply_charter_adopted(entry, vote_at)
                .map_err(|err| TestCaseError::fail(format!("apply pending {idx}: {err}")))?;
        }

        let ninth = Proposal {
            power: Power::AmendCharter,
            opened_at_ms: t0,
            amended: Some(valid_charter(3, 1, 2)),
        };
        prop_assert!(
            core.prepare_charter_amendment(&ninth, tally, vote_at, None)
                .is_err()
        );
    }
}
