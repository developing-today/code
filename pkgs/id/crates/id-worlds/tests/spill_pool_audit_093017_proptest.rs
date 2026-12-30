//! Property-based audit tests for `id_worlds::world::spill_pool`.
//!
//! Run `20261228-093017` — covers `PoolMember` observation-window accounting,
//! `SpillPool` roster management, and deterministic `select_successor` ordering.

use id_worlds::world::spill_pool::{
    FailoverCause, PoolMember, READER_OBSERVATION_CYCLES, SpillPool,
};
use proptest::prelude::*;

fn make_eligible_pool(
    specs: &[(&str, u64, bool, u32)],
    journal_tip: u64,
    max_lag: u64,
) -> SpillPool {
    let mut pool = SpillPool::default();
    for &(id, replay_pos, healthy, holder_count) in specs {
        pool.configure(id);
        for cycle in 1..=u64::from(READER_OBSERVATION_CYCLES) {
            let observed = pool.observe(
                id,
                cycle,
                true,
                true,
                healthy,
                replay_pos,
                journal_tip,
                max_lag,
                holder_count,
            );
            debug_assert!(observed);
        }
    }
    pool
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Consecutive within-bound observations increment `tip_observation_cycles`
    /// up to `READER_OBSERVATION_CYCLES`, and `remaining_observation_cycles`
    /// is always the exact complement.
    #[test]
    fn consecutive_within_bound_observations_reach_eligibility(
        start_cycle in 1u64..1_000_000u64,
        journal_tip in 0u64..10_000u64,
        lag in 0u64..500u64,
        extra_margin in 0u64..500u64,
        healthy in any::<bool>(),
        holder_count in 0u32..100u32,
        cycles in 1u8..20u8,
    ) {
        let max_lag = lag.saturating_add(extra_margin);
        let replay_pos = journal_tip.saturating_sub(lag);
        let mut member = PoolMember::configured("node-a");

        for step in 0..cycles {
            let cycle = start_cycle.saturating_add(u64::from(step));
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
            let expected = step.saturating_add(1).min(READER_OBSERVATION_CYCLES);
            prop_assert_eq!(member.tip_observation_cycles, expected);
            prop_assert_eq!(
                member.remaining_observation_cycles(),
                READER_OBSERVATION_CYCLES.saturating_sub(expected)
            );
            prop_assert_eq!(member.lag(), Some(journal_tip.saturating_sub(replay_pos)));
            prop_assert_eq!(member.is_caught_up(), replay_pos == journal_tip);
            prop_assert_eq!(
                member.eligible(journal_tip, max_lag),
                expected >= READER_OBSERVATION_CYCLES
            );
        }
    }

    /// Any gap in `renewal_cycle` (delta >= 2) restarts the observation window
    /// at 1 even when the new observation is within bound.
    #[test]
    fn renewal_cycle_gap_restarts_observation_window(
        start_cycle in 1u64..10_000u64,
        gap in 2u64..50u64,
        journal_tip in 10u64..1_000u64,
        warmup in 2u8..=READER_OBSERVATION_CYCLES,
    ) {
        let mut member = PoolMember::configured("node-gap");
        for step in 0..warmup {
            member.observe(
                start_cycle.saturating_add(u64::from(step)),
                true,
                true,
                true,
                journal_tip,
                journal_tip,
                5,
                0,
            );
        }
        prop_assert_eq!(member.tip_observation_cycles, warmup);

        let jumped_cycle = start_cycle
            .saturating_add(u64::from(warmup))
            .saturating_sub(1)
            .saturating_add(gap);
        member.observe(
            jumped_cycle,
            true,
            true,
            true,
            journal_tip,
            journal_tip,
            5,
            0,
        );
        prop_assert_eq!(member.tip_observation_cycles, 1);
        prop_assert!(!member.eligible(journal_tip, 5));
    }

    /// Out-of-bound lag, authentication failure, reachability failure, or a
    /// replay position ahead of `journal_tip` resets `tip_observation_cycles`
    /// to zero and makes the member ineligible.
    #[test]
    fn out_of_bound_or_failed_observation_resets_window(
        journal_tip in 20u64..1_000u64,
        max_lag in 0u64..10u64,
        failure_mode in 0u8..4u8,
    ) {
        let mut member = PoolMember::configured("node-fail");
        for cycle in 1..=u64::from(READER_OBSERVATION_CYCLES) {
            member.observe(cycle, true, true, true, journal_tip, journal_tip, max_lag, 0);
        }
        prop_assert!(member.eligible(journal_tip, max_lag));

        let next_cycle = u64::from(READER_OBSERVATION_CYCLES).saturating_add(1);
        match failure_mode {
            0 => {
                // Unauthenticated
                member.observe(next_cycle, false, true, true, journal_tip, journal_tip, max_lag, 0);
            }
            1 => {
                // Unreachable
                member.observe(next_cycle, true, false, true, journal_tip, journal_tip, max_lag, 0);
            }
            2 => {
                // Lag exceeds max_catch_up_lag
                let stale_pos = journal_tip.saturating_sub(max_lag.saturating_add(1));
                member.observe(next_cycle, true, true, true, stale_pos, journal_tip, max_lag, 0);
            }
            _ => {
                // Replay position ahead of journal_tip
                let ahead_pos = journal_tip.saturating_add(1);
                member.observe(next_cycle, true, true, true, ahead_pos, journal_tip, max_lag, 0);
                prop_assert_eq!(member.lag(), None);
            }
        }
        prop_assert_eq!(member.tip_observation_cycles, 0);
        prop_assert_eq!(member.remaining_observation_cycles(), READER_OBSERVATION_CYCLES);
        prop_assert!(!member.eligible(journal_tip, max_lag));
    }

    /// `SpillPool::configure` resets an existing member's accumulated window,
    /// `observe` returns `false` for unconfigured identities, and `remove`
    /// deletes the member cleanly.
    #[test]
    fn pool_configure_resets_and_unconfigured_observe_returns_false(
        journal_tip in 1u64..500u64,
    ) {
        let mut pool = SpillPool::default();
        prop_assert!(pool.is_empty());
        prop_assert!(!pool.observe("ghost", 1, true, true, true, journal_tip, journal_tip, 0, 0));

        pool.configure("alpha");
        for cycle in 1..=u64::from(READER_OBSERVATION_CYCLES) {
            prop_assert!(pool.observe("alpha", cycle, true, true, true, journal_tip, journal_tip, 0, 0));
        }
        prop_assert_eq!(pool.len(), 1);
        prop_assert_eq!(pool.reachable_count(), 1);
        prop_assert_eq!(pool.healthy_count(), 1);
        prop_assert_eq!(pool.eligible_count(journal_tip, 0), 1);

        // Reconfiguring clears eligibility and observation history.
        let reset = pool.configure("alpha");
        prop_assert_eq!(reset.tip_observation_cycles, 0);
        prop_assert!(!reset.authenticated);
        prop_assert_eq!(pool.eligible_count(journal_tip, 0), 0);

        let removed = pool.remove("alpha");
        prop_assert!(removed.is_some());
        prop_assert!(pool.is_empty());
        prop_assert!(!pool.contains("alpha"));
    }

    /// `select_successor` enforces exact priority: exact tip > healthy > fewest
    /// held worlds > stickiness (only on `Recovery`) > lexical identity, and
    /// excludes `previous_holder` on `HolderExpired`.
    #[test]
    fn select_successor_priority_and_failover_cause(
        journal_tip in 10u64..1_000u64,
        base_holders in 0u32..50u32,
    ) {
        let max_lag = 5;
        let lagging_pos = journal_tip.saturating_sub(1);

        // Exact tip beats lagging even when lagging is healthier and holds fewer worlds.
        let pool_tip = make_eligible_pool(
            &[
                ("a-lagging", lagging_pos, true, 0),
                ("z-exact", journal_tip, false, base_holders.saturating_add(10)),
            ],
            journal_tip,
            max_lag,
        );
        let picked = pool_tip.select_successor(journal_tip, max_lag, None, FailoverCause::Recovery);
        prop_assert_eq!(picked.map(|m| m.identity.as_str()), Some("z-exact"));

        // Among exact-tip members, healthy beats unhealthy regardless of holder_count.
        let pool_health = make_eligible_pool(
            &[
                ("a-unhealthy", journal_tip, false, 0),
                ("z-healthy", journal_tip, true, base_holders.saturating_add(5)),
            ],
            journal_tip,
            max_lag,
        );
        let picked_h = pool_health.select_successor(journal_tip, max_lag, None, FailoverCause::Recovery);
        prop_assert_eq!(picked_h.map(|m| m.identity.as_str()), Some("z-healthy"));

        // On tie in tip, health, and holder_count: Recovery prefers previous_holder;
        // HolderExpired excludes previous_holder completely.
        let pool_tie = make_eligible_pool(
            &[
                ("a-first", journal_tip, true, base_holders),
                ("b-prev", journal_tip, true, base_holders),
                ("c-last", journal_tip, true, base_holders),
            ],
            journal_tip,
            max_lag,
        );
        let recovery_pick = pool_tie.select_successor(
            journal_tip,
            max_lag,
            Some("b-prev"),
            FailoverCause::Recovery,
        );
        prop_assert_eq!(recovery_pick.map(|m| m.identity.as_str()), Some("b-prev"));

        let expired_pick = pool_tie.select_successor(
            journal_tip,
            max_lag,
            Some("b-prev"),
            FailoverCause::HolderExpired,
        );
        prop_assert_eq!(expired_pick.map(|m| m.identity.as_str()), Some("a-first"));
    }
}
