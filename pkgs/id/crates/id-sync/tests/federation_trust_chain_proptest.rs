#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Cross-module property-based tests covering federation trust slices
//! B01 (`key_lifecycle`), B02 (`key_revocation`), and B03 (`replay_guard`).

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b01_key_lifecycle::{KeyLineage, LifecycleError};
use id_sync::federation::slices::b02_key_revocation::{
    Decision, DenyReason, HistoricalValidity, RecordStatus, RevocationError, RevocationReason,
    RevocationRecord, RevocationRegistry, RevocationSubject,
};
use id_sync::federation::slices::b03_replay_guard::{
    FreshnessWindow, PresentedEvent, ReplayError, ReplayGuard,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn key_lineage_rotation_overlap_and_revocation_override_invariants(
        seed1 in any::<[u8; 32]>(),
        seed2 in any::<[u8; 32]>(),
        enroll_at in 10u64..1_000,
        rotate_delta in 1u64..500,
        overlap in 0u64..500,
        msg in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let key1 = SigningKey::from_bytes(&seed1);
        let key2 = SigningKey::from_bytes(&seed2);
        let vk1 = key1.verifying_key().to_bytes();
        let vk2 = key2.verifying_key().to_bytes();
        prop_assume!(vk1 != vk2);

        let rotate_at = enroll_at.saturating_add(rotate_delta);
        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.enroll(vk1, enroll_at).unwrap(), 1);
        prop_assert_eq!(lineage.rotate(vk2, rotate_at, overlap).unwrap(), 2);

        let sig1 = key1.sign(&msg).to_bytes();
        let sig2 = key2.sign(&msg).to_bytes();

        // Key 1 remains valid at enroll_at and at rotate_at (within overlap).
        let attr1 = lineage.verify_at(&vk1, &msg, &sig1, enroll_at).unwrap();
        prop_assert_eq!(attr1.generation, 1);
        let attr2 = lineage.verify_at(&vk2, &msg, &sig2, rotate_at).unwrap();
        prop_assert_eq!(attr2.generation, 2);

        // Key 1 is rejected strictly after rotate_at + overlap.
        let after_overlap = rotate_at.saturating_add(overlap).saturating_add(1);
        if after_overlap > rotate_at.saturating_add(overlap) {
            prop_assert!(matches!(
                lineage.verify_at(&vk1, &msg, &sig1, after_overlap),
                Err(LifecycleError::KeyNotValidAtTime { generation: 1, .. })
            ), "expected Err(KeyNotValidAtTime)");
        }

        // Cross-slice invariant: even while Key 1 is valid in KeyLineage at
        // `rotate_at`, revoking Key 1 effective at `rotate_at` denies both
        // admission and relay in RevocationRegistry and quarantines records
        // admitted at/after `rotate_at` while only flagging earlier ones.
        let mut registry = RevocationRegistry::new();
        registry
            .admit("rec-before".to_owned(), vk1, "peer-a".to_owned(), enroll_at, 1, None, msg.clone())
            .unwrap();
        registry
            .admit("rec-at".to_owned(), vk1, "peer-a".to_owned(), rotate_at, 1, None, msg)
            .unwrap();

        let rev = RevocationRecord {
            record_id: "rev-1".to_owned(),
            subject: RevocationSubject::Key(vk1),
            effective_from: rotate_at,
            effective_until: None,
            reason: RevocationReason::KeyCompromise,
            recorded_at: rotate_at.saturating_add(1),
        };
        let affected = registry.apply_revocation(rev).unwrap();
        prop_assert_eq!(affected, vec!["rec-before".to_owned(), "rec-at".to_owned()]);
        prop_assert_eq!(
            registry.admission_decision(&vk1, "peer-a", rotate_at),
            Decision::Deny(DenyReason::RevokedKey)
        );
        prop_assert_eq!(
            registry.relay_decision(&vk1, "peer-a", rotate_at),
            Decision::Deny(DenyReason::RevokedKey)
        );
        // Key 2 remains unaffected.
        prop_assert_eq!(
            registry.admission_decision(&vk2, "peer-a", rotate_at),
            Decision::Allow
        );

        let before_rec = registry.find_record("rec-before").unwrap();
        let at_rec = registry.find_record("rec-at").unwrap();
        prop_assert!(matches!(before_rec.status, RecordStatus::Flagged { .. }), "expected Flagged");
        prop_assert!(matches!(at_rec.status, RecordStatus::Quarantined { .. }), "expected Quarantined");
        prop_assert_eq!(
            at_rec.status.historical_validity(),
            HistoricalValidity::Quarantined
        );
    }

    #[test]
    fn revocation_rejects_inverted_intervals_and_duplicate_ids(
        key in any::<[u8; 32]>(),
        from in 2u64..10_000,
        under in 1u64..100,
    ) {
        let mut registry = RevocationRegistry::new();
        let until = from.saturating_sub(under);
        if until <= from {
            let inverted = RevocationRecord {
                record_id: "rev-inv".to_owned(),
                subject: RevocationSubject::Key(key),
                effective_from: from,
                effective_until: Some(until),
                reason: RevocationReason::AdministrativeDisable,
                recorded_at: from,
            };
            prop_assert!(matches!(
                registry.apply_revocation(inverted),
                Err(RevocationError::InvertedInterval { .. })
            ), "expected Err(InvertedInterval)");
        }

        let valid = RevocationRecord {
            record_id: "rev-ok".to_owned(),
            subject: RevocationSubject::Peer("peer-x".to_owned()),
            effective_from: from,
            effective_until: Some(from.saturating_add(10)),
            reason: RevocationReason::AdministrativeDisable,
            recorded_at: from,
        };
        registry.apply_revocation(valid.clone()).unwrap();
        prop_assert!(matches!(
            registry.apply_revocation(valid),
            Err(RevocationError::DuplicateRevocationId(_))
        ));
    }

    #[test]
    fn replay_guard_enforces_freshness_replay_conflict_and_clock_monotonicity(
        event_id in any::<[u8; 32]>().prop_filter("non-zero event id", |id| *id != [0u8; 32]),
        payload_a in any::<[u8; 32]>(),
        payload_b in any::<[u8; 32]>(),
        max_age in 1u64..1_000,
        max_future_skew in 0u64..200,
        issued_at in 500u64..10_000,
    ) {
        prop_assume!(payload_a != payload_b);
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut guard = ReplayGuard::new(window, 16);

        let ev_a = PresentedEvent {
            event_id,
            payload_digest: payload_a,
            issued_at,
        };
        let ev_conflict = PresentedEvent {
            event_id,
            payload_digest: payload_b,
            issued_at,
        };

        // First admission at `issued_at` succeeds.
        prop_assert!(guard.admit(ev_a, issued_at).is_ok());
        // Exact replay fails with Replay.
        prop_assert!(matches!(
            guard.admit(ev_a, issued_at),
            Err(ReplayError::Replay { .. })
        ), "expected Err(Replay)");
        // Same ID with different payload fails with BindingConflict.
        prop_assert!(matches!(
            guard.admit(ev_conflict, issued_at),
            Err(ReplayError::BindingConflict { .. })
        ), "expected Err(BindingConflict)");
        // Backwards clock fails closed with ClockRegressed.
        prop_assert!(matches!(
            guard.admit(ev_a, issued_at - 1),
            Err(ReplayError::ClockRegressed { .. })
        ), "expected Err(ClockRegressed)");
        // Presentation strictly after `fresh_until` fails with Expired.
        let expired_now = window.fresh_until(issued_at).saturating_add(1);
        prop_assert!(matches!(
            guard.admit(ev_a, expired_now),
            Err(ReplayError::Expired { .. })
        ), "expected Err(Expired)");
    }

    #[test]
    fn replay_guard_rejects_all_zero_id_and_saturates_fresh_until(
        max_age in 1u64..10_000,
        payload in any::<[u8; 32]>(),
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew: 5,
        };
        prop_assert_eq!(window.fresh_until(u64::MAX), u64::MAX);
        let mut guard = ReplayGuard::new(window, 4);
        let bad = PresentedEvent {
            event_id: [0u8; 32],
            payload_digest: payload,
            issued_at: 100,
        };
        prop_assert!(matches!(
            guard.admit(bad, 100),
            Err(ReplayError::MalformedEnvelope { .. })
        ), "expected Err(MalformedEnvelope)");
    }
}
