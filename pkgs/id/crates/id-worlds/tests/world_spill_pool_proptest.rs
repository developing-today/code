//! Property-based tests for `id_worlds::world::spill_pool`.

use id_worlds::world::spill_pool::{
    FAILOVER_REVOKE_REASON, FailoverCause, FailoverPlanError, LeaseAction, PoolMember,
    READER_OBSERVATION_CYCLES, SpillPool,
};
use id_worlds::world::{DO_WRITE_LEASE_HOLDER, JournalEntry, WriteLease};
use proptest::prelude::*;

fn observe_consecutive_eligible(
    pool: &mut SpillPool,
    identity: &str,
    start_cycle: u64,
    healthy: bool,
    replay_position: u64,
    journal_tip: u64,
    max_catch_up_lag: u64,
    holder_count: u32,
) {
    for offset in 0..u64::from(READER_OBSERVATION_CYCLES) {
        let cycle = start_cycle.saturating_add(offset);
        pool.observe(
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
    }
}

proptest! {
    #[test]
    fn pool_member_observation_window_progression_and_reset(
        start_cycle in 0u64..10_000,
        tip in 0u64..100_000,
        max_lag in 0u64..1_000,
        lag_delta in 0u64..1_000,
        healthy in any::<bool>(),
        holder_count in 0u32..32,
    ) {
        let lag = lag_delta.min(max_lag).min(tip);
        let replay = tip - lag;
        let mut member = PoolMember::configured("node-a");

        prop_assert_eq!(member.remaining_observation_cycles(), READER_OBSERVATION_CYCLES);
        prop_assert!(!member.eligible(tip, max_lag));

        for step in 0..READER_OBSERVATION_CYCLES {
            let cycle = start_cycle + u64::from(step);
            member.observe(cycle, true, true, healthy, replay, tip, max_lag, holder_count);
            let expected_cycles = step + 1;
            prop_assert_eq!(member.tip_observation_cycles, expected_cycles);
            prop_assert_eq!(
                member.remaining_observation_cycles(),
                READER_OBSERVATION_CYCLES - expected_cycles
            );
            prop_assert_eq!(member.lag(), Some(lag));
            prop_assert_eq!(member.is_caught_up(), replay == tip);
            prop_assert_eq!(
                member.eligible(tip, max_lag),
                expected_cycles >= READER_OBSERVATION_CYCLES
            );
        }

        // Duplicate renewal cycle is idempotent when still within bound.
        let last_cycle = start_cycle + u64::from(READER_OBSERVATION_CYCLES) - 1;
        member.observe(last_cycle, true, true, healthy, replay, tip, max_lag, holder_count);
        prop_assert_eq!(member.tip_observation_cycles, READER_OBSERVATION_CYCLES);
        prop_assert!(member.eligible(tip, max_lag));

        // Dropping reachability resets observation progress immediately.
        member.observe(last_cycle + 1, true, false, healthy, replay, tip, max_lag, holder_count);
        prop_assert_eq!(member.tip_observation_cycles, 0);
        prop_assert_eq!(member.remaining_observation_cycles(), READER_OBSERVATION_CYCLES);
        prop_assert!(!member.eligible(tip, max_lag));
    }

    #[test]
    fn pool_member_replay_ahead_of_tip_has_no_lag_and_is_ineligible(
        tip in 0u64..100_000,
        ahead in 1u64..1_000,
        max_lag in 0u64..1_000,
    ) {
        let mut member = PoolMember::configured("node-ahead");
        member.observe(1, true, true, true, tip + ahead, tip, max_lag, 0);
        prop_assert_eq!(member.lag(), None);
        prop_assert_eq!(member.tip_observation_cycles, 0);
        prop_assert!(!member.is_caught_up());
        prop_assert!(!member.eligible(tip, max_lag));
    }

    #[test]
    fn spill_pool_counts_respect_subset_hierarchy(
        specs in prop::collection::vec(
            (any::<bool>(), any::<bool>(), any::<bool>(), 0u64..=20, 0u8..=12),
            0..=12,
        ),
        tip in 20u64..1_000,
        max_lag in 0u64..=10,
    ) {
        let mut pool = SpillPool::default();
        for (idx, (auth, reach, healthy, lag, cycles)) in specs.into_iter().enumerate() {
            let id = format!("node-{idx:02}");
            pool.configure(id.clone());
            let replay = tip.saturating_sub(lag);
            for c in 0..u64::from(cycles) {
                pool.observe(&id, c + 1, auth, reach, healthy, replay, tip, max_lag, 0);
            }
        }

        let total = pool.len();
        let reachable = pool.reachable_count();
        let healthy = pool.healthy_count();
        let eligible = pool.eligible_count(tip, max_lag);

        prop_assert_eq!(pool.is_empty(), total == 0);
        prop_assert!(reachable <= total);
        prop_assert!(healthy <= reachable);
        prop_assert!(eligible <= reachable);
    }

    #[test]
    fn select_successor_prefers_exact_tip_then_healthy_then_fewest_worlds_then_lexical(
        tip in 10u64..10_000,
        max_lag in 1u64..=10,
        lag_b in 1u64..=10,
        holders_low in 0u32..50,
        holders_extra in 1u32..50,
    ) {
        let effective_lag_b = lag_b.min(max_lag);
        let mut pool = SpillPool::default();
        pool.configure("node-a");
        pool.configure("node-b");
        pool.configure("node-c");

        // node-a: exact tip, healthy, higher holder count.
        observe_consecutive_eligible(&mut pool, "node-a", 1, true, tip, tip, max_lag, holders_low + holders_extra);
        // node-b: lagged (still eligible), healthy, fewer worlds -> loses to exact-tip node-a.
        observe_consecutive_eligible(&mut pool, "node-b", 1, true, tip - effective_lag_b, tip, max_lag, holders_low);
        // node-c: exact tip, unhealthy, fewer worlds -> loses to healthy exact-tip node-a.
        observe_consecutive_eligible(&mut pool, "node-c", 1, false, tip, tip, max_lag, holders_low);

        let picked = pool.select_successor(tip, max_lag, None, FailoverCause::Recovery);
        prop_assert_eq!(picked.map(|m| m.identity.as_str()), Some("node-a"));

        // Under HolderExpired, previous_holder is excluded even if otherwise best.
        let picked_after_expiry = pool.select_successor(
            tip,
            max_lag,
            Some("node-a"),
            FailoverCause::HolderExpired,
        );
        // Between node-b (lagged, healthy) and node-c (exact tip, unhealthy), exact tip wins first.
        prop_assert_eq!(picked_after_expiry.map(|m| m.identity.as_str()), Some("node-c"));
    }

    #[test]
    fn plan_and_execute_failover_preserves_fence_before_grant_and_monotonic_epoch(
        epoch in 1u64..10_000,
        expiry_ms in 1u64..1_000_000,
        extra_elapsed_ms in 0u64..100_000,
        term_ms in 1u64..60_000,
        tip in 1u64..100_000,
        has_eligible_native in any::<bool>(),
    ) {
        let now_ms = expiry_ms + extra_elapsed_ms;
        let lease = WriteLease {
            holder: Some("node-old".to_owned()),
            epoch,
            expires_at_ms: Some(expiry_ms),
            history: Vec::new(),
        };

        let mut pool = SpillPool::default();
        pool.configure("node-old");
        observe_consecutive_eligible(&mut pool, "node-old", 1, true, tip, tip, 5, 0);
        if has_eligible_native {
            pool.configure("node-new");
            observe_consecutive_eligible(&mut pool, "node-new", 1, true, tip, tip, 5, 0);
        }

        let plan = pool
            .plan_failover(&lease, now_ms, tip, 5)
            .map_err(|err| TestCaseError::fail(format!("unexpected plan_failover error: {err}")))?;

        let expected_successor = if has_eligible_native {
            "node-new"
        } else {
            DO_WRITE_LEASE_HOLDER
        };
        prop_assert!(plan.requires_revoke());
        prop_assert_eq!(plan.pre_grant_tip(), tip);
        prop_assert_eq!(plan.successor(), Some(expected_successor));
        prop_assert_eq!(plan.grant_epoch(), Some(epoch + 2));
        prop_assert_eq!(
            plan.actions(),
            &[
                LeaseAction::Revoke {
                    former_holder: "node-old".to_owned(),
                    epoch: epoch + 1,
                },
                LeaseAction::Grant {
                    holder: expected_successor.to_owned(),
                    epoch: epoch + 2,
                },
            ]
        );

        let exec = plan
            .execute(&lease, now_ms, term_ms)
            .map_err(|err| TestCaseError::fail(format!("unexpected execute error: {err}")))?;

        prop_assert_eq!(exec.entries().len(), 2);
        prop_assert_eq!(exec.successor(), expected_successor);
        prop_assert_eq!(exec.grant_epoch(), epoch + 2);
        prop_assert_eq!(exec.grant_position(), 2);
        prop_assert!(!exec.resume_ready(exec.grant_position() - 1));
        prop_assert!(exec.resume_ready(exec.grant_position()));
        prop_assert!(exec.resume_ready(exec.grant_position() + 10));

        // Fence-to-grant intermediate lease has no holder.
        prop_assert_eq!(exec.intermediate_lease().holder.as_deref(), None);
        prop_assert_eq!(exec.intermediate_lease().epoch, epoch + 1);

        // Resulting lease holds successor at grant_epoch with expected expiry.
        prop_assert_eq!(
            exec.resulting_lease().holder.as_deref(),
            Some(expected_successor)
        );
        prop_assert_eq!(exec.resulting_lease().epoch, epoch + 2);
        let expected_expiry = if has_eligible_native {
            Some(now_ms + term_ms)
        } else {
            None
        };
        prop_assert_eq!(exec.resulting_lease().expires_at_ms, expected_expiry);

        // Journal entries match Revoke(term expired) followed by Grant.
        prop_assert!(matches!(
            &exec.entries()[0],
            JournalEntry::LeaseRevoked { former_holder, epoch: rev_ep, reason, position: 1 }
            if former_holder == "node-old" && *rev_ep == epoch + 1 && reason == FAILOVER_REVOKE_REASON
        ), "expected JournalEntry::LeaseRevoked");
        prop_assert!(matches!(
            &exec.entries()[1],
            JournalEntry::LeaseGranted { holder, epoch: gr_ep, expires_at_ms, position: 2 }
            if holder == expected_successor && *gr_ep == epoch + 2 && *expires_at_ms == expected_expiry
        ), "expected JournalEntry::LeaseGranted");
    }

    #[test]
    fn plan_failover_rejects_live_term_and_epoch_overflow(
        epoch in 0u64..10_000,
        now_ms in 0u64..1_000_000,
        remaining_ms in 1u64..100_000,
    ) {
        let pool = SpillPool::default();
        let live_lease = WriteLease {
            holder: Some("node-live".to_owned()),
            epoch,
            expires_at_ms: Some(now_ms + remaining_ms),
            history: Vec::new(),
        };
        prop_assert_eq!(
            pool.plan_failover(&live_lease, now_ms, 10, 5),
            Err(FailoverPlanError::TermStillLive)
        );

        let overflow_lease = WriteLease {
            holder: Some("node-old".to_owned()),
            epoch: u64::MAX - 1,
            expires_at_ms: Some(now_ms),
            history: Vec::new(),
        };
        prop_assert_eq!(
            pool.plan_failover(&overflow_lease, now_ms, 10, 5),
            Err(FailoverPlanError::EpochOverflow)
        );
    }
}
