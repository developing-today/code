//! Pass-5 property-based audit tests for `id_store::name_lens`.
//!
//! Covers deterministic ordering and permutation invariance across
//! `Lens::LocalOverrides`, `Lens::TotalPopularity` (with saturating score
//! accumulation), `Lens::InteractionCohort`, `Lens::StandingCohort`, and
//! `Lens::AuthorityGroup`, plus `GroupCuration` signing/verification and
//! `PresenceEvidence` non-upgrade guarantees.

use ed25519_dalek::SigningKey;
use id_store::name_candidates::{ComparisonProfile, NameCandidate, NamePath};
use id_store::name_lens::{
    AuthorityGroup, CandidateEvidence, GroupCuration, InteractionAttestation, LENS_VERSION, Lens,
    LensEvidence, LensPolicy, NameLensError, PresenceEvidence, StandingClaim, project,
};
use proptest::prelude::*;
use std::collections::BTreeSet;

fn make_candidate(
    seed: u8,
    target: Vec<u8>,
    freshness: u64,
) -> Option<(SigningKey, NameCandidate)> {
    let key = SigningKey::from_bytes(&[seed; 32]);
    let path = NamePath::new(["ns", "item"], ComparisonProfile::Exact).ok()?;
    let candidate =
        NameCandidate::sign(path, target, "audit-source", "audit-scope", freshness, &key).ok()?;
    Some((key, candidate))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn local_overrides_and_total_popularity_are_deterministic_and_saturating(
        seeds in prop::collection::btree_set(1u8..200u8, 2..6),
        scores in prop::collection::vec((any::<u64>(), any::<u64>()), 6),
        policy_version in 1u64..100u64,
    ) {
        let mut candidates = Vec::new();
        let mut local_signers = BTreeSet::new();
        let mut evidence = LensEvidence::new();

        for (idx, seed) in seeds.into_iter().enumerate() {
            let Some((key, cand)) = make_candidate(seed, vec![seed, 0xAA], u64::try_from(idx).unwrap_or(0)) else {
                return Ok(());
            };
            let Ok(cid) = cand.candidate_id() else {
                return Ok(());
            };
            let digest = *cid.digest();
            if idx % 2 == 0 {
                local_signers.insert(key.verifying_key().to_bytes());
            }
            let (s1, s2) = scores[idx % scores.len()];
            evidence.insert(
                digest,
                CandidateEvidence {
                    presence: PresenceEvidence::StoredUnverified {
                        subject_digest: digest,
                        observed_at: u64::try_from(idx).unwrap_or(u64::MAX),
                        location: "audit".to_owned(),
                    },
                    interactions: vec![
                        InteractionAttestation {
                            observer: [1u8; 32],
                            interactions: s1,
                        },
                        InteractionAttestation {
                            observer: [2u8; 32],
                            interactions: s2,
                        },
                    ],
                    standing: Vec::new(),
                },
            );
            candidates.push(cand);
        }

        let policy = LensPolicy {
            version: policy_version,
            local_signers: local_signers.clone(),
        };

        let mut reversed = candidates.clone();
        reversed.reverse();

        for lens in [Lens::LocalOverrides, Lens::TotalPopularity] {
            let Ok(proj_fwd) = project(&candidates, &evidence, &[], &[], &lens, &policy) else {
                return Err(TestCaseError::fail("projection should succeed for verified candidates"));
            };
            let Ok(proj_rev) = project(&reversed, &evidence, &[], &[], &lens, &policy) else {
                return Err(TestCaseError::fail("reversed projection should succeed"));
            };

            prop_assert_eq!(proj_fwd.lens_version, LENS_VERSION);
            prop_assert_eq!(proj_fwd.policy_version, policy_version);
            prop_assert_eq!(proj_fwd.entries.len(), candidates.len());

            // Permutation invariance on distinct candidates.
            let fwd_digests: Vec<_> = proj_fwd.entries.iter().map(|e| e.candidate_digest).collect();
            let rev_digests: Vec<_> = proj_rev.entries.iter().map(|e| e.candidate_digest).collect();
            prop_assert_eq!(fwd_digests, rev_digests);

            // Ordering invariant: score desc, signer asc, candidate_digest asc.
            for pair in proj_fwd.entries.windows(2) {
                let a = &pair[0];
                let b = &pair[1];
                let ordered = a.score > b.score
                    || (a.score == b.score && a.candidate.signer() < b.candidate.signer())
                    || (a.score == b.score
                        && a.candidate.signer() == b.candidate.signer()
                        && a.candidate_digest <= b.candidate_digest);
                prop_assert!(ordered, "entries violated canonical lens ordering");
            }

            // StoredUnverified must never be upgraded to proves_present().
            for entry in &proj_fwd.entries {
                prop_assert!(!entry.proves_present());
                if lens == Lens::LocalOverrides {
                    let expected = u64::from(local_signers.contains(entry.candidate.signer()));
                    prop_assert_eq!(entry.score, expected);
                }
            }
        }
    }

    #[test]
    fn interaction_and_standing_cohorts_score_only_accepted_members(
        seed_a in 1u8..100u8,
        seed_b in 101u8..200u8,
        in_cohort_count in 1u64..10_000u64,
        out_cohort_count in 1u64..10_000u64,
    ) {
        let (Some((_, cand_a)), Some((_, cand_b))) = (
            make_candidate(seed_a, vec![1], 1),
            make_candidate(seed_b, vec![2], 2),
        ) else {
            return Ok(());
        };
        let (Ok(id_a), Ok(id_b)) = (cand_a.candidate_id(), cand_b.candidate_id()) else {
            return Ok(());
        };
        let digest_a = *id_a.digest();
        let digest_b = *id_b.digest();

        let observer_in = [0x11u8; 32];
        let observer_out = [0x22u8; 32];
        let issuer_ok = [0x33u8; 32];
        let issuer_no = [0x44u8; 32];

        let mut evidence = LensEvidence::new();
        evidence.insert(
            digest_a,
            CandidateEvidence {
                presence: PresenceEvidence::None,
                interactions: vec![
                    InteractionAttestation {
                        observer: observer_in,
                        interactions: in_cohort_count,
                    },
                    InteractionAttestation {
                        observer: observer_out,
                        interactions: out_cohort_count,
                    },
                ],
                standing: vec![StandingClaim {
                    issuer: issuer_ok,
                    reference: "ref-a".to_owned(),
                }],
            },
        );
        evidence.insert(
            digest_b,
            CandidateEvidence {
                presence: PresenceEvidence::None,
                interactions: vec![InteractionAttestation {
                    observer: observer_out,
                    interactions: out_cohort_count,
                }],
                standing: vec![StandingClaim {
                    issuer: issuer_no,
                    reference: "ref-b".to_owned(),
                }],
            },
        );

        let policy = LensPolicy {
            version: 1,
            local_signers: BTreeSet::new(),
        };

        let mut cohort = BTreeSet::new();
        cohort.insert(observer_in);
        let Ok(ic_proj) = project(
            &[cand_a.clone(), cand_b.clone()],
            &evidence,
            &[],
            &[],
            &Lens::InteractionCohort { cohort },
            &policy,
        ) else {
            return Err(TestCaseError::fail("interaction cohort projection failed"));
        };
        prop_assert_eq!(ic_proj.entries[0].candidate_digest, digest_a);
        prop_assert_eq!(ic_proj.entries[0].score, in_cohort_count);
        prop_assert_eq!(ic_proj.entries[1].candidate_digest, digest_b);
        prop_assert_eq!(ic_proj.entries[1].score, 0);

        let mut accepted_issuers = BTreeSet::new();
        accepted_issuers.insert(issuer_ok);
        let Ok(sc_proj) = project(
            &[cand_a, cand_b],
            &evidence,
            &[],
            &[],
            &Lens::StandingCohort { accepted_issuers },
            &policy,
        ) else {
            return Err(TestCaseError::fail("standing cohort projection failed"));
        };
        prop_assert_eq!(sc_proj.entries[0].candidate_digest, digest_a);
        prop_assert_eq!(sc_proj.entries[0].score, 1);
        prop_assert_eq!(sc_proj.entries[1].candidate_digest, digest_b);
        prop_assert_eq!(sc_proj.entries[1].score, 0);
    }

    #[test]
    fn authority_group_lens_filters_curated_candidates_and_rejects_unknown_group(
        seed_a in 1u8..80u8,
        seed_b in 81u8..160u8,
        group_seed in 161u8..250u8,
        rank_a in 1u64..1_000u64,
    ) {
        let (Some((_, cand_a)), Some((_, cand_b))) = (
            make_candidate(seed_a, vec![10], 1),
            make_candidate(seed_b, vec![20], 2),
        ) else {
            return Ok(());
        };
        let Ok(id_a) = cand_a.candidate_id() else {
            return Ok(());
        };
        let digest_a = *id_a.digest();

        let group_key = SigningKey::from_bytes(&[group_seed; 32]);
        let group = AuthorityGroup {
            group_id: "curators.v1".to_owned(),
            group_key: group_key.verifying_key().to_bytes(),
        };
        let Ok(curation) = GroupCuration::sign("curators.v1", digest_a, rank_a, &group_key) else {
            return Err(TestCaseError::fail("GroupCuration::sign should succeed"));
        };
        prop_assert!(curation.verify().is_ok());
        prop_assert!(curation.canonical_bytes().is_ok());

        let policy = LensPolicy {
            version: 1,
            local_signers: BTreeSet::new(),
        };
        let evidence = LensEvidence::new();

        let Ok(proj) = project(
            &[cand_a.clone(), cand_b.clone()],
            &evidence,
            &[curation.clone()],
            &[group.clone()],
            &Lens::AuthorityGroup {
                group_id: "curators.v1".to_owned(),
            },
            &policy,
        ) else {
            return Err(TestCaseError::fail("authority group projection should succeed"));
        };
        prop_assert_eq!(proj.entries.len(), 1);
        prop_assert_eq!(proj.entries[0].candidate_digest, digest_a);
        prop_assert_eq!(proj.entries[0].score, rank_a);

        let unknown = project(
            &[cand_a, cand_b],
            &evidence,
            &[curation],
            &[group],
            &Lens::AuthorityGroup {
                group_id: "missing-group".to_owned(),
            },
            &policy,
        );
        prop_assert!(matches!(unknown, Err(NameLensError::UnknownGroup)));
    }
}
