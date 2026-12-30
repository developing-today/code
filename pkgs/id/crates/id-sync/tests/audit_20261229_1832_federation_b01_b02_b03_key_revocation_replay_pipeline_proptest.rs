//! Cross-module property-based tests for the `id-sync` federation B01/B02/B03
//! pipeline: key lifecycle enrollment/rotation (`b01_key_lifecycle`),
//! retroactive revocation quarantine and rotated-key re-attestation
//! (`b02_key_revocation`), and bounded freshness/replay/binding enforcement
//! (`b03_replay_guard`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b01_key_lifecycle::{KeyLineage, LifecycleError};
use id_sync::federation::slices::b02_key_revocation::{
    Decision, DenyReason, RevalidationEvidence, RevalidationMethod, RevocationReason,
    RevocationRecord, RevocationRegistry, RevocationSubject,
};
use id_sync::federation::slices::b03_replay_guard::{
    FreshnessWindow, PresentedEvent, ReplayError, ReplayGuard,
};
use proptest::prelude::*;

fn key_from_seed(seed: u8) -> SigningKey {
    let mut bytes = [0u8; 32];
    bytes.fill(seed.wrapping_add(61));
    bytes[0] = seed;
    bytes[31] = seed.wrapping_mul(23).wrapping_add(13);
    SigningKey::from_bytes(&bytes)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(40))]

    #[test]
    fn prop_key_rotation_revocation_quarantine_and_reattestation(
        k1_seed in 1u8..=40u8,
        k2_seed in 41u8..=80u8,
        enroll_at in 100u64..=500u64,
        rot_delta in 10u64..=100u64,
        overlap in 10u64..=100u64,
        payload in prop::collection::vec(any::<u8>(), 1..=128),
    ) {
        let k1 = key_from_seed(k1_seed);
        let k2 = key_from_seed(k2_seed);
        let pk1 = k1.verifying_key().to_bytes();
        let pk2 = k2.verifying_key().to_bytes();

        // B01: Enroll gen-1 key and rotate to gen-2 with bounded overlap.
        let mut lineage = KeyLineage::new();
        let g1 = lineage.enroll(pk1, enroll_at).expect("enroll gen 1");
        prop_assert_eq!(g1, 1);

        let rot_at = enroll_at + rot_delta;
        let g2 = lineage.rotate(pk2, rot_at, overlap).expect("rotate gen 2");
        prop_assert_eq!(g2, 2);

        // During overlap both generations verify; after overlap only gen-2 verifies.
        let sig1 = k1.sign(&payload).to_bytes();
        let sig2 = k2.sign(&payload).to_bytes();
        let attr1 = lineage.verify_at(&pk1, &payload, &sig1, rot_at).expect("gen 1 valid at rot_at");
        prop_assert_eq!(attr1.generation, 1);
        let attr2 = lineage.verify_at(&pk2, &payload, &sig2, rot_at).expect("gen 2 valid at rot_at");
        prop_assert_eq!(attr2.generation, 2);

        let after_overlap = rot_at + overlap + 1;
        let expired = lineage.verify_at(&pk1, &payload, &sig1, after_overlap);
        prop_assert!(matches!(expired, Err(LifecycleError::KeyNotValidAtTime { generation: 1, .. })), "expected KeyNotValidAtTime generation 1");
        prop_assert_eq!(lineage.active_generations_at(after_overlap), vec![2]);

        // B02: Admit a record signed by gen-1, retroactively revoke gen-1, then re-attest with gen-2.
        let mut rev = RevocationRegistry::new();
        rev.admit(
            "rec-1".to_owned(),
            pk1,
            "peer-alpha".to_owned(),
            rot_at,
            1,
            Some(rot_at),
            payload.clone(),
        )
        .expect("admit rec-1");
        prop_assert_eq!(rev.quarantined_count(), 0);
        prop_assert_eq!(rev.releasable_count(), 1);

        let affected = rev
            .apply_revocation(RevocationRecord {
                record_id: "rev-1".to_owned(),
                subject: RevocationSubject::Key(pk1),
                effective_from: enroll_at,
                effective_until: None,
                reason: RevocationReason::KeyCompromise,
                recorded_at: after_overlap,
            })
            .expect("apply revocation");
        prop_assert_eq!(affected, vec!["rec-1".to_owned()]);
        prop_assert_eq!(rev.quarantined_count(), 1);
        prop_assert_eq!(rev.releasable_count(), 0);
        prop_assert_eq!(
            rev.admission_decision(&pk1, "peer-alpha", after_overlap),
            Decision::Deny(DenyReason::RevokedKey)
        );
        prop_assert_eq!(
            rev.admission_decision(&pk2, "peer-alpha", after_overlap),
            Decision::Allow
        );

        // Re-attest the quarantined record using the unrevoked gen-2 key.
        let method = rev
            .revalidate(
                "rec-1",
                &RevalidationEvidence::Reattested {
                    key: pk2,
                    signature: sig2,
                },
                after_overlap,
            )
            .expect("reattest succeeds");
        prop_assert_eq!(method, RevalidationMethod::Reattestation);
        prop_assert_eq!(rev.quarantined_count(), 0);
        prop_assert_eq!(rev.releasable_count(), 1);
    }

    #[test]
    fn prop_replay_guard_at_most_once_binding_clock_and_saturation(
        ev1_tail in any::<[u8; 31]>(),
        ev2_tail in any::<[u8; 31]>(),
        ev3_tail in any::<[u8; 31]>(),
        p1 in any::<[u8; 32]>(),
        p2 in any::<[u8; 32]>(),
        now in 1_000u64..=10_000u64,
    ) {
        prop_assume!(p1 != p2);
        let mut id1 = [1u8; 32];
        id1[1..].copy_from_slice(&ev1_tail);
        let mut id2 = [2u8; 32];
        id2[1..].copy_from_slice(&ev2_tail);
        let mut id3 = [3u8; 32];
        id3[1..].copy_from_slice(&ev3_tail);

        let window = FreshnessWindow {
            max_age: 60,
            max_future_skew: 10,
        };
        let mut guard = ReplayGuard::new(window, 2);

        // All-zero event_id is rejected as malformed.
        let malformed = guard.admit(
            PresentedEvent {
                event_id: [0u8; 32],
                payload_digest: p1,
                issued_at: now,
            },
            now,
        );
        prop_assert!(matches!(malformed, Err(ReplayError::MalformedEnvelope { .. })), "expected MalformedEnvelope");

        // First admission succeeds.
        let ev1 = PresentedEvent {
            event_id: id1,
            payload_digest: p1,
            issued_at: now,
        };
        prop_assert!(guard.admit(ev1, now).is_ok());
        prop_assert!(guard.contains(&id1));

        // Identical replay is refused with Replay.
        prop_assert!(matches!(
            guard.admit(ev1, now + 1),
            Err(ReplayError::Replay { .. })
        ), "expected Replay");

        // Reusing id1 with a different payload digest is refused with BindingConflict.
        let conflicting = PresentedEvent {
            event_id: id1,
            payload_digest: p2,
            issued_at: now,
        };
        prop_assert!(matches!(
            guard.admit(conflicting, now + 1),
            Err(ReplayError::BindingConflict { .. })
        ), "expected BindingConflict");

        // Clock regression fails closed.
        let ev2 = PresentedEvent {
            event_id: id2,
            payload_digest: p2,
            issued_at: now,
        };
        prop_assert!(matches!(
            guard.admit(ev2, now),
            Err(ReplayError::ClockRegressed { .. })
        ), "expected ClockRegressed");

        // Second distinct event saturates capacity=2; third is refused with LedgerSaturated.
        prop_assert!(guard.admit(ev2, now + 2).is_ok());
        prop_assert!(guard.is_saturated());
        let ev3 = PresentedEvent {
            event_id: id3,
            payload_digest: p1,
            issued_at: now + 2,
        };
        prop_assert!(matches!(
            guard.admit(ev3, now + 2),
            Err(ReplayError::LedgerSaturated { capacity: 2 })
        ), "expected LedgerSaturated capacity 2");
    }
}
