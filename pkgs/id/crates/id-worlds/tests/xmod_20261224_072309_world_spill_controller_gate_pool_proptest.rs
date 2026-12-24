//! Cross-module property-based integration tests for `world::spill_controller`,
//! `world::spill_gate`, and `world::spill_pool` (Refs #20785).

use ed25519_dalek::SigningKey;
use id_core::residency::{Evidence, EvidenceVerifier, Scope};
use id_worlds::world::WriteLease;
use id_worlds::world::spill_controller::{
    AuthenticatedReplayCursor, SignedCursorAuthenticator, SpillDispatchRefusal, sign_cursor_proof,
};
use id_worlds::world::spill_gate::{SpillDecision, SpillDeny, dispatch_spill, evaluate_spill};
use id_worlds::world::spill_pool::{FailoverCause, READER_OBSERVATION_CYCLES, SpillPool};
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

proptest! {
    #[test]
    fn signed_cursor_authenticator_round_trip_and_tamper_rejection(
        seed in any::<[u8; 32]>(),
        holder_idx in 0_u32..1000,
        epoch in 1_u64..10_000,
        replayed_position in 0_u64..100_000,
        flip_index in 0_usize..64,
    ) {
        let holder = format!("spill-host-{holder_idx}");
        let key = SigningKey::from_bytes(&seed);
        let auth = SignedCursorAuthenticator::new().with_pinned(holder.clone(), key.verifying_key());
        prop_assert!(auth.is_pinned(&holder));
        prop_assert_eq!(auth.pinned_count(), 1);

        let proof = sign_cursor_proof(&key, &holder, epoch, replayed_position);
        prop_assert_eq!(proof.len(), 64);

        let verified = match AuthenticatedReplayCursor::authenticate(
            &auth,
            holder.clone(),
            epoch,
            replayed_position,
            &proof,
        ) {
            Ok(cursor) => cursor,
            Err(err) => return Err(TestCaseError::fail(format!("valid proof rejected: {err:?}"))),
        };
        prop_assert_eq!(verified.holder(), holder.as_str());
        prop_assert_eq!(verified.epoch(), epoch);
        prop_assert_eq!(verified.replayed_position(), replayed_position);

        let wrong_epoch = AuthenticatedReplayCursor::authenticate(
            &auth,
            holder.clone(),
            epoch.saturating_add(1),
            replayed_position,
            &proof,
        );
        prop_assert!(matches!(
            wrong_epoch,
            Err(SpillDispatchRefusal::UnauthenticatedCursor { .. })
        ), "expected Err");

        let wrong_pos = AuthenticatedReplayCursor::authenticate(
            &auth,
            holder.clone(),
            epoch,
            replayed_position.saturating_add(1),
            &proof,
        );
        prop_assert!(matches!(
            wrong_pos,
            Err(SpillDispatchRefusal::UnauthenticatedCursor { .. })
        ), "expected Err");

        let mut tampered = proof;
        tampered[flip_index] ^= 0x01;
        let bad_sig = AuthenticatedReplayCursor::authenticate(
            &auth,
            holder,
            epoch,
            replayed_position,
            &tampered,
        );
        prop_assert!(matches!(
            bad_sig,
            Err(SpillDispatchRefusal::UnauthenticatedCursor { .. })
        ), "expected Err");
    }

    #[test]
    fn evaluate_spill_and_dispatch_spill_enforce_replay_boundary_and_lease_term(
        grant_pos in 1_u64..10_000,
        replayed_pos in 0_u64..12_000,
        expires_at_ms in 10_000_u64..100_000,
        now_ms in 1_000_u64..120_000,
        payload in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let holder = "spill-node-alpha";
        let mut lease = WriteLease::bootstrap();
        if let Err(err) = lease.apply_handoff("do", holder, 1, Some(expires_at_ms), grant_pos) {
            return Err(TestCaseError::fail(format!("apply_handoff failed: {err}")));
        }

        let verifier = AllowAllVerifier;
        let decision = evaluate_spill(
            &Scope::Unscoped,
            &[],
            &lease,
            holder,
            1,
            replayed_pos,
            100,
            now_ms,
            &verifier,
        );

        let should_allow = now_ms < expires_at_ms && replayed_pos >= grant_pos;
        prop_assert_eq!(decision.is_allow(), should_allow);

        let mut sent = Vec::new();
        let dispatch = dispatch_spill(&decision, &payload, |bytes| sent.extend_from_slice(bytes));
        if should_allow {
            prop_assert!(dispatch.is_ok());
            prop_assert_eq!(sent, payload);
        } else {
            prop_assert!(dispatch.is_err());
            prop_assert!(sent.is_empty());
        }
    }

    #[test]
    fn dual_writer_spill_is_impossible_for_foreign_holder_or_stale_epoch(
        grant_pos in 1_u64..5_000,
        stale_epoch in 2_u64..50,
        payload in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        let mut lease = WriteLease::bootstrap();
        if let Err(err) = lease.apply_handoff("do", "holder-a", 1, Some(50_000), grant_pos) {
            return Err(TestCaseError::fail(format!("apply_handoff failed: {err}")));
        }
        let verifier = AllowAllVerifier;

        let foreign = evaluate_spill(
            &Scope::Unscoped,
            &[],
            &lease,
            "holder-b",
            1,
            grant_pos,
            100,
            10_000,
            &verifier,
        );
        match &foreign {
            SpillDecision::Deny(reasons) => {
                prop_assert!(reasons.iter().any(|r| matches!(r, SpillDeny::Lease(_))));
            }
            SpillDecision::Allow => {
                return Err(TestCaseError::fail("foreign holder must never pass spill gate"));
            }
        }

        let wrong_epoch = evaluate_spill(
            &Scope::Unscoped,
            &[],
            &lease,
            "holder-a",
            stale_epoch,
            grant_pos,
            100,
            10_000,
            &verifier,
        );
        prop_assert!(!wrong_epoch.is_allow());

        let mut sent = false;
        prop_assert!(dispatch_spill(&foreign, &payload, |_| sent = true).is_err());
        prop_assert!(!sent);
        prop_assert!(dispatch_spill(&wrong_epoch, &payload, |_| sent = true).is_err());
        prop_assert!(!sent);
    }

    #[test]
    fn spill_pool_observation_window_gates_eligibility_strictly(
        cycles in 0_u8..16,
        journal_tip in 100_u64..10_000,
        max_lag in 0_u64..50,
    ) {
        let mut pool = SpillPool::default();
        pool.configure("node-1");

        for cycle in 1..=u64::from(cycles) {
            pool.observe(
                "node-1",
                cycle,
                true,
                true,
                true,
                journal_tip,
                journal_tip,
                max_lag,
                0,
            );
        }

        let expected_eligible = cycles >= READER_OBSERVATION_CYCLES;
        prop_assert_eq!(pool.eligible_count(journal_tip, max_lag) == 1, expected_eligible);

        pool.observe(
            "node-1",
            u64::from(cycles) + 1,
            true,
            false,
            true,
            journal_tip,
            journal_tip,
            max_lag,
            0,
        );
        prop_assert_eq!(pool.eligible_count(journal_tip, max_lag), 0);
    }

    #[test]
    fn spill_pool_successor_selection_excludes_expired_holder_and_is_deterministic(
        seed in any::<[u8; 32]>(),
        journal_tip in 10_u64..50_000,
        holder_count_a in 0_u32..10,
        holder_count_b in 0_u32..10,
    ) {
        let mut pool = SpillPool::default();
        pool.configure("node-a");
        pool.configure("node-b");

        for cycle in 1..=u64::from(READER_OBSERVATION_CYCLES) {
            pool.observe("node-a", cycle, true, true, true, journal_tip, journal_tip, 0, holder_count_a);
            pool.observe("node-b", cycle, true, true, true, journal_tip, journal_tip, 0, holder_count_b);
        }

        let selected = match pool.select_successor(
            journal_tip,
            0,
            Some("node-a"),
            FailoverCause::HolderExpired,
        ) {
            Some(member) => member,
            None => return Err(TestCaseError::fail("expected eligible successor node-b")),
        };
        prop_assert_eq!(selected.identity.as_str(), "node-b");

        let key = SigningKey::from_bytes(&seed);
        let auth = SignedCursorAuthenticator::new().with_pinned(selected.identity.clone(), key.verifying_key());
        let proof = sign_cursor_proof(&key, &selected.identity, 1, journal_tip);
        let cursor = match AuthenticatedReplayCursor::authenticate(
            &auth,
            selected.identity.clone(),
            1,
            journal_tip,
            &proof,
        ) {
            Ok(c) => c,
            Err(err) => return Err(TestCaseError::fail(format!("cursor auth failed: {err:?}"))),
        };

        let mut lease = WriteLease::bootstrap();
        if let Err(err) = lease.apply_handoff("do", cursor.holder(), cursor.epoch(), Some(60_000), journal_tip) {
            return Err(TestCaseError::fail(format!("handoff failed: {err}")));
        }
        let verifier = AllowAllVerifier;
        let decision = evaluate_spill(
            &Scope::Unscoped,
            &[],
            &lease,
            cursor.holder(),
            cursor.epoch(),
            cursor.replayed_position(),
            100,
            1_000,
            &verifier,
        );
        prop_assert!(decision.is_allow());
    }
}
