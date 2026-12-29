//! Property-based audit tests for `id_worlds::world::spill_pool` (Run 20261228-004653).

use id_worlds::world::spill_pool::{
    FailoverCause, FailoverPlanError, LeaseAction, PoolMember, READER_OBSERVATION_CYCLES, SpillPool,
};
use id_worlds::world::{DO_WRITE_LEASE_HOLDER, WriteLease};
use proptest::prelude::*;

fn arb_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{1,10}"
}

fn make_eligible(
    pool: &mut SpillPool,
    id: &str,
    tip: u64,
    replay_position: u64,
    max_lag: u64,
    healthy: bool,
    holder_count: u32,
) {
    pool.configure(id);
    for cycle in 0..u64::from(READER_OBSERVATION_CYCLES) {
        let _ = pool.observe(
            id,
            cycle,
            true,
            true,
            healthy,
            replay_position,
            tip,
            max_lag,
            holder_count,
        );
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn pool_member_json_round_trip_and_unknown_field_rejection(
        identity in arb_id(),
        authenticated in any::<bool>(),
        reachable in any::<bool>(),
        healthy in any::<bool>(),
        replay_position in any::<u64>(),
        journal_tip in any::<u64>(),
        holder_count in any::<u32>(),
        last_renewal_cycle in prop::option::of(any::<u64>()),
        tip_observation_cycles in 0_u8..=20,
    ) {
        let member = PoolMember {
            identity,
            authenticated,
            reachable,
            healthy,
            replay_position,
            journal_tip,
            holder_count,
            last_renewal_cycle,
            tip_observation_cycles,
        };
        let encoded = serde_json::to_string(&member)
            .map_err(|err| TestCaseError::fail(format!("serialize failed: {err}")))?;
        let decoded: PoolMember = serde_json::from_str(&encoded)
            .map_err(|err| TestCaseError::fail(format!("deserialize failed: {err}")))?;
        prop_assert_eq!(&decoded, &member);

        // #[serde(deny_unknown_fields)] must reject extra properties.
        let mut obj = serde_json::to_value(&decoded)
            .map_err(|err| TestCaseError::fail(format!("to_value failed: {err}")))?;
        if let Some(map) = obj.as_object_mut() {
            map.insert("unexpected_extra".to_owned(), serde_json::Value::Bool(true));
        }
        prop_assert!(serde_json::from_value::<PoolMember>(obj).is_err());
    }

    #[test]
    fn observation_window_requires_ten_consecutive_cycles_and_resets_on_fault(
        id in arb_id(),
        start_cycle in 0_u64..10_000,
        tip in 10_u64..10_000,
        max_lag in 0_u64..10,
        lag in 0_u64..10,
    ) {
        let effective_lag = lag.min(max_lag);
        let replay = tip.saturating_sub(effective_lag);
        let mut member = PoolMember::configured(id);

        for offset in 0..u64::from(READER_OBSERVATION_CYCLES) {
            let cycle = start_cycle.saturating_add(offset);
            member.observe(cycle, true, true, true, replay, tip, max_lag, 0);
            // Repeating the same cycle id must not advance tip_observation_cycles.
            let after_first = member.tip_observation_cycles;
            member.observe(cycle, true, true, true, replay, tip, max_lag, 0);
            prop_assert_eq!(member.tip_observation_cycles, after_first);
            prop_assert_eq!(
                member.remaining_observation_cycles(),
                READER_OBSERVATION_CYCLES.saturating_sub(member.tip_observation_cycles)
            );
        }

        prop_assert_eq!(member.tip_observation_cycles, READER_OBSERVATION_CYCLES);
        prop_assert_eq!(member.remaining_observation_cycles(), 0);
        prop_assert!(member.eligible(tip, max_lag));
        prop_assert_eq!(member.lag(), Some(effective_lag));
        prop_assert_eq!(member.is_caught_up(), effective_lag == 0);

        // A single unauthenticated cycle resets the observation window to 0.
        let fault_cycle = start_cycle.saturating_add(u64::from(READER_OBSERVATION_CYCLES));
        member.observe(fault_cycle, false, true, true, replay, tip, max_lag, 0);
        prop_assert_eq!(member.tip_observation_cycles, 0);
        prop_assert!(!member.eligible(tip, max_lag));

        // Skipping a renewal cycle restarts the count at 1 rather than resuming.
        member.observe(
            fault_cycle.saturating_add(3),
            true,
            true,
            true,
            replay,
            tip,
            max_lag,
            0,
        );
        prop_assert_eq!(member.tip_observation_cycles, 1);
    }

    #[test]
    fn select_successor_prefers_exact_tip_health_load_and_respects_cause(
        tip in 20_u64..5000,
        load_a in 0_u32..50,
        load_b in 0_u32..50,
    ) {
        let mut pool = SpillPool::default();
        // node-a is exact tip and healthy; node-b lags by 1.
        make_eligible(&mut pool, "node-a", tip, tip, 5, true, load_a);
        make_eligible(&mut pool, "node-b", tip, tip.saturating_sub(1), 5, true, load_b);

        // Under Recovery with node-b as previous holder, exact-tip node-a still wins.
        let picked_recovery = pool.select_successor(tip, 5, Some("node-b"), FailoverCause::Recovery);
        prop_assert_eq!(picked_recovery.map(|m| m.identity.as_str()), Some("node-a"));

        // Under HolderExpired with node-a as previous holder, node-a is excluded so node-b wins.
        let picked_expired =
            pool.select_successor(tip, 5, Some("node-a"), FailoverCause::HolderExpired);
        prop_assert_eq!(picked_expired.map(|m| m.identity.as_str()), Some("node-b"));

        // When both are exact tip, healthy, and equal load, Recovery sticks to previous_holder.
        let mut tied = SpillPool::default();
        make_eligible(&mut tied, "alpha", tip, tip, 0, true, load_a);
        make_eligible(&mut tied, "zeta", tip, tip, 0, true, load_a);
        let sticky = tied.select_successor(tip, 0, Some("zeta"), FailoverCause::Recovery);
        prop_assert_eq!(sticky.map(|m| m.identity.as_str()), Some("zeta"));
        let lexical = tied.select_successor(tip, 0, None, FailoverCause::Recovery);
        prop_assert_eq!(lexical.map(|m| m.identity.as_str()), Some("alpha"));
    }

    #[test]
    fn plan_failover_enforces_expiry_fence_before_grant_and_epoch_overflow(
        tip in 1_u64..1000,
        epoch in 1_u64..10_000,
        expires_at in 100_u64..10_000,
    ) {
        let mut pool = SpillPool::default();
        make_eligible(&mut pool, "cand-1", tip, tip, 0, true, 0);

        let mut lease = WriteLease::bootstrap();
        lease.holder = Some("old-holder".to_owned());
        lease.epoch = epoch;
        lease.expires_at_ms = Some(expires_at);

        // Before expiry, failover is refused.
        let live_res = pool.plan_failover(&lease, expires_at.saturating_sub(1), tip, 0);
        prop_assert_eq!(live_res, Err(FailoverPlanError::TermStillLive));

        // At or after expiry, Revoke strictly precedes Grant and epochs increment by 1 each.
        let plan = pool
            .plan_failover(&lease, expires_at, tip, 0)
            .map_err(|err| TestCaseError::fail(format!("expired failover failed: {err}")))?;
        prop_assert!(plan.requires_revoke());
        prop_assert_eq!(plan.pre_grant_tip(), tip);
        prop_assert_eq!(plan.successor(), Some("cand-1"));
        prop_assert_eq!(plan.grant_epoch(), Some(epoch + 2));
        prop_assert_eq!(
            plan.actions(),
            &[
                LeaseAction::Revoke {
                    former_holder: "old-holder".to_owned(),
                    epoch: epoch + 1,
                },
                LeaseAction::Grant {
                    holder: "cand-1".to_owned(),
                    epoch: epoch + 2,
                },
            ]
        );

        // With an empty pool, expired failover falls back to DO_WRITE_LEASE_HOLDER.
        let empty_pool = SpillPool::default();
        let fallback_plan = empty_pool
            .plan_failover(&lease, expires_at, tip, 0)
            .map_err(|err| TestCaseError::fail(format!("fallback failover failed: {err}")))?;
        prop_assert_eq!(fallback_plan.successor(), Some(DO_WRITE_LEASE_HOLDER));

        // Near u64::MAX, a two-step Revoke+Grant plan must report EpochOverflow.
        lease.epoch = u64::MAX - 1;
        prop_assert_eq!(
            pool.plan_failover(&lease, expires_at, tip, 0),
            Err(FailoverPlanError::EpochOverflow)
        );
    }

    #[test]
    fn reconfigure_resets_eligibility_and_counts_respect_hierarchy(
        ids in prop::collection::vec(arb_id(), 1..10),
        tip in 1_u64..1000,
    ) {
        let mut pool = SpillPool::default();
        for id in &ids {
            make_eligible(&mut pool, id, tip, tip, 0, true, 0);
        }
        prop_assert_eq!(pool.is_empty(), pool.len() == 0);
        prop_assert!(pool.healthy_count() <= pool.reachable_count());
        prop_assert!(pool.reachable_count() <= pool.len());
        prop_assert!(pool.eligible_count(tip, 0) <= pool.reachable_count());

        // Reconfiguring an existing member resets its observation window.
        if let Some(first_id) = ids.first() {
            let reset = pool.configure(first_id.clone());
            prop_assert_eq!(reset.tip_observation_cycles, 0);
            prop_assert!(!reset.eligible(tip, 0));
        }
    }
}
