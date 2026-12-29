//! Property-based tests for `id_worlds::world::WorldCore` charter adoption, version monotonicity, and amendments.

use id_caps::constitution::{Charter, Power, Proposal, Tally};
use id_worlds::world::{WorldCore, WorldLimits};
use proptest::prelude::*;

const DAY_MS: u64 = 24 * 60 * 60 * 1000;

fn make_charter(notice_days: u64, delay_days: u64, appeal_levels: u8) -> Charter {
    Charter {
        notice_ms: notice_days.saturating_mul(DAY_MS),
        amendment_delay_ms: delay_days.saturating_mul(DAY_MS),
        appeal_levels,
        ..Charter::default()
    }
}

proptest! {
    #[test]
    fn unadopted_world_always_runs_under_default_charter(
        now_ms in any::<u64>(),
    ) {
        let core_res = WorldCore::new("charter-prop-empty", WorldLimits::default());
        prop_assert!(core_res.is_ok());
        if let Ok(core) = core_res {
            prop_assert_eq!(core.charter_at(now_ms), Charter::default());
        }
    }

    #[test]
    fn first_charter_adoption_is_effective_immediately_and_blocks_second_first_charter(
        t0_days in 10_u64..1_000,
        after_days in 0_u64..100,
        before_days in 1_u64..10,
        appeal_levels in 0_u8..=3_u8,
    ) {
        let t0 = t0_days.saturating_mul(DAY_MS);
        let first = make_charter(1, 2, appeal_levels);
        let core_res = WorldCore::new("charter-prop-first", WorldLimits::default());
        prop_assert!(core_res.is_ok());
        if let Ok(mut core) = core_res {
            let entry_res = core.prepare_first_charter(first.clone(), t0, None);
            prop_assert!(entry_res.is_ok());
            if let Ok(entry) = entry_res {
                prop_assert!(core.apply_charter_adopted(entry, t0).is_ok());
                prop_assert_eq!(core.charter_at(t0.saturating_add(after_days.saturating_mul(DAY_MS))), first.clone());
                prop_assert_eq!(core.charter_at(t0.saturating_sub(before_days.saturating_mul(DAY_MS))), Charter::default());

                // A second prepare_first_charter must be rejected once version > 0.
                prop_assert!(core.prepare_first_charter(first, t0.saturating_add(DAY_MS), None).is_err());
            }
        }
    }

    #[test]
    fn replaying_duplicate_charter_version_is_rejected(
        t0_days in 10_u64..500,
        appeal_levels in 0_u8..=3_u8,
    ) {
        let t0 = t0_days.saturating_mul(DAY_MS);
        let first = make_charter(1, 2, appeal_levels);
        let core_res = WorldCore::new("charter-prop-replay", WorldLimits::default());
        prop_assert!(core_res.is_ok());
        if let Ok(mut core) = core_res {
            let entry_res = core.prepare_first_charter(first.clone(), t0, None);
            prop_assert!(entry_res.is_ok());
            if let Ok(entry) = entry_res {
                let duplicate = entry.clone();
                prop_assert!(core.apply_charter_adopted(entry, t0).is_ok());
                prop_assert!(core.apply_charter_adopted(duplicate, t0).is_err());
                prop_assert_eq!(core.charter_at(t0), first);
            }
        }
    }

    #[test]
    fn amendment_validation_and_delayed_effectiveness(
        t0_days in 10_u64..500,
        initial_appeals in 0_u8..=2_u8,
        amended_appeals in 0_u8..=3_u8,
    ) {
        let t0 = t0_days.saturating_mul(DAY_MS);
        let first = make_charter(1, 2, initial_appeals);
        let next = make_charter(1, 2, amended_appeals);
        let core_res = WorldCore::new("charter-prop-amend", WorldLimits::default());
        prop_assert!(core_res.is_ok());
        if let Ok(mut core) = core_res {
            if let Ok(entry) = core.prepare_first_charter(first.clone(), t0, None) {
                prop_assert!(core.apply_charter_adopted(entry, t0).is_ok());

                let opened_at = t0.saturating_add(DAY_MS);
                let vote_at = opened_at.saturating_add(2 * DAY_MS);
                let passing = Tally {
                    eligible: 10,
                    approve: 9,
                    reject: 0,
                };
                let failing = Tally {
                    eligible: 10,
                    approve: 0,
                    reject: 10,
                };

                // Missing amended charter is refused.
                let missing_body = Proposal {
                    power: Power::AmendCharter,
                    opened_at_ms: opened_at,
                    amended: None,
                };
                prop_assert!(core.prepare_charter_amendment(&missing_body, passing, vote_at, None).is_err());

                // Failing tally is refused.
                let valid_proposal = Proposal {
                    power: Power::AmendCharter,
                    opened_at_ms: opened_at,
                    amended: Some(next.clone()),
                };
                prop_assert!(core.prepare_charter_amendment(&valid_proposal, failing, vote_at, None).is_err());

                // Passing tally after notice_ms adopts next charter after amendment_delay_ms (2 days).
                let amend_entry = core.prepare_charter_amendment(&valid_proposal, passing, vote_at, None);
                prop_assert!(amend_entry.is_ok());
                if let Ok(ae) = amend_entry {
                    prop_assert!(core.apply_charter_adopted(ae, vote_at).is_ok());
                    // Still running under first charter immediately at vote_at (before 2-day delay).
                    prop_assert_eq!(core.charter_at(vote_at), first);
                    // Runs under amended charter once amendment_delay_ms has elapsed.
                    prop_assert_eq!(core.charter_at(vote_at.saturating_add(2 * DAY_MS)), next);
                }
            }
        }
    }
}
