#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

#[path = "../src/federation/slices/b01_key_lifecycle.rs"]
mod b01_key_lifecycle;
#[path = "../src/federation/slices/b02_key_revocation.rs"]
mod b02_key_revocation;
#[path = "../src/federation/slices/b03_replay_guard.rs"]
mod b03_replay_guard;

use b01_key_lifecycle::KeyLineage;
use b02_key_revocation::{
    Decision, DenyReason, HistoricalValidity, RevocationReason, RevocationRecord,
    RevocationRegistry, RevocationSubject,
};
use b03_replay_guard::{FreshnessWindow, PresentedEvent, ReplayError, ReplayGuard};
use ed25519_dalek::{Signer as _, SigningKey};
use proptest::prelude::*;

fn non_zero_event_id(mut id: [u8; 32]) -> [u8; 32] {
    if id == [0u8; 32] {
        id[0] = 1;
    }
    id
}

proptest! {
    #[test]
    fn rotation_preserves_b01_verification_and_b03_replay_rejects_duplicate(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        raw_event_id in any::<[u8; 32]>(),
        payload_digest in any::<[u8; 32]>(),
        enroll_at in 100u64..10_000,
        sign_offset in 0u64..50,
        rotate_gap in 51u64..200,
        overlap in 10u64..100,
    ) {
        prop_assume!(seed_a != seed_b);
        let sk_a = SigningKey::from_bytes(&seed_a);
        let vk_a = sk_a.verifying_key().to_bytes();
        let vk_b = SigningKey::from_bytes(&seed_b).verifying_key().to_bytes();

        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.enroll(vk_a, enroll_at).unwrap(), 1);

        let issued_at = enroll_at + sign_offset;
        let event_id = non_zero_event_id(raw_event_id);
        let mut msg = Vec::with_capacity(64);
        msg.extend_from_slice(&event_id);
        msg.extend_from_slice(&payload_digest);
        let sig = sk_a.sign(&msg).to_bytes();

        // Rotate to generation 2 after the event was signed.
        let rotate_at = enroll_at + rotate_gap;
        prop_assert_eq!(lineage.rotate(vk_b, rotate_at, overlap).unwrap(), 2);

        // B01 verifies the pre-rotation event under generation 1.
        let att = lineage.verify_at(&vk_a, &msg, &sig, issued_at).unwrap();
        prop_assert_eq!(att.generation, 1);

        // B03 admits the event once inside the freshness window, then rejects replay.
        let window = FreshnessWindow {
            max_age: 600,
            max_future_skew: 30,
        };
        let mut guard = ReplayGuard::new(window, 16);
        let presented = PresentedEvent {
            event_id,
            payload_digest,
            issued_at,
        };
        prop_assert!(guard.admit(presented, issued_at).is_ok());
        prop_assert_eq!(
            guard.admit(presented, issued_at + 1),
            Err(ReplayError::Replay {
                event_id,
                first_seen_at: issued_at,
            })
        );
    }

    #[test]
    fn b02_revocation_blocks_new_admission_and_quarantines_affected_without_touching_rotated_key(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        enroll_at in 100u64..1_000,
        admit_offset in 10u64..100,
    ) {
        prop_assume!(seed_a != seed_b);
        let vk_a = SigningKey::from_bytes(&seed_a).verifying_key().to_bytes();
        let vk_b = SigningKey::from_bytes(&seed_b).verifying_key().to_bytes();

        let mut lineage = KeyLineage::new();
        lineage.enroll(vk_a, enroll_at).unwrap();
        lineage.rotate(vk_b, enroll_at + 50, 20).unwrap();

        let admit_at = enroll_at + admit_offset;
        let mut reg = RevocationRegistry::new();
        reg.admit(
            "rec-a".to_owned(),
            vk_a,
            "peer-1".to_owned(),
            admit_at,
            1,
            None,
            b"bytes-a".to_vec(),
        )
        .unwrap();
        reg.admit(
            "rec-b".to_owned(),
            vk_b,
            "peer-1".to_owned(),
            admit_at,
            2,
            None,
            b"bytes-b".to_vec(),
        )
        .unwrap();

        // Revoke key A effective from enroll_at.
        let rev = RevocationRecord {
            record_id: "rev-a".to_owned(),
            subject: RevocationSubject::Key(vk_a),
            effective_from: enroll_at,
            effective_until: None,
            reason: RevocationReason::KeyCompromise,
            recorded_at: admit_at + 10,
        };
        let affected = reg.apply_revocation(rev).unwrap();
        prop_assert_eq!(affected, vec!["rec-a".to_owned()]);

        // Key A is blocked; rotated key B stays allowed and valid.
        prop_assert_eq!(
            reg.admission_decision(&vk_a, "peer-1", admit_at + 10),
            Decision::Deny(DenyReason::RevokedKey)
        );
        prop_assert_eq!(
            reg.admission_decision(&vk_b, "peer-1", admit_at + 10),
            Decision::Allow
        );
        prop_assert_eq!(
            reg.find_record("rec-a").unwrap().status.historical_validity(),
            HistoricalValidity::Indeterminate
        );
        prop_assert_eq!(
            reg.find_record("rec-b").unwrap().status.historical_validity(),
            HistoricalValidity::Valid
        );
    }

    #[test]
    fn b03_distinct_event_ids_with_same_payload_both_admit_while_conflicting_payload_rejected(
        raw_id1 in any::<[u8; 32]>(),
        raw_id2 in any::<[u8; 32]>(),
        digest1 in any::<[u8; 32]>(),
        digest2 in any::<[u8; 32]>(),
        now in 1_000u64..100_000,
    ) {
        let id1 = non_zero_event_id(raw_id1);
        let id2 = non_zero_event_id(raw_id2);
        prop_assume!(id1 != id2);
        prop_assume!(digest1 != digest2);

        let window = FreshnessWindow {
            max_age: 600,
            max_future_skew: 30,
        };
        let mut guard = ReplayGuard::new(window, 16);

        let ev1 = PresentedEvent {
            event_id: id1,
            payload_digest: digest1,
            issued_at: now,
        };
        let ev2_same_payload = PresentedEvent {
            event_id: id2,
            payload_digest: digest1,
            issued_at: now,
        };
        let ev1_conflict = PresentedEvent {
            event_id: id1,
            payload_digest: digest2,
            issued_at: now,
        };

        prop_assert!(guard.admit(ev1, now).is_ok());
        prop_assert!(guard.admit(ev2_same_payload, now).is_ok());
        prop_assert!(matches!(
            guard.admit(ev1_conflict, now),
            Err(ReplayError::BindingConflict { .. })
        ), "expected Err(BindingConflict)");
    }

    #[test]
    fn b03_expired_event_rejected_even_if_never_seen(
        raw_id in any::<[u8; 32]>(),
        digest in any::<[u8; 32]>(),
        issued_at in 100u64..10_000,
        max_age in 10u64..600,
        extra in 1u64..500,
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew: 30,
        };
        let mut guard = ReplayGuard::new(window, 8);
        let ev = PresentedEvent {
            event_id: non_zero_event_id(raw_id),
            payload_digest: digest,
            issued_at,
        };
        let now = issued_at + max_age + extra;
        prop_assert!(matches!(
            guard.admit(ev, now),
            Err(ReplayError::Expired { .. })
        ), "expected Err(Expired)");
        prop_assert_eq!(guard.ledger_len(), 0);
    }
}
