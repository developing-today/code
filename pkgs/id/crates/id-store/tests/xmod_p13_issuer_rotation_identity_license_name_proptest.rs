//! Phase 13 cross-module property-based integration tests for `issuer_rotation`,
//! `identity`, `license_evidence`, `name_candidates`, and `name_lens` (`Refs #4405`).

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used, missing_docs)]

use id_store::identity::{
    IDENTITY_KIND, age_lower_bound_ms, display_identity, is_identity_kind, pseudonym,
};
use id_store::issuer_rotation::{
    ISSUER_ROTATION_KIND, IssuerRotation, RotationError, RotationMode, check_rotation,
    is_rotation_kind, issuer_id, recovery_commitment,
};
use id_store::license_evidence::{
    LicenseDetection, LicenseEvidence, LicenseEvidenceStatus,
};
use p2panda_core::{Hash, SigningKey};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Routine `IssuerRotation` must prove and validate distinct successors,
    /// reject self-successor rotations, and enforce `ISSUER_ROTATION_KIND`.
    #[test]
    fn prop_issuer_rotation_routine_and_self_rejection(
        cur_seed in any::<[u8; 32]>(),
        succ_seed in any::<[u8; 32]>(),
        currency_bytes in any::<[u8; 32]>(),
        bad_kind in r"[a-z]{3,12}\.[a-z]{3,12}",
    ) {
        prop_assume!(cur_seed != succ_seed);
        prop_assume!(bad_kind != ISSUER_ROTATION_KIND);
        prop_assert!(is_rotation_kind(ISSUER_ROTATION_KIND));
        prop_assert!(!is_rotation_kind(&bad_kind));

        let current = SigningKey::from_bytes(&cur_seed);
        let successor = SigningKey::from_bytes(&succ_seed);
        let issuer = issuer_id(&current);
        let succ_id = issuer_id(&successor);
        let currency = Hash::digest(&currency_bytes);

        let commit_a = recovery_commitment(&succ_id);
        let commit_b = recovery_commitment(&succ_id);
        prop_assert_eq!(commit_a, commit_b);

        let mut rot = IssuerRotation::unsigned(
            RotationMode::Routine,
            issuer,
            currency,
            0,
            None,
            succ_id,
            None,
        );
        prop_assert!(!rot.verify_successor_proof());
        rot.prove_successor(&successor).unwrap();
        prop_assert!(rot.verify_successor_proof());
        rot.validate(&issuer, None).unwrap();
        check_rotation(ISSUER_ROTATION_KIND, &rot).unwrap();
        { let __pa = matches!(
            check_rotation(&bad_kind, &rot),
            Err(RotationError::KindMismatch { .. })
        ); prop_assert!(__pa); };

        let mut self_rot = IssuerRotation::unsigned(
            RotationMode::Routine,
            issuer,
            currency,
            0,
            None,
            issuer,
            None,
        );
        self_rot.prove_successor(&current).unwrap();
        prop_assert_eq!(
            self_rot.validate(&issuer, None),
            Err(RotationError::RoutineSuccessorIsAuthor)
        );
    }

    /// `identity` pseudonym/display fallbacks, `age_lower_bound_ms`, and
    /// `license_evidence` status matrix invariants must hold across inputs.
    #[test]
    fn prop_identity_and_license_evidence_invariants(
        author in any::<[u8; 32]>(),
        name in proptest::string::string_regex("[a-zA-Z0-9_-]{1,24}").unwrap(),
        first_seen in 0u64..10_000_000,
        delta in 0u64..10_000_000,
        spdx in proptest::string::string_regex(r"(MIT|Apache-2\.0|BSD-3-Clause|MPL-2\.0)").unwrap(),
    ) {
        prop_assert!(is_identity_kind(IDENTITY_KIND));
        prop_assert!(!is_identity_kind("other.kind"));

        let pseudo = pseudonym(&author);
        prop_assert!(pseudo.starts_with("user-"));
        prop_assert_eq!(pseudo.len(), 15);
        prop_assert_eq!(display_identity(&author, None), pseudo.clone());
        prop_assert_eq!(display_identity(&author, Some("")), pseudo);
        prop_assert_eq!(display_identity(&author, Some(&name)), name);

        prop_assert_eq!(age_lower_bound_ms(None, first_seen), None);
        prop_assert_eq!(
            age_lower_bound_ms(Some(first_seen), first_seen + delta),
            Some(delta)
        );
        if delta > 0 {
            prop_assert_eq!(age_lower_bound_ms(Some(first_seen + delta), first_seen), None);
        }

        prop_assert_eq!(
            LicenseEvidence {
                declared: None,
                detected: LicenseDetection::NotRun,
            }
            .status(),
            LicenseEvidenceStatus::Unobserved
        );
        prop_assert_eq!(
            LicenseEvidence {
                declared: Some(&spdx),
                detected: LicenseDetection::NotRun,
            }
            .status(),
            LicenseEvidenceStatus::DeclaredOnly
        );
    }
}
