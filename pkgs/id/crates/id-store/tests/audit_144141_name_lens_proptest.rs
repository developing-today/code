#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for `id_store::name_lens` (audit batch 2026-12-26T14:41:41Z).
//!
//! Covers:
//! - `PresenceEvidence::proves_present` classification invariants
//! - `GroupCuration::sign`, `verify`, and label boundary validation
//! - Ordering-lens completeness, score/signer/digest sort order, and permutation invariance
//! - `Lens::AuthorityGroup` filtering, max-rank aggregation, and forged-curation rejection

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_store::name_candidates::{ComparisonProfile, NameCandidate, NamePath};
use id_store::name_lens::{
    AuthorityGroup, CandidateEvidence, GroupCuration, InteractionAttestation, LENS_VERSION, Lens,
    LensEvidence, LensPolicy, MAX_GROUP_ID_BYTES, NameLensError, PresenceEvidence, StandingClaim,
    project,
};
use proptest::prelude::*;

fn make_candidate(name: &str, target: Vec<u8>, seed: [u8; 32]) -> NameCandidate {
    let key = SigningKey::from_bytes(&seed);
    let path = NamePath::new(vec![name.to_owned()], ComparisonProfile::Exact).unwrap();
    NameCandidate::sign(path, target, "src", "ns", 1, &key).unwrap()
}

proptest! {
    #[test]
    fn presence_evidence_only_proves_present_when_verified(
        digest in any::<[u8; 32]>(),
        responder_key in any::<[u8; 32]>(),
        epoch in any::<u64>(),
        observed_at in any::<u64>(),
    ) {
        let none = PresenceEvidence::None;
        prop_assert!(!none.proves_present());
        prop_assert!(none.subject_digest().is_none());

        let unverified = PresenceEvidence::StoredUnverified {
            subject_digest: digest,
            observed_at,
            location: "tier1".to_owned(),
        };
        prop_assert!(!unverified.proves_present());
        prop_assert_eq!(unverified.subject_digest(), Some(&digest));

        let verified = PresenceEvidence::VerifiedPresent {
            subject_digest: digest,
            responder: "node-a".to_owned(),
            responder_key,
            scope: "ns".to_owned(),
            epoch,
            observed_at,
        };
        prop_assert!(verified.proves_present());
        prop_assert_eq!(verified.subject_digest(), Some(&digest));
    }

    #[test]
    fn group_curation_sign_verify_and_group_id_bounds(
        group_id in "[A-Za-z0-9_.-]{1,24}",
        candidate in any::<[u8; 32]>(),
        rank in any::<u64>(),
        seed in any::<[u8; 32]>(),
        extra in 1usize..=16,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let curation = GroupCuration::sign(group_id.clone(), candidate, rank, &key).unwrap();
        prop_assert!(curation.verify().is_ok());
        prop_assert_eq!(curation.group_id(), group_id.as_str());
        prop_assert_eq!(curation.candidate(), &candidate);
        prop_assert_eq!(curation.declared_rank(), rank);
        prop_assert_eq!(curation.signer(), &key.verifying_key().to_bytes());
        prop_assert_eq!(
            curation.canonical_bytes().unwrap(),
            curation.canonical_bytes().unwrap()
        );

        prop_assert!(matches!(
            GroupCuration::sign("", candidate, rank, &key),
            Err(NameLensError::Invalid(_))
        ));
        let overlong = "g".repeat(MAX_GROUP_ID_BYTES + extra);
        prop_assert!(matches!(
            GroupCuration::sign(overlong, candidate, rank, &key),
            Err(NameLensError::Invalid(_))
        ));
    }

    #[test]
    fn ordering_lenses_are_complete_sorted_and_permutation_invariant(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        seed_c in any::<[u8; 32]>(),
        obs_in in any::<[u8; 32]>(),
        obs_out in any::<[u8; 32]>(),
        issuer in any::<[u8; 32]>(),
        count_a in 0u64..1000u64,
        count_b in 0u64..1000u64,
        count_c in 0u64..1000u64,
        policy_version in any::<u64>(),
    ) {
        prop_assume!(seed_a != seed_b && seed_a != seed_c && seed_b != seed_c);
        prop_assume!(obs_in != obs_out);

        let ca = make_candidate("alpha", vec![1], seed_a);
        let cb = make_candidate("alpha", vec![2], seed_b);
        let cc = make_candidate("alpha", vec![3], seed_c);

        let da = *ca.candidate_id().unwrap().digest();
        let db = *cb.candidate_id().unwrap().digest();
        let dc = *cc.candidate_id().unwrap().digest();

        let mut evidence = LensEvidence::new();
        evidence.insert(
            da,
            CandidateEvidence {
                presence: PresenceEvidence::None,
                interactions: vec![
                    InteractionAttestation {
                        observer: obs_in,
                        interactions: count_a,
                    },
                    InteractionAttestation {
                        observer: obs_out,
                        interactions: 5,
                    },
                ],
                standing: vec![StandingClaim {
                    issuer,
                    reference: "ref-a".to_owned(),
                }],
            },
        );
        evidence.insert(
            db,
            CandidateEvidence {
                presence: PresenceEvidence::None,
                interactions: vec![InteractionAttestation {
                    observer: obs_in,
                    interactions: count_b,
                }],
                standing: Vec::new(),
            },
        );
        evidence.insert(
            dc,
            CandidateEvidence {
                presence: PresenceEvidence::None,
                interactions: vec![InteractionAttestation {
                    observer: obs_out,
                    interactions: count_c,
                }],
                standing: Vec::new(),
            },
        );

        let mut local_signers = BTreeSet::new();
        local_signers.insert(*ca.signer());
        let policy = LensPolicy {
            version: policy_version,
            local_signers,
        };

        let mut cohort = BTreeSet::new();
        cohort.insert(obs_in);
        let mut accepted_issuers = BTreeSet::new();
        accepted_issuers.insert(issuer);

        let lenses = [
            Lens::LocalOverrides,
            Lens::TotalPopularity,
            Lens::InteractionCohort { cohort },
            Lens::StandingCohort { accepted_issuers },
        ];

        let fwd = vec![ca.clone(), cb.clone(), cc.clone()];
        let rev = vec![cc, cb, ca];

        for lens in &lenses {
            let p_fwd = project(&fwd, &evidence, &[], &[], lens, &policy).unwrap();
            let p_rev = project(&rev, &evidence, &[], &[], lens, &policy).unwrap();

            prop_assert_eq!(p_fwd.lens_version, LENS_VERSION);
            prop_assert_eq!(p_fwd.policy_version, policy_version);
            prop_assert_eq!(p_fwd.entries.len(), 3);
            prop_assert_eq!(p_fwd.entries.clone(), p_rev.entries);

            for pair in p_fwd.entries.windows(2) {
                let ord = pair[1]
                    .score
                    .cmp(&pair[0].score)
                    .then_with(|| pair[0].candidate.signer().cmp(pair[1].candidate.signer()))
                    .then_with(|| pair[0].candidate_digest.cmp(&pair[1].candidate_digest));
                prop_assert!(ord.is_le());
            }
        }
    }

    #[test]
    fn authority_group_lens_filters_takes_max_rank_and_rejects_mismatched_signer(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        group_seed in any::<[u8; 32]>(),
        rogue_seed in any::<[u8; 32]>(),
        rank_lo in 0u64..1000u64,
        rank_hi in 1000u64..5000u64,
    ) {
        prop_assume!(seed_a != seed_b && group_seed != rogue_seed);

        let ca = make_candidate("beta", vec![1], seed_a);
        let cb = make_candidate("beta", vec![2], seed_b);
        let da = *ca.candidate_id().unwrap().digest();

        let group_key = SigningKey::from_bytes(&group_seed);
        let rogue_key = SigningKey::from_bytes(&rogue_seed);
        let groups = vec![AuthorityGroup {
            group_id: "curators".to_owned(),
            group_key: group_key.verifying_key().to_bytes(),
        }];

        let cur_lo = GroupCuration::sign("curators", da, rank_lo, &group_key).unwrap();
        let cur_hi = GroupCuration::sign("curators", da, rank_hi, &group_key).unwrap();
        let policy = LensPolicy {
            version: 1,
            local_signers: BTreeSet::new(),
        };
        let lens = Lens::AuthorityGroup {
            group_id: "curators".to_owned(),
        };

        let proj = project(
            &[ca.clone(), cb.clone()],
            &LensEvidence::new(),
            &[cur_lo, cur_hi],
            &groups,
            &lens,
            &policy,
        )
        .unwrap();
        prop_assert_eq!(proj.entries.len(), 1);
        prop_assert_eq!(proj.entries[0].candidate_digest, da);
        prop_assert_eq!(proj.entries[0].score, rank_hi);

        let rogue_cur = GroupCuration::sign("curators", da, rank_hi, &rogue_key).unwrap();
        let err = project(
            &[ca, cb],
            &LensEvidence::new(),
            &[rogue_cur],
            &groups,
            &lens,
            &policy,
        );
        prop_assert_eq!(err, Err(NameLensError::CurationSignerMismatch));
    }
}
