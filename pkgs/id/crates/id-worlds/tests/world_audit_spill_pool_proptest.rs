//! Property-based tests for [`id_worlds::world::spill_pool`]
//! (`src/world/spill_pool.rs`) (Wave 60 audit, Refs #20785).
//!
//! REMOVED-PREMISE excision (fix-forward r10): the audit-log / OTLP export /
//! grants-replay half of this series was excised. It constructed
//! `world::AuditRecord`, which is `pub(crate)` by design on current main
//! (`pub(crate) struct AuditRecord` in `src/world/actor.rs`, re-exported only
//! `pub(crate)` in `src/world/mod.rs`) with no public constructor, and read its
//! `pub(crate)` fields; landing it would require widening production
//! visibility, which the fix-forward lane never does. The spill_pool half
//! below is unchanged from the published series.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_worlds::world::spill_pool::{
    FAILOVER_REVOKE_REASON, FailoverCause, FailoverPlanError, LeaseAction, PoolMember,
    READER_OBSERVATION_CYCLES, SpillPool,
};
use id_worlds::world::{DO_WRITE_LEASE_HOLDER, JournalEntry, WriteLease};
use proptest::prelude::*;

fn make_eligible_member(
    pool: &mut SpillPool,
    identity: &str,
    replay_position: u64,
    journal_tip: u64,
    max_catch_up_lag: u64,
    healthy: bool,
    holder_count: u32,
) {
    pool.configure(identity);
    for cycle in 0..u64::from(READER_OBSERVATION_CYCLES) {
        let recorded = pool.observe(
            identity,
            cycle,
            true,
            true,
            healthy,
            replay_position,
            journal_tip,
            max_catch_up_lag,
            holder_count,
        );
        assert!(recorded);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn pool_member_observation_window_consecutive_idempotent_and_reset(
        start_cycle in 0u64..=1_000_000,
        tip in 10u64..=10_000,
        max_lag in 0u64..=10,
        lag in 0u64..=10,
        healthy in any::<bool>(),
        holder_count in 0u32..=100,
    ) {
        let mut member = PoolMember::configured("node-a");
        let bounded_lag = lag.min(max_lag);
        let replay = tip - bounded_lag;

        for offset in 0..u64::from(READER_OBSERVATION_CYCLES) {
            let cycle = start_cycle + offset;
            member.observe(cycle, true, true, healthy, replay, tip, max_lag, holder_count);
            // Repeating the same cycle is idempotent on tip_observation_cycles.
            let count_before = member.tip_observation_cycles;
            member.observe(cycle, true, true, healthy, replay, tip, max_lag, holder_count);
            prop_assert_eq!(member.tip_observation_cycles, count_before);
        }

        prop_assert!(member.eligible(tip, max_lag));
        prop_assert_eq!(member.remaining_observation_cycles(), 0);
        prop_assert_eq!(member.lag(), Some(bounded_lag));
        prop_assert_eq!(member.is_caught_up(), bounded_lag == 0);

        // Skipping a cycle resets the observation window to 1 (not eligible).
        let skipped_cycle = start_cycle + u64::from(READER_OBSERVATION_CYCLES) + 1;
        member.observe(
            skipped_cycle,
            true,
            true,
            healthy,
            replay,
            tip,
            max_lag,
            holder_count,
        );
        prop_assert_eq!(member.tip_observation_cycles, 1);
        prop_assert!(!member.eligible(tip, max_lag));
        prop_assert_eq!(
            member.remaining_observation_cycles(),
            READER_OBSERVATION_CYCLES - 1
        );

        // Losing authentication resets the observation window to 0.
        member.observe(
            skipped_cycle + 1,
            false,
            true,
            healthy,
            replay,
            tip,
            max_lag,
            holder_count,
        );
        prop_assert_eq!(member.tip_observation_cycles, 0);
        prop_assert!(!member.eligible(tip, max_lag));
    }

    #[test]
    fn spill_pool_select_successor_respects_total_order_and_expiry_exclusion(
        specs in prop::collection::vec((any::<bool>(), any::<bool>(), 0u32..=5), 1..=5),
        prev_idx in 0usize..5,
        expired_cause in any::<bool>(),
    ) {
        let tip = 50u64;
        let max_lag = 5u64;
        let mut pool = SpillPool::default();
        let mut names = Vec::with_capacity(specs.len());
        for (i, (at_tip, healthy, load)) in specs.iter().enumerate() {
            let name = format!("node-{i}");
            let replay = if *at_tip { tip } else { tip - 2 };
            make_eligible_member(&mut pool, &name, replay, tip, max_lag, *healthy, *load);
            names.push(name);
        }
        let cause = if expired_cause {
            FailoverCause::HolderExpired
        } else {
            FailoverCause::Recovery
        };
        let previous = names.get(prev_idx % names.len()).map(String::as_str);

        let selected = pool.select_successor(tip, max_lag, previous, cause);

        let expected = specs
            .iter()
            .enumerate()
            .filter(|(i, _)| {
                cause != FailoverCause::HolderExpired
                    || Some(names[*i].as_str()) != previous
            })
            .min_by_key(|(i, (at_tip, healthy, load))| {
                (
                    !*at_tip,
                    !*healthy,
                    *load,
                    cause == FailoverCause::HolderExpired
                        || Some(names[*i].as_str()) != previous,
                    names[*i].as_str(),
                )
            })
            .map(|(i, _)| names[i].as_str());

        prop_assert_eq!(selected.map(|m| m.identity.as_str()), expected);
        if cause == FailoverCause::HolderExpired {
            prop_assert_ne!(selected.map(|m| m.identity.as_str()), previous);
        }
    }

    #[test]
    fn spill_pool_plan_and_execute_failover_enforces_fencing_and_terms(
        has_eligible in any::<bool>(),
        now_ms in 10_000u64..=100_000,
        term_ms in 1u64..=60_000,
        replayed_offset in 0u64..=4,
    ) {
        let tip = 100u64;
        let mut pool = SpillPool::default();
        if has_eligible {
            make_eligible_member(&mut pool, "node-next", tip, tip, 2, true, 0);
        }

        // Start from a standing native lease that expired before `now_ms`.
        let mut lease = WriteLease::bootstrap();
        lease
            .apply_revoke(DO_WRITE_LEASE_HOLDER, 1, "handoff", 1)
            .unwrap();
        lease
            .apply_grant("node-old", 2, Some(now_ms - 1), 2)
            .unwrap();

        // While still live, failover is refused.
        prop_assert_eq!(
            pool.plan_failover(&lease, now_ms - 2, tip, 2),
            Err(FailoverPlanError::TermStillLive)
        );

        let plan = pool.plan_failover(&lease, now_ms, tip, 2).unwrap();
        prop_assert!(plan.requires_revoke());
        prop_assert_eq!(plan.pre_grant_tip(), tip);
        let expected_successor = if has_eligible {
            "node-next"
        } else {
            DO_WRITE_LEASE_HOLDER
        };
        prop_assert_eq!(plan.successor(), Some(expected_successor));
        prop_assert_eq!(plan.grant_epoch(), Some(4));
        prop_assert_eq!(
            plan.actions(),
            &[
                LeaseAction::Revoke {
                    former_holder: "node-old".to_owned(),
                    epoch: 3,
                },
                LeaseAction::Grant {
                    holder: expected_successor.to_owned(),
                    epoch: 4,
                },
            ]
        );

        if has_eligible {
            // Native successor requires a non-zero term.
            prop_assert!(plan.execute(&lease, now_ms, 0).is_err());
        }

        let exec = plan.execute(&lease, now_ms, term_ms).unwrap();
        prop_assert_eq!(exec.successor(), expected_successor);
        prop_assert_eq!(exec.grant_epoch(), 4);
        prop_assert_eq!(exec.grant_position(), 4);
        prop_assert!(exec.intermediate_lease().holder.is_none());
        prop_assert_eq!(
            exec.resulting_lease().holder.as_deref(),
            Some(expected_successor)
        );
        prop_assert_eq!(
            exec.resume_ready(exec.grant_position().saturating_sub(2) + replayed_offset),
            exec.grant_position().saturating_sub(2) + replayed_offset >= exec.grant_position()
        );

        let expected_expiry = if has_eligible {
            Some(now_ms + term_ms)
        } else {
            None
        };
        prop_assert_eq!(
            exec.entries(),
            &[
                JournalEntry::LeaseRevoked {
                    former_holder: "node-old".to_owned(),
                    epoch: 3,
                    reason: FAILOVER_REVOKE_REASON.to_owned(),
                    position: 3,
                },
                JournalEntry::LeaseGranted {
                    holder: expected_successor.to_owned(),
                    epoch: 4,
                    expires_at_ms: expected_expiry,
                    position: 4,
                },
            ]
        );
    }
}
