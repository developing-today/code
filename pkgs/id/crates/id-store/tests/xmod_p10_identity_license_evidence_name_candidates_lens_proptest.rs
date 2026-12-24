//! Cross-module property-based tests for `identity`, `license_evidence`,
//! `name_candidates`, and `name_lens` (Phase 10 Completion, Refs #4405).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_store::identity::{age_lower_bound_ms, display_identity, pseudonym};
use id_store::license_evidence::{
    CorrectionError, DetectorAssertion, DetectorCorrection, LicenseDetection, LicenseEvidence,
    LicenseEvidenceStatus,
};
use id_store::name_candidates::{
    ComparisonProfile, NameCandidate, NameCandidateError, NameCandidateStore, NamePath,
};
use id_store::name_lens::{
    AuthorityGroup, GroupCuration, Lens, LensEvidence, LensPolicy, project,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn identity_pseudonym_display_and_age_lower_bound_invariants(
        author in any::<[u8; 32]>(),
        name in "[a-zA-Z0-9_-]{1,32}",
        first_seen in any::<u64>(),
        now_ms in any::<u64>(),
    ) {
        let pseudo = pseudonym(&author);
        prop_assert!(pseudo.starts_with("user-"));
        prop_assert_eq!(pseudo.len(), 15);
        prop_assert!(pseudo[5..].chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));

        prop_assert_eq!(display_identity(&author, Some(&name)), name);
        prop_assert_eq!(display_identity(&author, Some("")), pseudo.clone());
        prop_assert_eq!(display_identity(&author, None), pseudo);

        prop_assert_eq!(age_lower_bound_ms(None, now_ms), None);
        if first_seen <= now_ms {
            prop_assert_eq!(age_lower_bound_ms(Some(first_seen), now_ms), Some(now_ms - first_seen));
        } else {
            prop_assert_eq!(age_lower_bound_ms(Some(first_seen), now_ms), None);
        }
    }

    #[test]
    fn license_evidence_status_and_correction_lineage_validation(
        spdx_a in "[A-Z0-9.-]{2,16}",
        spdx_b in "[A-Z0-9.-]{2,16}",
        rev_a in "[a-f0-9]{8,16}",
        rev_b in "[a-f0-9]{8,16}",
    ) {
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
                declared: Some(&spdx_a),
                detected: LicenseDetection::NotRun,
            }
            .status(),
            LicenseEvidenceStatus::DeclaredOnly
        );
        prop_assert_eq!(
            LicenseEvidence {
                declared: None,
                detected: LicenseDetection::Unknown,
            }
            .status(),
            LicenseEvidenceStatus::Unknown
        );
        prop_assert_eq!(
            LicenseEvidence {
                declared: Some(&spdx_a),
                detected: LicenseDetection::Unknown,
            }
            .status(),
            LicenseEvidenceStatus::DeclaredWithUnknownDetection
        );
        prop_assert_eq!(
            LicenseEvidence {
                declared: None,
                detected: LicenseDetection::Expression(&spdx_a),
            }
            .status(),
            LicenseEvidenceStatus::DetectedOnly
        );
        prop_assert_eq!(
            LicenseEvidence {
                declared: Some(&spdx_a),
                detected: LicenseDetection::Expression(&spdx_a),
            }
            .status(),
            LicenseEvidenceStatus::Agree
        );
        if spdx_a != spdx_b {
            prop_assert_eq!(
                LicenseEvidence {
                    declared: Some(&spdx_a),
                    detected: LicenseDetection::Expression(&spdx_b),
                }
                .status(),
                LicenseEvidenceStatus::Disagree
            );
        }

        let prev = DetectorAssertion {
            id: "det-1",
            artifact_revision: &rev_a,
            classifier_profile: "spdx-v1",
            detected: LicenseDetection::Expression(&spdx_a),
        };
        let valid_corr = DetectorCorrection {
            supersedes: "det-1",
            assertion: DetectorAssertion {
                id: "det-2",
                artifact_revision: &rev_a,
                classifier_profile: "spdx-v2",
                detected: LicenseDetection::Expression(&spdx_b),
            },
        };
        let revised = valid_corr.corrected_evidence(&prev, Some(&spdx_b)).unwrap();
        prop_assert_eq!(revised.status(), LicenseEvidenceStatus::Agree);

        let wrong_pred = DetectorCorrection {
            supersedes: "det-wrong",
            ..valid_corr
        };
        prop_assert_eq!(
            wrong_pred.corrected_evidence(&prev, None),
            Err(CorrectionError::WrongPredecessor)
        );

        let reused_id = DetectorCorrection {
            supersedes: "det-1",
            assertion: DetectorAssertion {
                id: "det-1",
                ..valid_corr.assertion
            },
        };
        prop_assert_eq!(
            reused_id.corrected_evidence(&prev, None),
            Err(CorrectionError::ReusedId)
        );

        if rev_a != rev_b {
            let diff_rev = DetectorCorrection {
                supersedes: "det-1",
                assertion: DetectorAssertion {
                    artifact_revision: &rev_b,
                    ..valid_corr.assertion
                },
            };
            prop_assert_eq!(
                diff_rev.corrected_evidence(&prev, None),
                Err(CorrectionError::DifferentRevision)
            );
        }

        let not_run = DetectorCorrection {
            supersedes: "det-1",
            assertion: DetectorAssertion {
                detected: LicenseDetection::NotRun,
                ..valid_corr.assertion
            },
        };
        prop_assert_eq!(
            not_run.corrected_evidence(&prev, None),
            Err(CorrectionError::DetectionNotRun)
        );
    }

    #[test]
    fn name_candidates_and_name_lens_deterministic_signing_and_projection(
        label in "[a-zA-Z]{1,16}",
        target_a in prop::collection::vec(any::<u8>(), 1..32),
        target_b in prop::collection::vec(any::<u8>(), 1..32),
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        rank_a in 1u64..1000,
        rank_b in 1u64..1000,
    ) {
        prop_assume!(seed_a != seed_b);
        prop_assert!(matches!(
            NamePath::new(Vec::<String>::new(), ComparisonProfile::Exact),
            Err(NameCandidateError::Invalid(_))
        ));
        prop_assert!(matches!(
            NamePath::new(["bad\x00label"], ComparisonProfile::Exact),
            Err(NameCandidateError::Invalid(_))
        ));

        let upper = label.to_uppercase();
        let lower = label.to_lowercase();
        let path_upper = NamePath::new([upper], ComparisonProfile::NfkcCaseFold).unwrap();
        let path_lower = NamePath::new([lower], ComparisonProfile::NfkcCaseFold).unwrap();
        prop_assert_eq!(path_upper.comparison_key(), path_lower.comparison_key());

        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let signer_a = key_a.verifying_key().to_bytes();
        let signer_b = key_b.verifying_key().to_bytes();

        let cand_a = NameCandidate::sign(
            path_upper.clone(),
            target_a,
            "local-source",
            "world-scope",
            10,
            &key_a,
        )
        .unwrap();
        let cand_b = NameCandidate::sign(
            path_lower.clone(),
            target_b,
            "remote-source",
            "world-scope",
            20,
            &key_b,
        )
        .unwrap();
        prop_assert!(cand_a.verify().is_ok());
        prop_assert!(cand_b.verify().is_ok());

        let mut store = NameCandidateStore::default();
        store.insert(cand_a.clone()).unwrap();
        store.insert(cand_b.clone()).unwrap();

        let only_a: BTreeSet<[u8; 32]> = [signer_a].into_iter().collect();
        let queried = store.query(&path_lower, &only_a).unwrap();
        prop_assert_eq!(queried.len(), 1);
        prop_assert_eq!(queried[0].source(), "local-source");

        let policy = LensPolicy {
            version: 1,
            local_signers: only_a,
        };
        let evidence = LensEvidence::new();
        let proj_local = project(
            &[cand_b.clone(), cand_a.clone()],
            &evidence,
            &[],
            &[],
            &Lens::LocalOverrides,
            &policy,
        )
        .unwrap();
        prop_assert_eq!(proj_local.entries.len(), 2);
        prop_assert_eq!(proj_local.entries[0].candidate.source(), "local-source");

        let digest_a = *cand_a.candidate_id().unwrap().digest();
        let digest_b = *cand_b.candidate_id().unwrap().digest();
        let group_key = SigningKey::from_bytes(&seed_b);
        let group = AuthorityGroup {
            group_id: "curators".to_owned(),
            group_key: group_key.verifying_key().to_bytes(),
        };
        let cur_a = GroupCuration::sign("curators", digest_a, rank_a, &group_key).unwrap();
        let cur_b = GroupCuration::sign("curators", digest_b, rank_b, &group_key).unwrap();
        prop_assert!(cur_a.verify().is_ok());
        prop_assert!(cur_b.verify().is_ok());

        let proj_group = project(
            &[cand_a, cand_b],
            &evidence,
            &[cur_a, cur_b],
            &[group],
            &Lens::AuthorityGroup {
                group_id: "curators".to_owned(),
            },
            &policy,
        )
        .unwrap();
        prop_assert_eq!(proj_group.entries.len(), 2);
        prop_assert!(proj_group.entries[0].score >= proj_group.entries[1].score);
        let _ = signer_b;
    }
}
