//! Cross-module boundary and adversarial property-based tests for `identity`,
//! `issuer_rotation`, `license_evidence`, and `policy` (Refs #4405).
//!
//! Covers:
//! - `identity` kind checks, 15-byte `user-<10hex>` `pseudonym`, empty-name
//!   `display_identity` fallback, and underflow-safe `age_lower_bound_ms`
//! - `issuer_rotation` routine/recovery signing, `proof_message` /
//!   `verify_successor_proof`, `u64::MAX` generation boundary, tamper
//!   rejection, `KindMismatch`, `RecoveryCommitmentMissing`,
//!   `RecoveryAuthorMismatch`, and JSON serde round-trip
//! - `references_rotation` membership and `recovery_commitment` determinism
//! - `license_evidence` 7-state `LicenseEvidenceStatus` matrix and all 4
//!   `DetectorCorrection::corrected_evidence` error variants
//! - `policy::History` default and JSON serde round-trip across all variants

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use ed25519_dalek::SigningKey;
use id_store::identity::{
    IDENTITY_KIND, age_lower_bound_ms, display_identity, is_identity_kind, pseudonym,
};
use id_store::issuer_rotation::{
    ISSUER_ROTATION_KIND, IssuerRotation, RotationError, RotationMode, check_rotation,
    is_rotation_kind, issuer_id, recovery_commitment, references_rotation,
};
use id_store::license_evidence::{
    CorrectionError, DetectorAssertion, DetectorCorrection, LicenseDetection, LicenseEvidence,
    LicenseEvidenceStatus,
};
use id_store::policy::History;
use p2panda_core::Hash;
use proptest::prelude::*;

fn key_from_u8(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

proptest! {
    #[test]
    fn prop_identity_pseudonym_display_and_age_lower_bound_invariants(
        author in any::<[u8; 32]>(),
        other_kind in "[a-z._-]{1,16}",
        display_name in "[a-zA-Z0-9 _-]{1,32}",
        first_seen in prop::option::of(any::<u64>()),
        now_ms in any::<u64>(),
    ) {
        prop_assert!(is_identity_kind(IDENTITY_KIND));
        if other_kind != IDENTITY_KIND {
            prop_assert!(!is_identity_kind(&other_kind));
        }

        let pseudo = pseudonym(&author);
        prop_assert_eq!(pseudo.len(), 15);
        prop_assert!(pseudo.starts_with("user-"));
        let expected_hex = format!(
            "{:02x}{:02x}{:02x}{:02x}{:02x}",
            author[0], author[1], author[2], author[3], author[4]
        );
        prop_assert_eq!(&pseudo[5..], expected_hex.as_str());

        // None and empty string both fall back to pseudonym; non-empty name wins.
        prop_assert_eq!(display_identity(&author, None), pseudo.clone());
        prop_assert_eq!(display_identity(&author, Some("")), pseudo);
        prop_assert_eq!(display_identity(&author, Some(&display_name)), display_name);

        // age_lower_bound_ms never underflows.
        let age = age_lower_bound_ms(first_seen, now_ms);
        match first_seen {
            None => prop_assert_eq!(age, None),
            Some(seen) if seen <= now_ms => prop_assert_eq!(age, Some(now_ms - seen)),
            Some(_) => prop_assert_eq!(age, None),
        }
    }

    #[test]
    fn prop_issuer_rotation_proof_validation_serde_and_u64_max_boundary(
        author_seed in 1u8..80,
        succ_seed in 81u8..160,
        recovery_seed in 161u8..240,
        currency_seed in any::<u64>(),
        from_gen in 0u64..100,
        other_kind in "[a-z.]{1,16}",
        flip_idx in 0usize..64,
    ) {
        let author_key = key_from_u8(author_seed);
        let succ_key = key_from_u8(succ_seed);
        let recovery_key = key_from_u8(recovery_seed);

        let author = issuer_id(&p2panda_core::SigningKey::from_bytes(&author_key.to_bytes()));
        let succ = issuer_id(&p2panda_core::SigningKey::from_bytes(&succ_key.to_bytes()));
        let recovery = issuer_id(&p2panda_core::SigningKey::from_bytes(&recovery_key.to_bytes()));
        let currency_id = Hash::digest(&currency_seed.to_le_bytes());
        let prev = if from_gen == 0 {
            None
        } else {
            Some(Hash::digest(&(from_gen - 1).to_le_bytes()))
        };

        prop_assert!(is_rotation_kind(ISSUER_ROTATION_KIND));
        if other_kind != ISSUER_ROTATION_KIND {
            prop_assert!(!is_rotation_kind(&other_kind));
        }

        // Valid Routine rotation.
        let mut routine = IssuerRotation::unsigned(
            RotationMode::Routine,
            author,
            currency_id,
            from_gen,
            prev,
            succ,
            None,
        );
        prop_assert_eq!(routine.to_generation, from_gen + 1);
        prop_assert!(!routine.verify_successor_proof());
        prop_assert!(routine.prove_successor(&p2panda_core::SigningKey::from_bytes(&succ_key.to_bytes())).is_ok());
        prop_assert!(routine.verify_successor_proof());
        prop_assert!(check_rotation(ISSUER_ROTATION_KIND, &routine).is_ok());
        prop_assert!(routine.validate(&author, None).is_ok());

        // JSON serde round-trip preserves full rotation including 64-byte proof.
        let json = serde_json::to_string(&routine);
        prop_assert!(json.is_ok());
        if let Ok(text) = json {
            let decoded: Result<IssuerRotation, _> = serde_json::from_str(&text);
            prop_assert_eq!(decoded.ok(), Some(routine.clone()));
        }

        // Wrong kind rejected with KindMismatch.
        if other_kind != ISSUER_ROTATION_KIND {
            { let __pa = matches!(
                check_rotation(&other_kind, &routine),
                Err(RotationError::KindMismatch { .. })
            ); prop_assert!(__pa); };
        }

        // Bit-flip on successor_proof rejected.
        let mut tampered = routine.clone();
        tampered.successor_proof[flip_idx] ^= 0x01;
        prop_assert!(!tampered.verify_successor_proof());
        prop_assert_eq!(
            check_rotation(ISSUER_ROTATION_KIND, &tampered),
            Err(RotationError::SuccessorProofInvalid)
        );

        // Routine with asserted_compromise_from rejected.
        let mut bad_routine = IssuerRotation::unsigned(
            RotationMode::Routine,
            author,
            currency_id,
            from_gen,
            prev,
            succ,
            Some(Hash::digest(b"compromise")),
        );
        prop_assert!(bad_routine.prove_successor(&p2panda_core::SigningKey::from_bytes(&succ_key.to_bytes())).is_ok());
        prop_assert_eq!(
            check_rotation(ISSUER_ROTATION_KIND, &bad_routine),
            Err(RotationError::AssertedCompromiseOnRoutine)
        );

        // Routine where successor == author rejected by validate().
        let mut self_rot = IssuerRotation::unsigned(
            RotationMode::Routine,
            author,
            currency_id,
            from_gen,
            prev,
            author,
            None,
        );
        prop_assert!(self_rot.prove_successor(&p2panda_core::SigningKey::from_bytes(&author_key.to_bytes())).is_ok());
        prop_assert_eq!(
            self_rot.validate(&author, None),
            Err(RotationError::RoutineSuccessorIsAuthor)
        );

        // u64::MAX from_generation saturates to_generation and fails validation.
        let max_rot = IssuerRotation::unsigned(
            RotationMode::Routine,
            author,
            currency_id,
            u64::MAX,
            Some(Hash::digest(b"prev-max")),
            succ,
            None,
        );
        prop_assert_eq!(max_rot.to_generation, u64::MAX);
        prop_assert!(check_rotation(ISSUER_ROTATION_KIND, &max_rot).is_err());

        // CompromiseRecovery checks recovery commitment & author matching.
        let commitment = recovery_commitment(&recovery);
        let mut rec_rot = IssuerRotation::unsigned(
            RotationMode::CompromiseRecovery,
            author,
            currency_id,
            from_gen,
            prev,
            succ,
            Some(Hash::digest(b"compromised-event")),
        );
        prop_assert!(rec_rot.prove_successor(&p2panda_core::SigningKey::from_bytes(&succ_key.to_bytes())).is_ok());
        prop_assert_eq!(
            rec_rot.validate(&recovery, None),
            Err(RotationError::RecoveryCommitmentMissing)
        );
        prop_assert_eq!(
            rec_rot.validate(&author, Some(&commitment)),
            Err(RotationError::RecoveryAuthorMismatch)
        );
        prop_assert!(rec_rot.validate(&recovery, Some(&commitment)).is_ok());
    }

    #[test]
    fn prop_issuer_rotation_references_rotation_and_recovery_commitment_determinism(
        seeds in prop::collection::vec(any::<u64>(), 0..16),
        target_seed in any::<u64>(),
        key_a in any::<[u8; 32]>(),
        key_b in any::<[u8; 32]>(),
    ) {
        let after: Vec<Hash> = seeds
            .iter()
            .map(|s| Hash::digest(&s.to_le_bytes()))
            .collect();
        let target = Hash::digest(&target_seed.to_le_bytes());
        prop_assert_eq!(references_rotation(&after, &target), after.contains(&target));

        let c_a1 = recovery_commitment(&key_a);
        let c_a2 = recovery_commitment(&key_a);
        prop_assert_eq!(c_a1, c_a2);
        if key_a != key_b {
            prop_assert_ne!(c_a1, recovery_commitment(&key_b));
        }
    }

    #[test]
    fn prop_license_evidence_status_matrix_and_detector_correction_lineage(
        expr_a in "[A-Z0-9.-]{2,12}",
        expr_b in "[A-Z0-9.-]{2,12}",
    ) {
        // Exhaustive 7-state classification matrix.
        prop_assert_eq!(
            LicenseEvidence {
                declared: None,
                detected: LicenseDetection::NotRun
            }
            .status(),
            LicenseEvidenceStatus::Unobserved
        );
        prop_assert_eq!(
            LicenseEvidence {
                declared: Some(&expr_a),
                detected: LicenseDetection::NotRun
            }
            .status(),
            LicenseEvidenceStatus::DeclaredOnly
        );
        prop_assert_eq!(
            LicenseEvidence {
                declared: None,
                detected: LicenseDetection::Unknown
            }
            .status(),
            LicenseEvidenceStatus::Unknown
        );
        prop_assert_eq!(
            LicenseEvidence {
                declared: Some(&expr_a),
                detected: LicenseDetection::Unknown
            }
            .status(),
            LicenseEvidenceStatus::DeclaredWithUnknownDetection
        );
        prop_assert_eq!(
            LicenseEvidence {
                declared: None,
                detected: LicenseDetection::Expression(&expr_a)
            }
            .status(),
            LicenseEvidenceStatus::DetectedOnly
        );
        prop_assert_eq!(
            LicenseEvidence {
                declared: Some(&expr_a),
                detected: LicenseDetection::Expression(&expr_a)
            }
            .status(),
            LicenseEvidenceStatus::Agree
        );
        if expr_a != expr_b {
            prop_assert_eq!(
                LicenseEvidence {
                    declared: Some(&expr_a),
                    detected: LicenseDetection::Expression(&expr_b)
                }
                .status(),
                LicenseEvidenceStatus::Disagree
            );
        }

        // DetectorCorrection lineage validation.
        let prev = DetectorAssertion {
            id: "assert-1",
            artifact_revision: "rev-1",
            classifier_profile: "prof-v1",
            detected: LicenseDetection::Expression(&expr_a),
        };
        let valid_corr = DetectorCorrection {
            supersedes: "assert-1",
            assertion: DetectorAssertion {
                id: "assert-2",
                artifact_revision: "rev-1",
                classifier_profile: "prof-v2",
                detected: LicenseDetection::Expression(&expr_b),
            },
        };
        prop_assert_eq!(
            valid_corr.corrected_evidence(&prev, Some(&expr_b)),
            Ok(LicenseEvidence {
                declared: Some(&expr_b),
                detected: LicenseDetection::Expression(&expr_b),
            })
        );

        // WrongPredecessor.
        let wrong_pred = DetectorCorrection {
            supersedes: "assert-999",
            ..valid_corr
        };
        prop_assert_eq!(
            wrong_pred.corrected_evidence(&prev, None),
            Err(CorrectionError::WrongPredecessor)
        );

        // ReusedId.
        let reused_id = DetectorCorrection {
            supersedes: "assert-1",
            assertion: DetectorAssertion {
                id: "assert-1",
                ..valid_corr.assertion
            },
        };
        prop_assert_eq!(
            reused_id.corrected_evidence(&prev, None),
            Err(CorrectionError::ReusedId)
        );

        // DifferentRevision.
        let diff_rev = DetectorCorrection {
            supersedes: "assert-1",
            assertion: DetectorAssertion {
                artifact_revision: "rev-2",
                ..valid_corr.assertion
            },
        };
        prop_assert_eq!(
            diff_rev.corrected_evidence(&prev, None),
            Err(CorrectionError::DifferentRevision)
        );

        // DetectionNotRun on either replacement or previous.
        let not_run_new = DetectorCorrection {
            supersedes: "assert-1",
            assertion: DetectorAssertion {
                detected: LicenseDetection::NotRun,
                ..valid_corr.assertion
            },
        };
        prop_assert_eq!(
            not_run_new.corrected_evidence(&prev, None),
            Err(CorrectionError::DetectionNotRun)
        );
        let prev_not_run = DetectorAssertion {
            detected: LicenseDetection::NotRun,
            ..prev
        };
        prop_assert_eq!(
            valid_corr.corrected_evidence(&prev_not_run, None),
            Err(CorrectionError::DetectionNotRun)
        );
    }

    #[test]
    fn prop_policy_history_default_and_json_serde_roundtrip(
        recent_n in any::<u32>(),
    ) {
        prop_assert_eq!(History::default(), History::Full);
        for variant in [
            History::Full,
            History::Recent(recent_n),
            History::FromJoin,
            History::Causal,
        ] {
            let encoded = serde_json::to_string(&variant);
            prop_assert!(encoded.is_ok());
            if let Ok(text) = encoded {
                let decoded: Result<History, _> = serde_json::from_str(&text);
                prop_assert_eq!(decoded.ok(), Some(variant));
            }
        }
    }
}
