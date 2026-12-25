//! Property-based tests for `world::spill_controller`, `world::spill_gate`,
//! `world::spill_pool`, and `world::hotness` invariants.
//!
//! Refs #20785

use ed25519_dalek::SigningKey;
use id_worlds::world::hotness::{
    HotnessBand, HotnessReport, HotnessSample, HotnessSignal, HotnessThresholds, evaluate,
};
use id_worlds::world::spill_controller::{
    AuthenticatedReplayCursor, SPILL_CURSOR_DOMAIN, SignedCursorAuthenticator, SpillController,
    SpillDispatchRefusal, sign_cursor_proof,
};
use id_worlds::world::spill_gate::{SpillDecision, SpillDeny, dispatch_spill};
use id_worlds::world::spill_pool::{
    FailoverCause, FailoverPlanError, LeaseAction, PoolMember, READER_OBSERVATION_CYCLES, SpillPool,
};
use id_worlds::world::{DO_WRITE_LEASE_HOLDER, WriteLease};
use proptest::prelude::*;

proptest! {
    #[test]
    fn prop_signed_cursor_authenticator_binds_exact_triple_and_key(
        key_seed in any::<[u8; 32]>(),
        holder in "[a-z][a-z0-9_-]{0,20}",
        epoch in 0_u64..1_000_000_u64,
        replayed_position in 0_u64..1_000_000_u64,
    ) {
        prop_assert!(!SPILL_CURSOR_DOMAIN.is_empty());
        let key = SigningKey::from_bytes(&key_seed);
        let mut auth = SignedCursorAuthenticator::new().with_pinned(holder.clone(), key.verifying_key());
        prop_assert!(auth.is_pinned(&holder));
        prop_assert_eq!(auth.pinned_count(), 1);
        prop_assert!(!auth.is_empty());

        let proof = sign_cursor_proof(&key, &holder, epoch, replayed_position);
        prop_assert_eq!(proof.len(), 64);

        let ctrl = SpillController::new(&auth);
        let ok = ctrl.authenticate(&holder, epoch, replayed_position, &proof);
        prop_assert!(ok.is_ok());
        if let Ok(cursor) = ok {
            prop_assert_eq!(cursor.holder(), holder.as_str());
            prop_assert_eq!(cursor.epoch(), epoch);
            prop_assert_eq!(cursor.replayed_position(), replayed_position);
        }

        // Wrong epoch must be refused.
        let wrong_epoch = AuthenticatedReplayCursor::authenticate(
            &auth,
            holder.clone(),
            epoch.wrapping_add(1),
            replayed_position,
            &proof,
        );
        prop_assert!(matches!(
            wrong_epoch,
            Err(SpillDispatchRefusal::UnauthenticatedCursor { .. })
        ), "expected Err(SpillDispatchRefusal::UnauthenticatedCursor)");
        if let Err(refusal) = wrong_epoch {
            prop_assert!(refusal.is_unauthenticated());
        }

        // Wrong replay position must be refused.
        let wrong_pos = AuthenticatedReplayCursor::authenticate(
            &auth,
            holder.clone(),
            epoch,
            replayed_position.wrapping_add(1),
            &proof,
        );
        prop_assert!(wrong_pos.is_err());

        // Corrupted proof byte must be refused.
        let mut bad_proof = proof.clone();
        bad_proof[0] ^= 0x01;
        let forged = AuthenticatedReplayCursor::authenticate(
            &auth,
            holder.clone(),
            epoch,
            replayed_position,
            &bad_proof,
        );
        prop_assert!(forged.is_err());

        // Unpinning the holder immediately revokes authentication.
        let removed = auth.unpin(&holder);
        prop_assert!(removed.is_some());
        prop_assert!(auth.is_empty());
        let after_unpin = AuthenticatedReplayCursor::authenticate(
            &auth,
            holder,
            epoch,
            replayed_position,
            &proof,
        );
        prop_assert!(after_unpin.is_err());
    }

    #[test]
    fn prop_dispatch_spill_invokes_sender_iff_allowed_and_computes_replay_lag(
        journal_copy in proptest::collection::vec(any::<u8>(), 0..=512),
        replayed_position in any::<u64>(),
        required_position in any::<u64>(),
    ) {
        let mut sent = Vec::new();
        let allow_res = dispatch_spill(&SpillDecision::Allow, &journal_copy, |bytes| {
            sent.extend_from_slice(bytes);
        });
        prop_assert!(allow_res.is_ok());
        prop_assert_eq!(sent, journal_copy.clone());

        let reason = SpillDeny::ReplayPending {
            replayed_position,
            required_position,
        };
        prop_assert!(reason.is_replay_pending());
        prop_assert!(!reason.is_residency());
        prop_assert!(!reason.is_lease());
        prop_assert_eq!(
            reason.replay_lag(),
            Some(required_position.saturating_sub(replayed_position))
        );

        let deny = SpillDecision::Deny(vec![reason.clone()]);
        prop_assert!(deny.is_deny());
        prop_assert!(deny.has_replay_pending());
        prop_assert!(!deny.has_residency_denial());
        prop_assert!(!deny.has_lease_denial());

        let mut called = false;
        let deny_res = dispatch_spill(&deny, &journal_copy, |_| {
            called = true;
        });
        prop_assert!(!called);
        prop_assert_eq!(deny_res, Err(vec![reason]));
    }

    #[test]
    fn prop_pool_member_observation_window_saturates_and_resets(
        cycles in 1_u8..=20_u8,
        tip in 10_u64..10_000_u64,
        lag in 0_u64..=10_u64,
        max_lag in 0_u64..=10_u64,
    ) {
        let mut member = PoolMember::configured("node-prop");
        let replay = tip.saturating_sub(lag);
        for c in 1..=u64::from(cycles) {
            member.observe(c, true, true, true, replay, tip, max_lag, 1);
        }
        if lag <= max_lag {
            let expected = cycles.min(READER_OBSERVATION_CYCLES);
            prop_assert_eq!(member.tip_observation_cycles, expected);
            prop_assert_eq!(
                member.remaining_observation_cycles(),
                READER_OBSERVATION_CYCLES.saturating_sub(expected)
            );
            prop_assert_eq!(
                member.eligible(tip, max_lag),
                cycles >= READER_OBSERVATION_CYCLES
            );
        } else {
            prop_assert_eq!(member.tip_observation_cycles, 0);
            prop_assert!(!member.eligible(tip, max_lag));
        }

        // An unauthenticated observation always resets the window to 0.
        member.observe(
            u64::from(cycles).saturating_add(1),
            false,
            true,
            true,
            tip,
            tip,
            max_lag,
            1,
        );
        prop_assert_eq!(member.tip_observation_cycles, 0);
        prop_assert_eq!(member.remaining_observation_cycles(), READER_OBSERVATION_CYCLES);
        prop_assert!(!member.eligible(tip, max_lag));
    }

    #[test]
    fn prop_pool_member_lag_and_caught_up_invariants(
        replay_position in any::<u64>(),
        journal_tip in any::<u64>(),
        authenticated in any::<bool>(),
        reachable in any::<bool>(),
    ) {
        let mut member = PoolMember::configured("node-lag");
        member.observe(1, authenticated, reachable, true, replay_position, journal_tip, 0, 0);
        prop_assert_eq!(member.lag(), journal_tip.checked_sub(replay_position));
        prop_assert_eq!(
            member.is_caught_up(),
            authenticated && reachable && replay_position == journal_tip
        );
    }

    #[test]
    fn prop_spill_pool_plan_failover_enforces_term_expiry_and_epoch_advance(
        epoch in 0_u64..(u64::MAX - 4),
        expiry_ms in 1_000_u64..100_000_u64,
        journal_tip in 0_u64..10_000_u64,
        has_holder in any::<bool>(),
    ) {
        let pool = SpillPool::default();
        let lease = WriteLease {
            holder: if has_holder {
                Some("spill-old".to_owned())
            } else {
                None
            },
            epoch,
            expires_at_ms: if has_holder { Some(expiry_ms) } else { None },
            history: Vec::new(),
        };

        if has_holder {
            // Live term (now_ms < expiry_ms) must be refused.
            let live_res = pool.plan_failover(&lease, expiry_ms.saturating_sub(1), journal_tip, 5);
            prop_assert_eq!(live_res, Err(FailoverPlanError::TermStillLive));
        }

        // Expired (or holderless) lease produces a valid plan falling back to DO when pool is empty.
        let plan_res = pool.plan_failover(&lease, expiry_ms, journal_tip, 5);
        prop_assert!(plan_res.is_ok());
        if let Ok(plan) = plan_res {
            prop_assert_eq!(plan.pre_grant_tip(), journal_tip);
            prop_assert_eq!(plan.requires_revoke(), has_holder);
            prop_assert_eq!(plan.successor(), Some(DO_WRITE_LEASE_HOLDER));
            let expected_epoch = if has_holder { epoch + 2 } else { epoch + 1 };
            prop_assert_eq!(plan.grant_epoch(), Some(expected_epoch));
            if has_holder {
                prop_assert_eq!(plan.actions().len(), 2);
                prop_assert!(matches!(plan.actions().first(), Some(LeaseAction::Revoke { .. })), "expected Some");
                prop_assert!(matches!(plan.actions().last(), Some(LeaseAction::Grant { .. })), "expected Some");
            } else {
                prop_assert_eq!(plan.actions().len(), 1);
                prop_assert!(matches!(plan.actions().first(), Some(LeaseAction::Grant { .. })), "expected Some");
            }
        }
    }

    #[test]
    fn prop_spill_pool_select_successor_tie_breaking_and_exclusion(
        tip in 100_u64..10_000_u64,
        a_holders in 0_u32..20_u32,
        b_holders in 0_u32..20_u32,
    ) {
        let mut pool = SpillPool::default();
        pool.configure("node-a");
        pool.configure("node-b");
        for cycle in 1..=u64::from(READER_OBSERVATION_CYCLES) {
            pool.observe("node-a", cycle, true, true, true, tip, tip, 5, a_holders);
            pool.observe("node-b", cycle, true, true, true, tip, tip, 5, b_holders);
        }
        prop_assert_eq!(pool.len(), 2);
        prop_assert_eq!(pool.reachable_count(), 2);
        prop_assert_eq!(pool.healthy_count(), 2);
        prop_assert_eq!(pool.eligible_count(tip, 5), 2);

        // HolderExpired excludes previous_holder ("node-a"), so "node-b" must win.
        let picked_expired = pool.select_successor(tip, 5, Some("node-a"), FailoverCause::HolderExpired);
        prop_assert_eq!(picked_expired.map(|m| m.identity.as_str()), Some("node-b"));

        // With no previous holder, fewest held worlds wins (lexical tie-break on equality).
        let picked = pool.select_successor(tip, 5, None, FailoverCause::Recovery);
        let expected = if a_holders <= b_holders { "node-a" } else { "node-b" };
        prop_assert_eq!(picked.map(|m| m.identity.as_str()), Some(expected));
    }

    #[test]
    fn prop_hotness_evaluate_short_window_healthy_and_fired_sorted_descending(
        depths in proptest::collection::vec(0_u64..100_u64, 0..=8),
        cmd_p95 in proptest::collection::vec(prop::option::of(0_u64..100_000_u64), 0..=8),
        journal_p95 in proptest::collection::vec(prop::option::of(0_u64..50_000_u64), 0..=8),
        min_samples in 1_usize..=5_usize,
    ) {
        let len = depths.len().min(cmd_p95.len()).min(journal_p95.len());
        let samples: Vec<HotnessSample> = (0..len)
            .map(|i| HotnessSample {
                at_ms: u64::try_from(i).unwrap_or(0).saturating_mul(30_000),
                commands_total: u64::try_from(i).unwrap_or(0).saturating_mul(1_000),
                queue_depth: depths[i],
                command_p95_us: cmd_p95[i],
                journal_p95_us: journal_p95[i],
            })
            .collect();
        let thresholds = HotnessThresholds {
            min_samples,
            ..HotnessThresholds::default()
        };

        let report = evaluate(&samples, &thresholds);
        prop_assert_eq!(report.samples, samples.len());
        if samples.is_empty() || samples.len() < min_samples {
            prop_assert_eq!(report.band, HotnessBand::Healthy);
            prop_assert!(report.fired.is_empty());
        } else {
            // Fired signals are always sorted worst-band first.
            for pair in report.fired.windows(2) {
                prop_assert!(pair[0].band >= pair[1].band);
            }
            let expected_band = report.fired.first().map_or(HotnessBand::Healthy, |f| f.band);
            prop_assert_eq!(report.band, expected_band);
        }

        // JSON round-trip preserves HotnessReport losslessly.
        let json = serde_json::to_string(&report);
        prop_assert!(json.is_ok());
        if let Ok(encoded) = json {
            let decoded: Result<HotnessReport, _> = serde_json::from_str(&encoded);
            prop_assert_eq!(decoded.ok(), Some(report));
        }
    }

    #[test]
    fn prop_hotness_single_spike_never_fires_latency_signals(
        spike_cmd_us in 50_000_u64..500_000_u64,
        spike_journal_us in 10_000_u64..200_000_u64,
    ) {
        let thresholds = HotnessThresholds::default();
        let samples = vec![
            HotnessSample {
                at_ms: 0,
                commands_total: 0,
                queue_depth: 1,
                command_p95_us: Some(500),
                journal_p95_us: Some(100),
            },
            HotnessSample {
                at_ms: 30_000,
                commands_total: 100,
                queue_depth: 1,
                command_p95_us: Some(spike_cmd_us),
                journal_p95_us: Some(spike_journal_us),
            },
            HotnessSample {
                at_ms: 60_000,
                commands_total: 200,
                queue_depth: 1,
                command_p95_us: Some(500),
                journal_p95_us: Some(100),
            },
        ];
        let report = evaluate(&samples, &thresholds);
        prop_assert!(!report.fired.iter().any(|f| matches!(
            f.signal,
            HotnessSignal::CommandLatency | HotnessSignal::JournalLatency
        )), "expected HotnessSignal::CommandLatency");
    }
}

#[test]
fn spill_pool_plan_failover_rejects_epoch_overflow() {
    let pool = SpillPool::default();
    let lease = WriteLease {
        holder: Some("spill-max".to_owned()),
        epoch: u64::MAX,
        expires_at_ms: Some(10),
        history: Vec::new(),
    };
    assert_eq!(
        pool.plan_failover(&lease, 10, 0, 0),
        Err(FailoverPlanError::EpochOverflow)
    );
}
