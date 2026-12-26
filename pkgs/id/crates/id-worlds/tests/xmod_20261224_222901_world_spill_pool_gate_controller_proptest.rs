//! Additive property-based tests for `id_worlds::world::spill_pool`,
//! `id_worlds::world::spill_controller`, and `id_worlds::world::spill_gate`
//! (Run `20261224-222901`).

use ed25519_dalek::SigningKey;
use id_worlds::world::spill_controller::{
    AuthenticatedReplayCursor, SPILL_CURSOR_DOMAIN, SignedCursorAuthenticator,
    SpillDispatchRefusal, sign_cursor_proof,
};
use id_worlds::world::spill_gate::{SpillDecision, SpillDeny};
use id_worlds::world::spill_pool::{PoolMember, READER_OBSERVATION_CYCLES, SpillPool};
use proptest::prelude::*;

proptest! {
    #[test]
    fn pool_member_reaches_eligibility_only_after_consecutive_in_bound_cycles(
        id in "[a-z][a-z0-9_-]{1,16}",
        tip in 10u64..100_000u64,
        max_lag in 0u64..10u64,
        lag in 0u64..10u64,
    ) {
        let mut member = PoolMember::configured(id);
        prop_assert!(!member.eligible(tip, max_lag));
        prop_assert_eq!(member.remaining_observation_cycles(), READER_OBSERVATION_CYCLES);

        let bounded_lag = lag.min(max_lag);
        let pos = tip.saturating_sub(bounded_lag);
        for cycle in 1..=u64::from(READER_OBSERVATION_CYCLES) {
            member.observe(cycle, true, true, true, pos, tip, max_lag, 0);
            let expected_rem = READER_OBSERVATION_CYCLES.saturating_sub(cycle as u8);
            prop_assert_eq!(member.remaining_observation_cycles(), expected_rem);
            prop_assert_eq!(member.lag(), Some(bounded_lag));
            prop_assert_eq!(member.is_caught_up(), bounded_lag == 0);
            if cycle < u64::from(READER_OBSERVATION_CYCLES) {
                prop_assert!(!member.eligible(tip, max_lag));
            }
        }
        prop_assert!(member.eligible(tip, max_lag));

        // An unauthenticated cycle resets the observation window immediately.
        member.observe(
            u64::from(READER_OBSERVATION_CYCLES) + 1,
            false,
            true,
            true,
            pos,
            tip,
            max_lag,
            0,
        );
        prop_assert!(!member.eligible(tip, max_lag));
        prop_assert_eq!(member.remaining_observation_cycles(), READER_OBSERVATION_CYCLES);
    }

    #[test]
    fn spill_pool_counts_and_removal_stay_consistent(
        ids in proptest::collection::vec("[a-z][a-z0-9]{1,8}", 1..10),
        tip in 100u64..10_000u64,
    ) {
        let mut pool = SpillPool::default();
        prop_assert!(pool.is_empty());

        for id in &ids {
            let _ = pool.configure(id.clone());
            prop_assert!(pool.contains(id));
        }

        let count = pool.len();
        prop_assert!(count >= 1 && count <= ids.len());
        prop_assert!(pool.reachable_count() <= count);
        prop_assert!(pool.healthy_count() <= count);
        prop_assert!(pool.eligible_count(tip, 10) <= count);

        if let Some(first) = ids.first() {
            let removed = pool.remove(first);
            prop_assert!(removed.is_some());
            prop_assert!(!pool.contains(first));
            prop_assert_eq!(pool.len(), count.saturating_sub(1));
        }
    }

    #[test]
    fn signed_cursor_authenticator_binds_holder_epoch_and_position(
        seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        holder in "[a-z][a-z0-9_-]{1,16}",
        epoch in 1u64..100_000u64,
        pos in 0u64..100_000u64,
    ) {
        prop_assume!(seed != other_seed);
        prop_assert!(!SPILL_CURSOR_DOMAIN.is_empty());

        let key = SigningKey::from_bytes(&seed);
        let other_key = SigningKey::from_bytes(&other_seed);
        let proof = sign_cursor_proof(&key, &holder, epoch, pos);
        prop_assert_eq!(proof.len(), 64);

        let mut auth = SignedCursorAuthenticator::new();
        prop_assert!(auth.is_empty());
        // Unpinned holder fails closed.
        let unpinned = AuthenticatedReplayCursor::authenticate(&auth, &holder, epoch, pos, &proof);
        prop_assert!(matches!(
            unpinned,
            Err(SpillDispatchRefusal::UnauthenticatedCursor { .. })
        ), "assertion failed");

        auth.pin(&holder, key.verifying_key());
        prop_assert!(auth.is_pinned(&holder));
        prop_assert_eq!(auth.pinned_count(), 1);

        // Exact triple authenticates.
        let Ok(cursor) = AuthenticatedReplayCursor::authenticate(&auth, &holder, epoch, pos, &proof)
        else {
            return Err(TestCaseError::fail("valid cursor proof failed to authenticate"));
        };
        prop_assert_eq!(cursor.holder(), holder.as_str());
        prop_assert_eq!(cursor.epoch(), epoch);
        prop_assert_eq!(cursor.replayed_position(), pos);

        // Mismatched epoch, position, or signing key fails closed.
        prop_assert!(AuthenticatedReplayCursor::authenticate(
            &auth,
            &holder,
            epoch.wrapping_add(1),
            pos,
            &proof,
        )
        .is_err());
        prop_assert!(AuthenticatedReplayCursor::authenticate(
            &auth,
            &holder,
            epoch,
            pos.wrapping_add(1),
            &proof,
        )
        .is_err());
        let wrong_proof = sign_cursor_proof(&other_key, &holder, epoch, pos);
        prop_assert!(
            AuthenticatedReplayCursor::authenticate(&auth, &holder, epoch, pos, &wrong_proof)
                .is_err()
        );

        prop_assert!(auth.unpin(&holder).is_some());
        prop_assert!(!auth.is_pinned(&holder));
    }

    #[test]
    fn spill_decision_predicates_partition_allow_and_deny(
        lag in 1u64..10_000u64,
        pos in 0u64..10_000u64,
    ) {
        let allow = SpillDecision::Allow;
        prop_assert!(allow.is_allow());
        prop_assert!(!allow.is_deny());
        prop_assert!(allow.denial_reasons().is_empty());
        prop_assert!(!allow.has_residency_denial());
        prop_assert!(!allow.has_lease_denial());
        prop_assert!(!allow.has_replay_pending());

        let deny_replay = SpillDeny::ReplayPending {
            replayed_position: pos,
            target_position: pos.saturating_add(lag),
        };
        prop_assert!(deny_replay.is_replay_pending());
        prop_assert_eq!(deny_replay.replay_lag(), Some(lag));

        let decision = SpillDecision::Deny {
            reasons: vec![deny_replay],
        };
        prop_assert!(decision.is_deny());
        prop_assert!(!decision.is_allow());
        prop_assert!(decision.has_replay_pending());
        prop_assert_eq!(decision.denial_reasons().len(), 1);
    }
}
