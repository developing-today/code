//! Cross-module property-based tests for `b01_key_lifecycle` × `b02_key_revocation`.
//!
//! Verifies key lineage enrollment, rotation overlap windows, historical
//! verification preservation, boundary saturation, and emergency revocation
//! admission/relay blocking, quarantine/flagging sweeps, and explicit witness
//! revalidation.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::federation::slices::b01_key_lifecycle::{KeyLineage, LifecycleError};
use id_sync::federation::slices::b02_key_revocation::{
    Decision, DenyReason, HistoricalValidity, RecordStatus, RevalidationEvidence,
    RevalidationMethod, RevocationError, RevocationReason, RevocationRecord, RevocationRegistry,
    RevocationSubject,
};
use proptest::prelude::*;

fn arb_reason() -> impl Strategy<Value = RevocationReason> {
    prop_oneof![
        Just(RevocationReason::KeyCompromise),
        Just(RevocationReason::PeerCompromise),
        Just(RevocationReason::AdministrativeDisable),
    ]
}

proptest! {
    #[test]
    fn b01_lineage_rotation_preserves_history_and_enforces_overlap(
        seed1 in any::<[u8; 32]>(),
        seed2 in any::<[u8; 32]>(),
        enroll_at in 0u64..10_000,
        delta in 1u64..10_000,
        overlap in 0u64..10_000,
        msg in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let sk1 = SigningKey::from_bytes(&seed1);
        let vk1 = sk1.verifying_key().to_bytes();
        let sk2 = SigningKey::from_bytes(&seed2);
        let vk2 = sk2.verifying_key().to_bytes();
        prop_assume!(vk1 != vk2);

        let mut lineage = KeyLineage::new();
        // Rotating before enrollment fails closed.
        prop_assert_eq!(lineage.rotate(vk2, enroll_at, overlap), Err(LifecycleError::NotEnrolled));

        let g1 = lineage.enroll(vk1, enroll_at).unwrap();
        prop_assert_eq!(g1, 1);
        prop_assert_eq!(lineage.enroll(vk2, enroll_at), Err(LifecycleError::AlreadyEnrolled));

        // Non-monotonic rotation fails closed.
        prop_assert_eq!(
            lineage.rotate(vk2, enroll_at, overlap),
            Err(LifecycleError::NonMonotonicRotation {
                current_from: enroll_at,
                at: enroll_at,
            })
        );

        let rotate_at = enroll_at.saturating_add(delta);
        // Duplicate key fails closed.
        prop_assert_eq!(
            lineage.rotate(vk1, rotate_at, overlap),
            Err(LifecycleError::DuplicateKey)
        );

        let g2 = lineage.rotate(vk2, rotate_at, overlap).unwrap();
        prop_assert_eq!(g2, 2);
        prop_assert_eq!(lineage.generations().len(), 2);
        prop_assert_eq!(lineage.generations()[0].superseded_by, Some(2));
        prop_assert_eq!(lineage.generations()[1].supersedes, Some(1));

        let sig1 = sk1.sign(&msg).to_bytes();
        let sig2 = sk2.sign(&msg).to_bytes();

        // Historical event signed under gen 1 at enroll_at still verifies and attributes to gen 1.
        let attr1 = lineage.verify_at(&vk1, &msg, &sig1, enroll_at).unwrap();
        prop_assert_eq!(attr1.generation, 1);
        prop_assert_eq!(attr1.fingerprint.len(), 64);

        // At rotate_at, gen 2 is valid.
        let attr2 = lineage.verify_at(&vk2, &msg, &sig2, rotate_at).unwrap();
        prop_assert_eq!(attr2.generation, 2);

        // At end of overlap (exclusive), gen 1 is no longer valid for new signatures.
        let overlap_end = rotate_at.saturating_add(overlap);
        prop_assert_eq!(
            lineage.verify_at(&vk1, &msg, &sig1, overlap_end),
            Err(LifecycleError::KeyNotValidAtTime {
                generation: 1,
                at: overlap_end,
            })
        );

        // Before enroll_at (when enroll_at > 0), gen 1 is not valid.
        if enroll_at > 0 {
            prop_assert_eq!(
                lineage.verify_at(&vk1, &msg, &sig1, enroll_at - 1),
                Err(LifecycleError::KeyNotValidAtTime {
                    generation: 1,
                    at: enroll_at - 1,
                })
            );
        }

        // Corrupted signature fails closed with BadSignature.
        let mut bad_sig = sig1;
        bad_sig[0] ^= 0x01;
        prop_assert_eq!(
            lineage.verify_at(&vk1, &msg, &bad_sig, enroll_at),
            Err(LifecycleError::BadSignature)
        );
    }

    #[test]
    fn b01_overlap_saturates_at_u64_max(
        seed1 in any::<[u8; 32]>(),
        seed2 in any::<[u8; 32]>(),
        overlap in 1u64..=u64::MAX,
    ) {
        let vk1 = SigningKey::from_bytes(&seed1).verifying_key().to_bytes();
        let vk2 = SigningKey::from_bytes(&seed2).verifying_key().to_bytes();
        prop_assume!(vk1 != vk2);

        let mut lineage = KeyLineage::new();
        let _ = lineage.enroll(vk1, u64::MAX - 1).unwrap();
        let _ = lineage.rotate(vk2, u64::MAX, overlap).unwrap();
        prop_assert_eq!(lineage.generations()[0].valid_until, Some(u64::MAX));
    }

    #[test]
    fn b01_b02_revocation_blocks_interval_sweeps_records_and_revalidates(
        seed_revoked in any::<[u8; 32]>(),
        seed_other in any::<[u8; 32]>(),
        t_before in 1u64..500,
        rev_from in 500u64..1_000,
        rev_span in 1u64..500,
        reason in arb_reason(),
        payload in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        let sk_rev = SigningKey::from_bytes(&seed_revoked);
        let vk_rev = sk_rev.verifying_key().to_bytes();
        let sk_other = SigningKey::from_bytes(&seed_other);
        let vk_other = sk_other.verifying_key().to_bytes();
        prop_assume!(vk_rev != vk_other);

        // Enroll both keys in their own b01 lineages and verify signatures before admission.
        let mut lin_rev = KeyLineage::new();
        let _ = lin_rev.enroll(vk_rev, 0).unwrap();
        let sig_rev = sk_rev.sign(&payload).to_bytes();
        prop_assert!(lin_rev.verify_at(&vk_rev, &payload, &sig_rev, t_before).is_ok());

        let t_during = rev_from;
        let rev_until = rev_from.saturating_add(rev_span);
        let t_after = rev_until;

        let mut reg = RevocationRegistry::new();
        reg.admit(
            "rec-before".to_owned(),
            vk_rev,
            "peer-a".to_owned(),
            t_before,
            1,
            Some(t_before),
            payload.clone(),
        )
        .unwrap();
        reg.admit(
            "rec-during".to_owned(),
            vk_rev,
            "peer-a".to_owned(),
            t_during,
            1,
            Some(t_during),
            payload.clone(),
        )
        .unwrap();
        reg.admit(
            "rec-other".to_owned(),
            vk_other,
            "peer-b".to_owned(),
            t_during,
            1,
            Some(t_during),
            payload.clone(),
        )
        .unwrap();

        // Inverted interval fails closed.
        let bad_rev = RevocationRecord {
            record_id: "rev-bad".to_owned(),
            subject: RevocationSubject::Key(vk_rev),
            effective_from: rev_until,
            effective_until: Some(rev_from),
            reason,
            recorded_at: rev_until,
        };
        prop_assert_eq!(
            reg.apply_revocation(bad_rev),
            Err(RevocationError::InvertedInterval {
                from: rev_until,
                until: rev_from,
            })
        );

        // Apply bounded revocation for vk_rev on [rev_from, rev_until).
        let rev = RevocationRecord {
            record_id: "rev-1".to_owned(),
            subject: RevocationSubject::Key(vk_rev),
            effective_from: rev_from,
            effective_until: Some(rev_until),
            reason,
            recorded_at: rev_until,
        };
        let affected = reg.apply_revocation(rev).unwrap();
        prop_assert_eq!(affected, vec!["rec-before".to_owned(), "rec-during".to_owned()]);

        // Decisions: denied during [rev_from, rev_until), allowed before rev_from and at/after rev_until.
        prop_assert_eq!(
            reg.admission_decision(&vk_rev, "peer-a", t_during),
            Decision::Deny(DenyReason::RevokedKey)
        );
        prop_assert_eq!(
            reg.relay_decision(&vk_rev, "peer-a", t_during),
            Decision::Deny(DenyReason::RevokedKey)
        );
        prop_assert_eq!(
            reg.admission_decision(&vk_rev, "peer-a", t_before),
            Decision::Allow
        );
        prop_assert_eq!(
            reg.admission_decision(&vk_rev, "peer-a", t_after),
            Decision::Allow
        );
        // Other key is unaffected.
        prop_assert_eq!(
            reg.admission_decision(&vk_other, "peer-b", t_during),
            Decision::Allow
        );
        prop_assert!(
            matches!(
                reg.find_record("rec-other").unwrap().status,
                RecordStatus::Accepted
            ),
            "expected Accepted"
        );

        // Swept records: before -> Flagged, during -> Quarantined.
        // Current production contract (b02_key_revocation.rs, RecordStatus
        // docs): a Flagged record was admitted before the effective start
        // and is "still releasable"; only Quarantined is non-releasable
        // (`is_releasable` = everything but Quarantined).
        let r_before = reg.find_record("rec-before").unwrap();
        let r_during = reg.find_record("rec-during").unwrap();
        prop_assert!(matches!(r_before.status, RecordStatus::Flagged { .. }), "expected Flagged");
        prop_assert!(r_before.status.is_releasable());
        prop_assert_eq!(
            r_before.status.historical_validity(),
            HistoricalValidity::Indeterminate
        );
        prop_assert!(matches!(r_during.status, RecordStatus::Quarantined { .. }), "expected Quarantined");
        prop_assert!(!r_during.status.is_releasable());

        // Insufficient witness fails closed; sufficient witness revalidates and restores releasability.
        prop_assert!(matches!(
            reg.revalidate(
                "rec-before",
                &RevalidationEvidence::WitnessedGoodThrough {
                    through: t_before - 1,
                },
                rev_until,
            ),
            Err(RevocationError::InsufficientWitness { .. })
        ), "expected InsufficientWitness");
        let method = reg
            .revalidate(
                "rec-before",
                &RevalidationEvidence::WitnessedGoodThrough { through: t_before },
                rev_until,
            )
            .unwrap();
        prop_assert_eq!(method, RevalidationMethod::IndependentWitness);
        prop_assert!(reg.find_record("rec-before").unwrap().status.is_releasable());
    }
}
