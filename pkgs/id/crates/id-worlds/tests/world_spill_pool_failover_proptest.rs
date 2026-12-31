//! Property-based tests for `id_worlds::world::spill_pool` reader observation
//! windows, deterministic successor ranking, failover planning, and JSON
//! serialization round-trips.

use id_worlds::world::spill_pool::{
    FailoverCause, FailoverPlanError, LeaseAction, PoolMember, READER_OBSERVATION_CYCLES,
    SpillPool,
};
use id_worlds::world::{DO_WRITE_LEASE_HOLDER, WriteLease};
use proptest::prelude::*;

fn make_eligible(
    pool: &mut SpillPool,
    identity: &str,
    replay_position: u64,
    journal_tip: u64,
    max_catch_up_lag: u64,
    healthy: bool,
    holder_count: u32,
) {
    pool.configure(identity);
    for cycle in 1..=u64::from(READER_OBSERVATION_CYCLES) {
        let _ = pool.observe(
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
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn pool_member_observation_window_and_reset_invariants(
        start_cycle in 0_u64..1000_u64,
        journal_tip in 10_u64..10_000_u64,
        max_lag in 0_u64..20_u64,
        lag_within in 0_u64..20_u64,
        healthy in any::<bool>(),
        holder_count in 0_u32..50_u32,
    ) {
        let actual_lag = lag_within.min(max_lag).min(journal_tip);
        let replay_pos = journal_tip.saturating_sub(actual_lag);
        let mut member = PoolMember::configured("node-a");

        for step in 0..u64::from(READER_OBSERVATION_CYCLES) {
            let cycle = start_cycle.saturating_add(step);
            member.observe(
                cycle,
                true,
                true,
                healthy,
                replay_pos,
                journal_tip,
                max_lag,
                holder_count,
            );
            let expected_cycles = u8::try_from(step.saturating_add(1))
                .unwrap_or(READER_OBSERVATION_CYCLES)
                .min(READER_OBSERVATION_CYCLES);
            prop_assert_eq!(member.tip_observation_cycles, expected_cycles);
            prop_assert_eq!(
                member.remaining_observation_cycles(),
                READER_OBSERVATION_CYCLES.saturating_sub(expected_cycles)
            );
            prop_assert_eq!(member.lag(), Some(actual_lag));
            prop_assert_eq!(member.is_caught_up(), actual_lag == 0);
        }

        prop_assert!(member.eligible(journal_tip, max_lag));
        prop_assert_eq!(member.remaining_observation_cycles(), 0);

        // Duplicate renewal cycle is idempotent.
        let last_cycle = start_cycle.saturating_add(u64::from(READER_OBSERVATION_CYCLES).saturating_sub(1));
        member.observe(
            last_cycle,
            true,
            true,
            healthy,
            replay_pos,
            journal_tip,
            max_lag,
            holder_count,
        );
        prop_assert_eq!(member.tip_observation_cycles, READER_OBSERVATION_CYCLES);

        // Skipped renewal cycle restarts streak at 1.
        member.observe(
            last_cycle.saturating_add(2),
            true,
            true,
            healthy,
            replay_pos,
            journal_tip,
            max_lag,
            holder_count,
        );
        prop_assert_eq!(member.tip_observation_cycles, 1);
        prop_assert!(!member.eligible(journal_tip, max_lag));

        // Unauthenticated or unreachable observation resets streak to 0.
        member.observe(
            last_cycle.saturating_add(3),
            false,
            true,
            healthy,
            replay_pos,
            journal_tip,
            max_lag,
            holder_count,
        );
        prop_assert_eq!(member.tip_observation_cycles, 0);
        prop_assert!(!member.eligible(journal_tip, max_lag));
    }

    #[test]
    fn spill_pool_successor_selection_ordering_and_cause_rules(
        journal_tip in 20_u64..1000_u64,
        max_lag in 1_u64..15_u64,
        count_a in 0_u32..10_u32,
        count_b in 0_u32..10_u32,
        healthy_a in any::<bool>(),
        healthy_b in any::<bool>(),
        at_tip_a in any::<bool>(),
        at_tip_b in any::<bool>(),
    ) {
        let mut pool = SpillPool::default();
        let pos_a = if at_tip_a { journal_tip } else { journal_tip.saturating_sub(1) };
        let pos_b = if at_tip_b { journal_tip } else { journal_tip.saturating_sub(1) };

        make_eligible(&mut pool, "host-a", pos_a, journal_tip, max_lag, healthy_a, count_a);
        make_eligible(&mut pool, "host-b", pos_b, journal_tip, max_lag, healthy_b, count_b);
        prop_assert_eq!(pool.eligible_count(journal_tip, max_lag), 2);

        // Under HolderExpired, previous_holder "host-a" must never be chosen.
        let expired_pick = pool.select_successor(
            journal_tip,
            max_lag,
            Some("host-a"),
            FailoverCause::HolderExpired,
        );
        prop_assert_eq!(expired_pick.map(|m| m.identity.as_str()), Some("host-b"));

        // Under Recovery with exact tie on (at_tip, healthy, holder_count),
        // previous_holder "host-b" wins via stickiness even though "host-a" < "host-b".
        if at_tip_a == at_tip_b && healthy_a == healthy_b && count_a == count_b {
            let sticky_pick = pool.select_successor(
                journal_tip,
                max_lag,
                Some("host-b"),
                FailoverCause::Recovery,
            );
            prop_assert_eq!(sticky_pick.map(|m| m.identity.as_str()), Some("host-b"));
        }

        // Exact tip strictly beats lagging candidate regardless of health/load.
        if at_tip_a != at_tip_b {
            let pick = pool.select_successor(journal_tip, max_lag, None, FailoverCause::Recovery);
            let expected = if at_tip_a { "host-a" } else { "host-b" };
            prop_assert_eq!(pick.map(|m| m.identity.as_str()), Some(expected));
        }
    }

    #[test]
    fn plan_failover_enforces_term_expiry_fence_before_grant_and_do_fallback(
        epoch in 0_u64..10_000_u64,
        expires_at_ms in 100_u64..50_000_u64,
        delta_before in 1_u64..100_u64,
        delta_after in 0_u64..1000_u64,
        journal_tip in 0_u64..1000_u64,
        has_eligible in any::<bool>(),
    ) {
        let mut pool = SpillPool::default();
        if has_eligible {
            make_eligible(&mut pool, "host-next", journal_tip, journal_tip, 5, true, 0);
        }

        let live_lease = WriteLease {
            holder: Some("host-old".to_owned()),
            epoch,
            expires_at_ms: Some(expires_at_ms),
            history: Vec::new(),
        };

        // Live term refuses failover planning.
        let before_ms = expires_at_ms.saturating_sub(delta_before);
        if before_ms < expires_at_ms {
            prop_assert_eq!(
                pool.plan_failover(&live_lease, before_ms, journal_tip, 5),
                Err(FailoverPlanError::TermStillLive)
            );
        }

        // Expired term produces Revoke(epoch+1) followed by Grant(epoch+2).
        let after_ms = expires_at_ms.saturating_add(delta_after);
        let plan_res = pool.plan_failover(&live_lease, after_ms, journal_tip, 5);
        prop_assert!(plan_res.is_ok());
        if let Ok(plan) = plan_res {
            prop_assert!(plan.requires_revoke());
            prop_assert_eq!(plan.pre_grant_tip(), journal_tip);
            let expected_successor = if has_eligible {
                "host-next"
            } else {
                DO_WRITE_LEASE_HOLDER
            };
            prop_assert_eq!(plan.successor(), Some(expected_successor));
            prop_assert_eq!(plan.grant_epoch(), Some(epoch.saturating_add(2)));
            prop_assert_eq!(
                plan.actions(),
                &[
                    LeaseAction::Revoke {
                        former_holder: "host-old".to_owned(),
                        epoch: epoch.saturating_add(1),
                    },
                    LeaseAction::Grant {
                        holder: expected_successor.to_owned(),
                        epoch: epoch.saturating_add(2),
                    },
                ]
            );
        }

        // Overflowing epoch fails closed with EpochOverflow.
        let overflow_lease = WriteLease {
            holder: Some("host-old".to_owned()),
            epoch: u64::MAX - 1,
            expires_at_ms: Some(expires_at_ms),
            history: Vec::new(),
        };
        prop_assert_eq!(
            pool.plan_failover(&overflow_lease, after_ms, journal_tip, 5),
            Err(FailoverPlanError::EpochOverflow)
        );
    }

    #[test]
    fn spill_pool_json_roundtrip_and_reconfigure_reset(
        ids in prop::collection::btree_set("[a-z][a-z0-9-]{1,10}", 1..6),
        journal_tip in 5_u64..500_u64,
    ) {
        let mut pool = SpillPool::default();
        for id in &ids {
            make_eligible(&mut pool, id, journal_tip, journal_tip, 2, true, 1);
        }
        prop_assert_eq!(pool.len(), ids.len());

        let encoded = serde_json::to_string(&pool);
        prop_assert!(encoded.is_ok());
        if let Ok(json) = encoded {
            let decoded: Result<SpillPool, _> = serde_json::from_str(&json);
            prop_assert!(decoded.is_ok());
            if let Ok(restored) = decoded {
                prop_assert_eq!(&restored, &pool);
            }
        }

        if let Some(first) = ids.iter().next() {
            pool.configure(first);
            prop_assert_eq!(
                pool.member(first).map(|m| m.tip_observation_cycles),
                Some(0)
            );
            prop_assert_eq!(
                pool.member(first).map(|m| m.eligible(journal_tip, 2)),
                Some(false)
            );
        }
    }
}
