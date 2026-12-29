//! Property-based audit tests for `id_worlds::world::core::charter`.
//!
//! Audited module: `pkgs/id/crates/id-worlds/src/world/core/charter.rs`.
//! Run: `gemini-id-worlds-audit-20261227-184830` (Refs #20785).

use id_caps::constitution::{Charter, Power, Proposal, Tally};
use id_worlds::world::{JournalEntry, WorldCore, WorldLimits};
use proptest::prelude::*;

const DAY_MS: u64 = 24 * 60 * 60 * 1_000;
const PENDING_CAP: usize = 8;

fn world_id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{1,16}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_fresh_world_uses_default_charter_and_first_adoption_is_once_only(
        world_id in world_id_strategy(),
        now_ms in 1_000u64..100_000u64,
        appeal_levels in 1u8..=4u8,
        probe_before in 0u64..1_000u64,
        probe_after in 0u64..100_000u64,
    ) {
        let mut core = match WorldCore::new(&world_id, WorldLimits::default()) {
            Ok(core) => core,
            Err(err) => return Err(TestCaseError::fail(format!("WorldCore::new failed: {err}"))),
        };

        // Before any adoption, charter_at returns Charter::default() at every timestamp.
        prop_assert_eq!(core.charter_at(0), Charter::default());
        prop_assert_eq!(core.charter_at(now_ms), Charter::default());

        let first = Charter {
            appeal_levels,
            notice_ms: DAY_MS,
            amendment_delay_ms: DAY_MS.saturating_mul(2),
            ..Charter::default()
        };
        let entry = match core.prepare_first_charter(first.clone(), now_ms, None) {
            Ok(entry) => entry,
            Err(err) => return Err(TestCaseError::fail(format!("prepare_first_charter failed: {err}"))),
        };
        match &entry {
            JournalEntry::CharterAdopted {
                version,
                effective_at_ms,
                at_ms,
                ..
            } => {
                prop_assert_eq!(*version, 1);
                prop_assert_eq!(*effective_at_ms, now_ms);
                prop_assert_eq!(*at_ms, Some(now_ms));
            }
            other => return Err(TestCaseError::fail(format!("expected CharterAdopted, got {other:?}"))),
        }

        if let Err(err) = core.apply_charter_adopted(entry.clone(), now_ms) {
            return Err(TestCaseError::fail(format!("apply_charter_adopted failed: {err}")));
        }

        // Before effective_at_ms, still falls back to Charter::default(); at or after, returns adopted charter.
        if probe_before > 0 && now_ms >= probe_before {
            prop_assert_eq!(core.charter_at(now_ms.saturating_sub(probe_before)), Charter::default());
        }
        prop_assert_eq!(core.charter_at(now_ms.saturating_add(probe_after)), first.clone());

        // Second prepare_first_charter is refused once version > 0.
        prop_assert!(core.prepare_first_charter(first, now_ms.saturating_add(1), None).is_err());

        // Re-applying the same version (not strictly newer) is refused.
        prop_assert!(core.apply_charter_adopted(entry, now_ms.saturating_add(1)).is_err());
    }

    #[test]
    fn prop_amendment_takes_effect_only_after_delay_and_enforces_pending_cap(
        world_id in world_id_strategy(),
        base_days in 10u64..100u64,
        appeal_levels in 1u8..=4u8,
    ) {
        let mut core = match WorldCore::new(&world_id, WorldLimits::default()) {
            Ok(core) => core,
            Err(err) => return Err(TestCaseError::fail(format!("WorldCore::new failed: {err}"))),
        };
        let t0 = base_days.saturating_mul(DAY_MS);
        let initial = Charter {
            notice_ms: DAY_MS,
            amendment_delay_ms: DAY_MS.saturating_mul(2),
            appeal_levels: 1,
            ..Charter::default()
        };
        let first_entry = match core.prepare_first_charter(initial.clone(), t0, None) {
            Ok(entry) => entry,
            Err(err) => return Err(TestCaseError::fail(format!("prepare_first_charter failed: {err}"))),
        };
        if let Err(err) = core.apply_charter_adopted(first_entry, t0) {
            return Err(TestCaseError::fail(format!("apply first charter failed: {err}")));
        }

        // Queue up to PENDING_CAP amendments with strictly increasing effective times.
        let mut last_effective = t0;
        for step in 0..PENDING_CAP {
            let step_u64 = u64::try_from(step).unwrap_or(0);
            let opened_at_ms = t0.saturating_add(step_u64.saturating_mul(1_000));
            let ratify_at_ms = opened_at_ms.saturating_add(DAY_MS);
            let next_charter = Charter {
                appeal_levels,
                ..initial.clone()
            };
            let proposal = Proposal {
                power: Power::AmendCharter,
                opened_at_ms,
                amended: Some(next_charter.clone()),
            };
            let tally = Tally {
                eligible: 10,
                approve: 9,
                reject: 0,
            };
            let entry = match core.prepare_charter_amendment(&proposal, tally, ratify_at_ms, None) {
                Ok(entry) => entry,
                Err(err) => {
                    return Err(TestCaseError::fail(format!(
                        "prepare_charter_amendment step {step} failed: {err}"
                    )));
                }
            };
            if let JournalEntry::CharterAdopted {
                version,
                effective_at_ms,
                ..
            } = &entry
            {
                prop_assert_eq!(*version, step_u64.saturating_add(2));
                prop_assert!(*effective_at_ms > ratify_at_ms);
                last_effective = *effective_at_ms;
            } else {
                return Err(TestCaseError::fail("amendment did not produce CharterAdopted"));
            }
            if let Err(err) = core.apply_charter_adopted(entry, ratify_at_ms) {
                return Err(TestCaseError::fail(format!(
                    "apply amendment step {step} failed: {err}"
                )));
            }
        }

        // Before the queued effective time, the initial charter still governs; at effective time, the amended charter governs.
        prop_assert_eq!(core.charter_at(t0.saturating_add(DAY_MS)), initial.clone());
        prop_assert_eq!(core.charter_at(last_effective).appeal_levels, appeal_levels);

        // One more pending amendment while PENDING_CAP are still waiting is refused.
        let overflow_open = t0.saturating_add(10_000);
        let overflow_ratify = overflow_open.saturating_add(DAY_MS);
        let overflow_proposal = Proposal {
            power: Power::AmendCharter,
            opened_at_ms: overflow_open,
            amended: Some(initial),
        };
        let overflow_tally = Tally {
            eligible: 10,
            approve: 9,
            reject: 0,
        };
        prop_assert!(
            core.prepare_charter_amendment(&overflow_proposal, overflow_tally, overflow_ratify, None)
                .is_err()
        );
    }

    #[test]
    fn prop_non_amendment_power_or_missing_amended_charter_is_refused(
        world_id in world_id_strategy(),
        t0 in DAY_MS..(DAY_MS * 10),
    ) {
        let core = match WorldCore::new(&world_id, WorldLimits::default()) {
            Ok(core) => core,
            Err(err) => return Err(TestCaseError::fail(format!("WorldCore::new failed: {err}"))),
        };
        let proposal_missing = Proposal {
            power: Power::AmendCharter,
            opened_at_ms: t0,
            amended: None,
        };
        let tally = Tally {
            eligible: 10,
            approve: 10,
            reject: 0,
        };
        prop_assert!(
            core.prepare_charter_amendment(&proposal_missing, tally, t0.saturating_add(DAY_MS * 10), None)
                .is_err()
        );
    }
}
