//! Property-based tests for federation slices B01 (key lifecycle),
//! B02 (key revocation), and B05 (signer binding)
//! (`id-sync` audit batch 20261222-230258, Rank 2).

#![allow(clippy::unwrap_used, clippy::expect_used, missing_docs)]

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b01_key_lifecycle::{KeyLineage, LifecycleError};
use id_sync::federation::slices::b02_key_revocation::{
    AffectCause, Decision, DenyReason, HistoricalValidity, RecordStatus, RevalidationEvidence,
    RevalidationMethod, RevocationError, RevocationReason, RevocationRecord, RevocationRegistry,
    RevocationSubject,
};
use id_sync::federation::slices::b05_signer_binding::{
    BindingError, BindingRegistry, LegacyBodyV1, key_fingerprint, legacy_preimage_v1,
    verify_bound_signature, verify_signature_presence,
};
use proptest::prelude::*;

fn key_from_seed(seed: [u8; 32]) -> SigningKey {
    SigningKey::from_bytes(&seed)
}

proptest! {
    #[test]
    fn b01_key_lineage_rotation_preserves_historical_attribution_and_rejects_monotonicity_violations(
        seed1 in any::<[u8; 32]>(),
        seed2 in any::<[u8; 32]>(),
        t0 in 1u64..1_000_000,
        delta in 1u64..100_000,
        overlap in 0u64..10_000,
        msg in proptest::collection::vec(any::<u8>(), 0..128),
    ) {
        prop_assume!(seed1 != seed2);
        let k1 = key_from_seed(seed1);
        let k2 = key_from_seed(seed2);
        let vk1 = k1.verifying_key().to_bytes();
        let vk2 = k2.verifying_key().to_bytes();
        let t1 = t0 + delta;

        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.rotate(vk1, t0, 0), Err(LifecycleError::NotEnrolled));
        prop_assert_eq!(lineage.enroll(vk1, t0), Ok(1));
        prop_assert_eq!(lineage.enroll(vk2, t1), Err(LifecycleError::AlreadyEnrolled));
        prop_assert_eq!(
            lineage.rotate(vk2, t0, overlap),
            Err(LifecycleError::NonMonotonicRotation {
                current_from: t0,
                at: t0,
            })
        );
        prop_assert_eq!(lineage.rotate(vk1, t1, overlap), Err(LifecycleError::DuplicateKey));
        prop_assert_eq!(lineage.rotate(vk2, t1, overlap), Ok(2));

        let sig1 = k1.sign(&msg).to_bytes();
        let sig2 = k2.sign(&msg).to_bytes();

        // Historical attribution under generation 1 remains valid after rotation.
        let attr1 = lineage
            .verify_at(&vk1, &msg, &sig1, t0)
            .expect("gen 1 verifies at enrollment time");
        prop_assert_eq!(attr1.generation, 1);

        // Generation 1 expires strictly after t1 + overlap.
        let after_overlap = t1.saturating_add(overlap).saturating_add(1);
        prop_assert_eq!(
            lineage.verify_at(&vk1, &msg, &sig1, after_overlap),
            Err(LifecycleError::KeyNotValidAtTime {
                generation: 1,
                at: after_overlap,
            })
        );

        // Generation 2 is not valid before t1 and valid at t1.
        prop_assert_eq!(
            lineage.verify_at(&vk2, &msg, &sig2, t1 - 1),
            Err(LifecycleError::KeyNotValidAtTime {
                generation: 2,
                at: t1 - 1,
            })
        );
        let attr2 = lineage
            .verify_at(&vk2, &msg, &sig2, t1)
            .expect("gen 2 verifies at rotation time");
        prop_assert_eq!(attr2.generation, 2);
    }

    #[test]
    fn b02_revocation_interval_sweep_and_revalidation_invariants(
        seed in any::<[u8; 32]>(),
        attest_seed in any::<[u8; 32]>(),
        t_before in 1u64..10_000,
        gap in 1u64..10_000,
        span in 1u64..10_000,
        payload in proptest::collection::vec(any::<u8>(), 1..64),
    ) {
        prop_assume!(seed != attest_seed);
        let vk = key_from_seed(seed).verifying_key().to_bytes();
        let attest_key = key_from_seed(attest_seed);
        let attest_vk = attest_key.verifying_key().to_bytes();

        let eff_from = t_before + gap;
        let eff_until = eff_from + span;

        let mut reg = RevocationRegistry::new();
        reg.admit(
            "rec-before".to_owned(),
            vk,
            "peer-a".to_owned(),
            t_before,
            1,
            None,
            payload.clone(),
        )
        .expect("admit before revocation");
        reg.admit(
            "rec-during".to_owned(),
            vk,
            "peer-a".to_owned(),
            eff_from,
            1,
            None,
            payload.clone(),
        )
        .expect("admit at effective_from before revocation learned");

        // Inverted interval is rejected.
        let inverted = RevocationRecord {
            record_id: "rev-bad".to_owned(),
            subject: RevocationSubject::Key(vk),
            effective_from: eff_until,
            effective_until: Some(eff_from),
            reason: RevocationReason::KeyCompromise,
            recorded_at: eff_until + 1,
        };
        prop_assert!(!inverted.interval_valid());
        prop_assert!(matches!(
            reg.apply_revocation(inverted),
            Err(RevocationError::InvertedInterval { .. })
        ), "expected Err(InvertedInterval)");

        let rev = RevocationRecord {
            record_id: "rev-1".to_owned(),
            subject: RevocationSubject::Key(vk),
            effective_from: eff_from,
            effective_until: Some(eff_until),
            reason: RevocationReason::KeyCompromise,
            recorded_at: eff_until + 5,
        };
        prop_assert!(rev.interval_valid());
        prop_assert!(!rev.covers(t_before));
        prop_assert!(rev.covers(eff_from));
        prop_assert!(!rev.covers(eff_until));

        let affected = reg.apply_revocation(rev).expect("revocation applies");
        prop_assert_eq!(affected, vec!["rec-before".to_owned(), "rec-during".to_owned()]);

        // Admission and relay decisions agree everywhere.
        prop_assert_eq!(
            reg.admission_decision(&vk, "peer-a", eff_from),
            Decision::Deny(DenyReason::RevokedKey)
        );
        prop_assert_eq!(
            reg.relay_decision(&vk, "peer-a", eff_from),
            reg.admission_decision(&vk, "peer-a", eff_from)
        );
        prop_assert_eq!(reg.admission_decision(&vk, "peer-a", eff_until), Decision::Allow);

        // Sweep classification: before -> Flagged (releasable, indeterminate), during -> Quarantined (not releasable).
        let before_rec = reg.find_record("rec-before").expect("rec-before exists");
        prop_assert!(matches!(
            before_rec.status,
            RecordStatus::Flagged {
                cause: AffectCause::AdmittedBeforeRevocation,
                ..
            }
        ), "expected AdmittedBeforeRevocation");
        prop_assert!(before_rec.status.is_releasable());
        prop_assert_eq!(
            before_rec.status.historical_validity(),
            HistoricalValidity::Indeterminate
        );

        let during_rec = reg.find_record("rec-during").expect("rec-during exists");
        prop_assert!(matches!(
            during_rec.status,
            RecordStatus::Quarantined {
                cause: AffectCause::AdmittedUnderRevocation,
                ..
            }
        ), "expected AdmittedUnderRevocation");
        prop_assert!(!during_rec.status.is_releasable());

        // Insufficient witness fails; valid re-attestation under unrevoked key clears quarantine.
        prop_assert!(matches!(
            reg.revalidate(
                "rec-during",
                &RevalidationEvidence::WitnessedGoodThrough {
                    through: eff_from - 1,
                },
                eff_until + 10,
            ),
            Err(RevocationError::InsufficientWitness { .. })
        ), "expected Err(InsufficientWitness)");
        let attest_sig = attest_key.sign(&payload).to_bytes();
        let method = reg
            .revalidate(
                "rec-during",
                &RevalidationEvidence::Reattested {
                    key: attest_vk,
                    signature: attest_sig,
                },
                eff_until + 10,
            )
            .expect("reattestation clears quarantine");
        prop_assert_eq!(method, RevalidationMethod::Reattestation);
        let cleared = reg.find_record("rec-during").expect("rec-during still exists");
        prop_assert!(cleared.status.is_releasable());
        prop_assert_eq!(cleared.status.historical_validity(), HistoricalValidity::Valid);
        prop_assert_eq!(&cleared.signed_bytes, &payload);
    }

    #[test]
    fn b05_signer_binding_prevents_impersonation_and_preserves_legacy_preimage_determinism(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        msg in proptest::collection::vec(any::<u8>(), 0..96),
        seq in any::<u64>(),
    ) {
        prop_assume!(seed_a != seed_b);
        let key_a = key_from_seed(seed_a);
        let key_b = key_from_seed(seed_b);
        let vk_a = key_a.verifying_key().to_bytes();
        let vk_b = key_b.verifying_key().to_bytes();

        let sig_a = key_a.sign(&msg).to_bytes();
        prop_assert_eq!(verify_signature_presence(&vk_a, &msg, &sig_a), Ok(()));

        let mut reg = BindingRegistry::new();
        // Unbound key fails closed even with a cryptographically valid signature.
        prop_assert_eq!(
            verify_bound_signature(&reg, "alice", &vk_a, &msg, &sig_a),
            Err(BindingError::UnboundKey {
                key_fingerprint: key_fingerprint(&vk_a),
            })
        );

        prop_assert_eq!(reg.bind("alice", vk_a), Ok(()));
        // Re-binding identical pair is idempotent.
        prop_assert_eq!(reg.bind("alice", vk_a), Ok(()));
        // Binding same key to another identity fails closed.
        prop_assert_eq!(
            reg.bind("bob", vk_a),
            Err(BindingError::IdentityMismatch {
                claimed: "bob".to_owned(),
                bound_to: "alice".to_owned(),
                key_fingerprint: key_fingerprint(&vk_a),
            })
        );

        let verified = verify_bound_signature(&reg, "alice", &vk_a, &msg, &sig_a)
            .expect("bound signature verifies");
        prop_assert_eq!(verified.identity, "alice");
        prop_assert_eq!(verified.key_fingerprint, key_fingerprint(&vk_a));

        // Claiming bob with alice's valid signature fails with IdentityMismatch.
        prop_assert_eq!(
            verify_bound_signature(&reg, "bob", &vk_a, &msg, &sig_a),
            Err(BindingError::IdentityMismatch {
                claimed: "bob".to_owned(),
                bound_to: "alice".to_owned(),
                key_fingerprint: key_fingerprint(&vk_a),
            })
        );

        // One identity may hold multiple keys (overlap), and retire_identity removes all of them.
        prop_assert_eq!(reg.bind("alice", vk_b), Ok(()));
        prop_assert_eq!(reg.retire_identity("alice"), 2);
        prop_assert!(!reg.is_bound("alice", &vk_a));

        // Legacy v1 preimage omits empty `after` and is byte-for-byte deterministic.
        let body_val = serde_json::json!({ "seq": seq });
        let legacy = LegacyBodyV1 {
            author: "alice",
            seq,
            prev: "",
            kind: "note",
            body: &body_val,
            after: &[],
        };
        let p1 = legacy_preimage_v1(&legacy).expect("preimage encodes");
        let p2 = legacy_preimage_v1(&legacy).expect("preimage encodes deterministically");
        prop_assert_eq!(&p1, &p2);
        let text = String::from_utf8(p1).expect("json is utf-8");
        prop_assert!(!text.contains("\"after\""));
    }
}
