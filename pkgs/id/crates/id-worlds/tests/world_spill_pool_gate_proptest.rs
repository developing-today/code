//! Property-based tests for `world::spill_pool` and `world::spill_gate`.
//!
//! Producer Wave 54 (`20261226-045603`, `Refs #20785`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::cell::Cell;

use id_core::residency::{Evidence, EvidenceVerifier, Scope};
use id_worlds::world::spill_gate::{SpillDecision, SpillDeny, dispatch_spill, evaluate_spill};
use id_worlds::world::spill_pool::{
    FAILOVER_REVOKE_REASON, FailoverCause, FailoverPlanError, LeaseAction, PoolMember,
    READER_OBSERVATION_CYCLES, SpillPool,
};
use id_worlds::world::{DO_WRITE_LEASE_HOLDER, WriteLease};
use proptest::prelude::*;

struct AllowAllVerifier;

impl EvidenceVerifier for AllowAllVerifier {
    fn signature_valid(&self, _evidence: &Evidence) -> bool {
        true
    }

    fn revoked(&self, _evidence: &Evidence) -> bool {
        false
    }
}

fn observe_n_cycles(
    pool: &mut SpillPool,
    identity: &str,
    start_cycle: u64,
    count: u8,
    healthy: bool,
    replay_position: u64,
    journal_tip: u64,
    max_lag: u64,
    holder_count: u32,
) {
    for i in 0..u64::from(count) {
        let ok = pool.observe(
            identity,
            start_cycle.saturating_add(i),
            true,
            true,
            healthy,
            replay_position,
            journal_tip,
            max_lag,
            holder_count,
        );
        assert!(ok);
    }
}

proptest! {
    #[test]
    fn spill_pool_member_serde_roundtrip_and_lag_invariants(
        identity in "[a-z0-9_-]{1,16}",
        authenticated in any::<bool>(),
        reachable in any::<bool>(),
        healthy in any::<bool>(),
        replay_position in any::<u64>(),
        journal_tip in any::<u64>(),
        holder_count in any::<u32>(),
        last_renewal_cycle in proptest::option::of(any::<u64>()),
        tip_observation_cycles in 0u8..=20,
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
        let encoded = serde_json::to_string(&member).unwrap();
        let decoded: PoolMember = serde_json::from_str(&encoded).unwrap();
        prop_assert_eq!(decoded, member.clone());

        prop_assert_eq!(member.lag(), journal_tip.checked_sub(replay_position));
        prop_assert_eq!(
            member.is_caught_up(),
            authenticated && reachable && replay_position == journal_tip
        );
        prop_assert_eq!(
            member.remaining_observation_cycles(),
            READER_OBSERVATION_CYCLES.saturating_sub(tip_observation_cycles)
        );

        let mut obj: serde_json::Value = serde_json::from_str(&encoded).unwrap();
        obj.as_object_mut()
            .unwrap()
            .insert("unknown_field".to_owned(), serde_json::json!(123));
        let bad = serde_json::to_string(&obj).unwrap();
        prop_assert!(serde_json::from_str::<PoolMember>(&bad).is_err());
    }

    #[test]
    fn spill_pool_observation_window_consecutive_and_reset_invariants(
        start_cycle in 1u64..10_000,
        journal_tip in 50u64..50_000,
        max_lag in 0u64..50,
        lag in 0u64..50,
        cycles in 1u8..=15,
    ) {
        let actual_lag = lag.min(max_lag);
        let replay_pos = journal_tip.saturating_sub(actual_lag);
        let mut pool = SpillPool::default();

        // Unconfigured identity is rejected.
        prop_assert!(!pool.observe("ghost", start_cycle, true, true, true, replay_pos, journal_tip, max_lag, 0));

        pool.configure("peer-a");
        observe_n_cycles(
            &mut pool,
            "peer-a",
            start_cycle,
            cycles,
            true,
            replay_pos,
            journal_tip,
            max_lag,
            0,
        );

        let m = pool.member("peer-a").unwrap();
        let expected_cycles = cycles.min(READER_OBSERVATION_CYCLES);
        prop_assert_eq!(m.tip_observation_cycles, expected_cycles);
        prop_assert_eq!(
            m.eligible(journal_tip, max_lag),
            cycles >= READER_OBSERVATION_CYCLES
        );

        // Duplicate renewal cycle does not advance observation counter.
        let last_cycle = start_cycle.saturating_add(u64::from(cycles - 1));
        pool.observe("peer-a", last_cycle, true, true, true, replay_pos, journal_tip, max_lag, 0);
        prop_assert_eq!(pool.member("peer-a").unwrap().tip_observation_cycles, expected_cycles);

        // Unauthenticated observation immediately resets counter to 0.
        pool.observe("peer-a", last_cycle + 1, false, true, true, replay_pos, journal_tip, max_lag, 0);
        prop_assert_eq!(pool.member("peer-a").unwrap().tip_observation_cycles, 0);
        prop_assert!(!pool.member("peer-a").unwrap().eligible(journal_tip, max_lag));

        // Re-configuring resets state cleanly.
        pool.configure("peer-a");
        prop_assert_eq!(pool.member("peer-a").unwrap().tip_observation_cycles, 0);
        prop_assert_eq!(pool.member("peer-a").unwrap().last_renewal_cycle, None);
    }

    #[test]
    fn spill_pool_select_successor_tie_breakers_and_failover_execution(
        journal_tip in 100u64..10_000,
        max_lag in 1u64..50,
        low_count in 0u32..5,
        extra_count in 1u32..10,
        now_ms in 10_000u64..1_000_000,
        term_ms in 1_000u64..60_000,
    ) {
        let mut pool = SpillPool::default();
        pool.configure("peer-exact-healthy-low");
        pool.configure("peer-exact-healthy-high");
        pool.configure("peer-lagging");

        observe_n_cycles(
            &mut pool,
            "peer-exact-healthy-low",
            1,
            READER_OBSERVATION_CYCLES,
            true,
            journal_tip,
            journal_tip,
            max_lag,
            low_count,
        );
        observe_n_cycles(
            &mut pool,
            "peer-exact-healthy-high",
            1,
            READER_OBSERVATION_CYCLES,
            true,
            journal_tip,
            journal_tip,
            max_lag,
            low_count.saturating_add(extra_count),
        );
        observe_n_cycles(
            &mut pool,
            "peer-lagging",
            1,
            READER_OBSERVATION_CYCLES,
            true,
            journal_tip - 1,
            journal_tip,
            max_lag,
            0,
        );

        let chosen = pool
            .select_successor(journal_tip, max_lag, None, FailoverCause::Recovery)
            .unwrap();
        prop_assert_eq!(chosen.identity.as_str(), "peer-exact-healthy-low");

        // HolderExpired excludes the previous holder even if it has fewest held worlds.
        let after_expiry = pool
            .select_successor(
                journal_tip,
                max_lag,
                Some("peer-exact-healthy-low"),
                FailoverCause::HolderExpired,
            )
            .unwrap();
        prop_assert_eq!(after_expiry.identity.as_str(), "peer-exact-healthy-high");

        // Build an expired WriteLease held by peer-exact-healthy-low.
        let mut lease = WriteLease::bootstrap();
        lease.apply_revoke(DO_WRITE_LEASE_HOLDER, 1, "handoff", 1).unwrap();
        lease
            .apply_grant("peer-exact-healthy-low", 2, Some(now_ms), 2)
            .unwrap();

        // Still live strictly before expiry.
        prop_assert_eq!(
            pool.plan_failover(&lease, now_ms - 1, journal_tip, max_lag),
            Err(FailoverPlanError::TermStillLive)
        );

        // At/after expiry, plan emits Revoke then Grant with monotonic epochs.
        let plan = pool.plan_failover(&lease, now_ms, journal_tip, max_lag).unwrap();
        prop_assert!(plan.requires_revoke());
        prop_assert_eq!(plan.pre_grant_tip(), journal_tip);
        prop_assert_eq!(plan.successor(), Some("peer-exact-healthy-high"));
        prop_assert_eq!(plan.grant_epoch(), Some(4));
        prop_assert_eq!(
            plan.actions(),
            &[
                LeaseAction::Revoke {
                    former_holder: "peer-exact-healthy-low".to_owned(),
                    epoch: 3,
                },
                LeaseAction::Grant {
                    holder: "peer-exact-healthy-high".to_owned(),
                    epoch: 4,
                },
            ]
        );

        let exec = plan.execute(&lease, now_ms, term_ms).unwrap();
        prop_assert_eq!(exec.entries().len(), 2);
        prop_assert_eq!(exec.successor(), "peer-exact-healthy-high");
        prop_assert_eq!(exec.grant_epoch(), 4);
        prop_assert_eq!(exec.intermediate_lease().holder.clone(), None);
        prop_assert_eq!(
            exec.resulting_lease().holder.as_deref(),
            Some("peer-exact-healthy-high")
        );
        prop_assert!(!exec.resume_ready(exec.grant_position() - 1));
        prop_assert!(exec.resume_ready(exec.grant_position()));
        prop_assert!(FAILOVER_REVOKE_REASON.contains("expired"));
    }

    #[test]
    fn spill_pool_empty_falls_back_to_do_holder(
        journal_tip in 0u64..10_000,
        now_ms in 10_000u64..1_000_000,
    ) {
        let pool = SpillPool::default();
        let mut lease = WriteLease::bootstrap();
        lease.apply_revoke(DO_WRITE_LEASE_HOLDER, 1, "drain", 1).unwrap();
        let plan = pool.plan_failover(&lease, now_ms, journal_tip, 10).unwrap();
        prop_assert!(!plan.requires_revoke());
        prop_assert_eq!(plan.successor(), Some(DO_WRITE_LEASE_HOLDER));
        let exec = plan.execute(&lease, now_ms, 0).unwrap();
        prop_assert_eq!(exec.successor(), DO_WRITE_LEASE_HOLDER);
        prop_assert_eq!(exec.resulting_lease().expires_at_ms, None);
    }

    #[test]
    fn spill_gate_unscoped_lease_replay_and_dispatch_invariants(
        grant_pos in 2u64..500,
        replayed_pos in 0u64..1_000,
        now_s in 1_000u64..1_000_000,
        payload in proptest::collection::vec(any::<u8>(), 0..=64),
    ) {
        let now_ms = now_s.saturating_mul(1_000);
        let mut lease = WriteLease::bootstrap();
        lease.apply_revoke(DO_WRITE_LEASE_HOLDER, 1, "spill", 1).unwrap();
        lease
            .apply_grant("spill-host-1", 2, Some(now_ms.saturating_add(60_000)), grant_pos)
            .unwrap();

        let verifier = AllowAllVerifier;
        let decision = evaluate_spill(
            &Scope::Unscoped,
            &[],
            &lease,
            "spill-host-1",
            2,
            replayed_pos,
            now_s,
            now_ms,
            &verifier,
        );

        let sent_count = Cell::new(0usize);
        let mut captured = Vec::new();
        let dispatch_res = dispatch_spill(&decision, &payload, |bytes| {
            sent_count.set(sent_count.get() + 1);
            captured.extend_from_slice(bytes);
        });

        if replayed_pos >= grant_pos {
            prop_assert!(decision.is_allow());
            prop_assert!(!decision.is_deny());
            prop_assert!(decision.denial_reasons().is_empty());
            prop_assert!(dispatch_res.is_ok());
            prop_assert_eq!(sent_count.get(), 1);
            prop_assert_eq!(captured, payload.clone());
        } else {
            prop_assert!(decision.is_deny());
            prop_assert!(decision.has_replay_pending());
            prop_assert!(!decision.has_lease_denial());
            prop_assert!(!decision.has_residency_denial());
            prop_assert_eq!(sent_count.get(), 0);
            prop_assert!(captured.is_empty());
            let reasons = dispatch_res.unwrap_err();
            prop_assert_eq!(reasons.len(), 1);
            prop_assert_eq!(
                &reasons[0],
                &SpillDeny::ReplayPending {
                    replayed_position: replayed_pos,
                    required_position: grant_pos,
                }
            );
            prop_assert_eq!(reasons[0].replay_lag(), Some(grant_pos - replayed_pos));
        }

        // Foreign holder always fails closed with a lease denial and sends zero bytes.
        let foreign = evaluate_spill(
            &Scope::Unscoped,
            &[],
            &lease,
            "foreign-host",
            2,
            grant_pos,
            now_s,
            now_ms,
            &verifier,
        );
        prop_assert!(foreign.is_deny());
        prop_assert!(foreign.has_lease_denial());
        let foreign_sent = Cell::new(0usize);
        let foreign_res = dispatch_spill(&foreign, &payload, |_| {
            foreign_sent.set(foreign_sent.get() + 1);
        });
        prop_assert!(foreign_res.is_err());
        prop_assert_eq!(foreign_sent.get(), 0);
    }
}
