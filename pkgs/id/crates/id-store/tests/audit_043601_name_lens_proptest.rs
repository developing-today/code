#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for `id_store::name_lens` (run 043601).
//!
//! Covers:
//! - Ordering-lens completeness, version stamping, and deterministic sort order
//! - `TotalPopularity`, `InteractionCohort`, and `LocalOverrides` score invariants
//! - `PresenceEvidence` invariance over projection ordering and `proves_present` contract
//! - `Lens::AuthorityGroup` filtering, max-rank selection, conflicting groups, and forged curation rejection
//! - `GroupCuration::sign` label boundaries and canonical byte determinism

use std::cmp::Reverse;
use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_store::name_candidates::{ComparisonProfile, NameCandidate, NamePath};
use id_store::name_lens::{
    AuthorityGroup, CandidateEvidence, GroupCuration, InteractionAttestation, LENS_VERSION, Lens,
    LensEvidence, LensPolicy, MAX_GROUP_ID_BYTES, NameLensError, PresenceEvidence, StandingClaim,
    project,
};
use proptest::prelude::*;

fn make_candidate(label: &str, payload: u8, key_seed: u8) -> NameCandidate {
    let key = SigningKey::from_bytes(&[key_seed; 32]);
    let path = NamePath::new(vec![label.to_owned()], ComparisonProfile::Exact).unwrap();
    NameCandidate::sign(path, vec![payload, key_seed], "audit", "default", 1, &key).unwrap()
}

fn digest_of(candidate: &NameCandidate) -> [u8; 32] {
    *candidate.candidate_id().unwrap().digest()
}

proptest! {
    #[test]
    fn ordering_lenses_preserve_candidates_stamp_versions_and_sort_canonically(
        seeds in prop::collection::vec((1u8..12, any::<u8>(), 0u64..50, 0u64..50), 1..10),
        policy_version in any::<u64>(),
        local_seed in 1u8..12,
        observer_a in any::<[u8; 32]>(),
        observer_b in any::<[u8; 32]>(),
    ) {
        let mut candidates = Vec::with_capacity(seeds.len());
        let mut evidence = LensEvidence::new();

        for (idx, (key_seed, payload, count_a, count_b)) in seeds.iter().enumerate() {
            let cand = make_candidate("service", payload.wrapping_add(idx as u8), *key_seed);
            let dig = digest_of(&cand);
            evidence.insert(
                dig,
                CandidateEvidence {
                    presence: PresenceEvidence::None,
                    interactions: vec![
                        InteractionAttestation {
                            observer: observer_a,
                            interactions: *count_a,
                        },
                        InteractionAttestation {
                            observer: observer_b,
                            interactions: *count_b,
                        },
                    ],
                    standing: vec![StandingClaim {
                        issuer: observer_a,
                        reference: format!("claim-{idx}"),
                    }],
                },
            );
            candidates.push(cand);
        }

        let local_signer = SigningKey::from_bytes(&[local_seed; 32])
            .verifying_key()
            .to_bytes();
        let mut local_signers = BTreeSet::new();
        local_signers.insert(local_signer);
        let policy = LensPolicy {
            version: policy_version,
            local_signers,
        };

        let mut cohort = BTreeSet::new();
        cohort.insert(observer_a);
        let mut accepted_issuers = BTreeSet::new();
        accepted_issuers.insert(observer_a);

        let lenses = [
            Lens::LocalOverrides,
            Lens::TotalPopularity,
            Lens::InteractionCohort { cohort },
            Lens::StandingCohort { accepted_issuers },
        ];

        for lens in &lenses {
            let proj = project(&candidates, &evidence, &[], &[], lens, &policy).unwrap();
            prop_assert_eq!(proj.lens_version, LENS_VERSION);
            prop_assert_eq!(proj.policy_version, policy_version);
            prop_assert_eq!(proj.entries.len(), candidates.len());

            for pair in proj.entries.windows(2) {
                let k0 = (
                    Reverse(pair[0].score),
                    *pair[0].candidate.signer(),
                    pair[0].candidate_digest,
                );
                let k1 = (
                    Reverse(pair[1].score),
                    *pair[1].candidate.signer(),
                    pair[1].candidate_digest,
                );
                prop_assert!(k0 <= k1);
            }
        }
    }

    #[test]
    fn presence_evidence_never_alters_ordering_and_only_verified_proves_present(
        seeds in prop::collection::vec((1u8..8, any::<u8>(), 0u64..100), 1..8),
        responder_key in any::<[u8; 32]>(),
        epoch in any::<u64>(),
        observed_at in any::<u64>(),
    ) {
        let candidates: Vec<NameCandidate> = seeds
            .iter()
            .enumerate()
            .map(|(idx, (k, p, _))| make_candidate("node", p.wrapping_add(idx as u8), *k))
            .collect();

        let mut ev_none = LensEvidence::new();
        let mut ev_mixed = LensEvidence::new();

        for (idx, (cand, (_, _, count))) in candidates.iter().zip(seeds.iter()).enumerate() {
            let dig = digest_of(cand);
            let att = vec![InteractionAttestation {
                observer: [9u8; 32],
                interactions: *count,
            }];
            ev_none.insert(
                dig,
                CandidateEvidence {
                    presence: PresenceEvidence::None,
                    interactions: att.clone(),
                    standing: Vec::new(),
                },
            );
            let presence = match idx % 3 {
                0 => PresenceEvidence::None,
                1 => PresenceEvidence::StoredUnverified {
                    subject_digest: dig,
                    observed_at,
                    location: "disk".to_owned(),
                },
                _ => PresenceEvidence::VerifiedPresent {
                    subject_digest: dig,
                    responder: "gate".to_owned(),
                    responder_key,
                    scope: "default".to_owned(),
                    epoch,
                    observed_at,
                },
            };
            ev_mixed.insert(
                dig,
                CandidateEvidence {
                    presence,
                    interactions: att,
                    standing: Vec::new(),
                },
            );
        }

        let policy = LensPolicy {
            version: 1,
            local_signers: BTreeSet::new(),
        };
        let p_none = project(&candidates, &ev_none, &[], &[], &Lens::TotalPopularity, &policy).unwrap();
        let p_mixed = project(&candidates, &ev_mixed, &[], &[], &Lens::TotalPopularity, &policy).unwrap();

        let order_none: Vec<([u8; 32], u64)> = p_none
            .entries
            .iter()
            .map(|e| (e.candidate_digest, e.score))
            .collect();
        let order_mixed: Vec<([u8; 32], u64)> = p_mixed
            .entries
            .iter()
            .map(|e| (e.candidate_digest, e.score))
            .collect();
        prop_assert_eq!(order_none, order_mixed);

        for entry in &p_mixed.entries {
            prop_assert_eq!(
                entry.proves_present(),
                matches!(entry.presence, PresenceEvidence::VerifiedPresent { .. })
            );
        }
    }

    #[test]
    fn authority_group_filters_max_ranks_and_rejects_mismatched_or_conflicting_keys(
        rank_a in 0u64..1000,
        rank_b in 0u64..1000,
        group_seed in 1u8..50,
        forger_seed in 51u8..100,
    ) {
        let group_key = SigningKey::from_bytes(&[group_seed; 32]);
        let forger_key = SigningKey::from_bytes(&[forger_seed; 32]);
        let cand_curated = make_candidate("app", 1, 2);
        let cand_uncurated = make_candidate("app", 2, 3);
        let dig_curated = digest_of(&cand_curated);

        let cur_a = GroupCuration::sign("curators", dig_curated, rank_a, &group_key).unwrap();
        let cur_b = GroupCuration::sign("curators", dig_curated, rank_b, &group_key).unwrap();
        let group = AuthorityGroup {
            group_id: "curators".to_owned(),
            group_key: group_key.verifying_key().to_bytes(),
        };
        let policy = LensPolicy {
            version: 1,
            local_signers: BTreeSet::new(),
        };
        let lens = Lens::AuthorityGroup {
            group_id: "curators".to_owned(),
        };

        let proj = project(
            &[cand_curated.clone(), cand_uncurated.clone()],
            &LensEvidence::new(),
            &[cur_a.clone(), cur_b],
            &[group.clone()],
            &lens,
            &policy,
        )
        .unwrap();
        prop_assert_eq!(proj.entries.len(), 1);
        prop_assert_eq!(proj.entries[0].candidate_digest, dig_curated);
        prop_assert_eq!(proj.entries[0].score, rank_a.max(rank_b));

        // Unknown group rejected.
        let unknown = project(
            &[cand_curated.clone()],
            &LensEvidence::new(),
            &[],
            &[],
            &lens,
            &policy,
        );
        prop_assert_eq!(unknown, Err(NameLensError::UnknownGroup));

        // Conflicting group registration rejected with Invalid.
        let conflict_group = AuthorityGroup {
            group_id: "curators".to_owned(),
            group_key: forger_key.verifying_key().to_bytes(),
        };
        let conflict = project(
            &[cand_curated.clone()],
            &LensEvidence::new(),
            &[cur_a],
            &[group.clone(), conflict_group],
            &lens,
            &policy,
        );
        prop_assert!(matches!(conflict, Err(NameLensError::Invalid(_))));

        // Mismatched curation signer rejected.
        let forged = GroupCuration::sign("curators", dig_curated, 999, &forger_key).unwrap();
        let mismatch = project(
            &[cand_curated],
            &LensEvidence::new(),
            &[forged],
            &[group],
            &lens,
            &policy,
        );
        prop_assert_eq!(mismatch, Err(NameLensError::CurationSignerMismatch));
    }

    #[test]
    fn group_curation_label_boundaries_and_canonical_bytes_determinism(
        valid_len in 1usize..=MAX_GROUP_ID_BYTES,
        excess in 1usize..32,
        rank in any::<u64>(),
        key_seed in 1u8..128,
        cand_digest in any::<[u8; 32]>(),
    ) {
        let key = SigningKey::from_bytes(&[key_seed; 32]);
        let valid_label = "g".repeat(valid_len);
        let cur = GroupCuration::sign(&valid_label, cand_digest, rank, &key).unwrap();
        prop_assert_eq!(cur.group_id(), valid_label.as_str());
        prop_assert_eq!(cur.candidate(), &cand_digest);
        prop_assert_eq!(cur.declared_rank(), rank);
        prop_assert_eq!(cur.signer(), &key.verifying_key().to_bytes());
        cur.verify().unwrap();

        let bytes_a = cur.canonical_bytes().unwrap();
        let bytes_b = cur.canonical_bytes().unwrap();
        prop_assert_eq!(bytes_a, bytes_b);

        prop_assert!(matches!(
            GroupCuration::sign("", cand_digest, rank, &key),
            Err(NameLensError::Invalid(_))
        ));
        let too_long = "g".repeat(MAX_GROUP_ID_BYTES + excess);
        prop_assert!(matches!(
            GroupCuration::sign(too_long, cand_digest, rank, &key),
            Err(NameLensError::Invalid(_))
        ));
        prop_assert!(matches!(
            GroupCuration::sign("bad\nlabel", cand_digest, rank, &key),
            Err(NameLensError::Invalid(_))
        ));
    }
}
