//! Pass-4 property-based audit tests for `id_store::name_lens` (run 175801).
//!
//! Refs #10256, #10281, #9121.
//!
//! Validates:
//! - Ordering lenses (`LocalOverrides`, `TotalPopularity`, `InteractionCohort`,
//!   `StandingCohort`) preserve candidate cardinality, are permutation-invariant,
//!   obey `(score desc, signer asc, candidate_digest asc)`, and keep ordering
//!   completely isolated from `PresenceEvidence`.
//! - `PresenceEvidence::proves_present()` is true exclusively for
//!   `VerifiedPresent` (never `StoredUnverified` or `None`) and preserves
//!   `subject_digest()` verbatim.
//! - `StandingCohort` assigns binary membership scores (`0` or `1`) based
//!   solely on issuer membership while treating claim references as opaque.
//! - `AuthorityGroup` filters strictly to curated candidates, takes the max
//!   `declared_rank` across duplicate curations, ignores unrelated groups, and
//!   rejects `UnknownGroup`, conflicting group key registrations, and
//!   `CurationSignerMismatch`.
//! - `GroupCuration::sign` / `verify` / `canonical_bytes` round-trip and
//!   enforce `MAX_GROUP_ID_BYTES` and non-empty visible label bounds.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_store::name_candidates::{ComparisonProfile, NameCandidate, NamePath};
use id_store::name_lens::{
    AuthorityGroup, CandidateEvidence, GroupCuration, InteractionAttestation, LENS_VERSION, Lens,
    LensEvidence, LensPolicy, MAX_GROUP_ID_BYTES, NameLensError, PresenceEvidence, StandingClaim,
    project,
};
use proptest::prelude::*;

fn key_from_seed(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn signed_candidate(seed: u8, target_byte: u8, freshness: u64) -> NameCandidate {
    let key = key_from_seed(seed);
    let path = NamePath::new(["org", "lens-audit"], ComparisonProfile::Exact).unwrap();
    NameCandidate::sign(
        path,
        vec![target_byte, seed],
        format!("src-{seed}"),
        "scope-main",
        freshness,
        &key,
    )
    .unwrap()
}

fn visible_group_id() -> BoxedStrategy<String> {
    proptest::string::string_regex("[a-zA-Z0-9._:-]{1,32}")
        .map(Strategy::boxed)
        .unwrap_or_else(|_| Just("curators".to_owned()).boxed())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// Across `LocalOverrides`, `TotalPopularity`, and `InteractionCohort`,
    /// projections must be bijective, permutation-invariant, strictly sorted by
    /// `(score desc, signer asc, candidate_digest asc)`, and unaffected in
    /// order/score by changing `PresenceEvidence`.
    #[test]
    fn prop_ordering_lenses_permutation_invariance_and_presence_isolation(
        seeds in prop::collection::hash_set(1u8..=180u8, 2..=6),
        counts in prop::collection::vec(
            prop_oneof![Just(0u64), Just(1u64), Just(u64::MAX - 5), 0u64..500u64],
            4..=12,
        ),
        policy_version in 1u64..=50u64,
        observer_a in 181u8..=210u8,
        observer_b in 211u8..=240u8,
    ) {
        let candidates: Vec<NameCandidate> = seeds
            .into_iter()
            .enumerate()
            .map(|(i, s)| signed_candidate(s, (i as u8).wrapping_add(3), (i as u64) + 1))
            .collect();
        let mut reversed = candidates.clone();
        reversed.reverse();

        let obs_a = key_from_seed(observer_a).verifying_key().to_bytes();
        let obs_b = key_from_seed(observer_b).verifying_key().to_bytes();

        let mut local_signers = BTreeSet::new();
        local_signers.insert(*candidates[0].signer());
        let policy = LensPolicy {
            version: policy_version,
            local_signers,
        };

        let mut ev_plain = LensEvidence::new();
        let mut ev_mixed_presence = LensEvidence::new();
        for (idx, cand) in candidates.iter().enumerate() {
            let digest = *cand.candidate_id().unwrap().digest();
            let c1 = counts[idx % counts.len()];
            let c2 = counts[(idx + 1) % counts.len()];
            let interactions = vec![
                InteractionAttestation { observer: obs_a, interactions: c1 },
                InteractionAttestation { observer: obs_b, interactions: c2 },
            ];
            ev_plain.insert(
                digest,
                CandidateEvidence {
                    presence: PresenceEvidence::None,
                    interactions: interactions.clone(),
                    standing: Vec::new(),
                },
            );
            let presence = match idx % 3 {
                0 => PresenceEvidence::None,
                1 => PresenceEvidence::StoredUnverified {
                    subject_digest: digest,
                    observed_at: 100 + idx as u64,
                    location: "disk/cache".to_owned(),
                },
                _ => PresenceEvidence::VerifiedPresent {
                    subject_digest: digest,
                    responder: "gate-1".to_owned(),
                    responder_key: obs_a,
                    scope: "scope-main".to_owned(),
                    epoch: 7,
                    observed_at: 200 + idx as u64,
                },
            };
            ev_mixed_presence.insert(
                digest,
                CandidateEvidence {
                    presence,
                    interactions,
                    standing: Vec::new(),
                },
            );
        }

        let mut cohort = BTreeSet::new();
        cohort.insert(obs_a);
        let lenses = [
            Lens::LocalOverrides,
            Lens::TotalPopularity,
            Lens::InteractionCohort { cohort },
        ];

        for lens in &lenses {
            let p_fwd = project(&candidates, &ev_mixed_presence, &[], &[], lens, &policy).unwrap();
            let p_rev = project(&reversed, &ev_mixed_presence, &[], &[], lens, &policy).unwrap();
            let p_plain = project(&candidates, &ev_plain, &[], &[], lens, &policy).unwrap();

            prop_assert_eq!(p_fwd.lens_version, LENS_VERSION);
            prop_assert_eq!(p_fwd.policy_version, policy_version);
            prop_assert_eq!(p_fwd.entries.len(), candidates.len());
            prop_assert_eq!(&p_fwd, &p_rev);

            // Presence evidence must never change ordering or scores.
            let fwd_order: Vec<_> = p_fwd
                .entries
                .iter()
                .map(|e| (e.candidate_digest, e.score))
                .collect();
            let plain_order: Vec<_> = p_plain
                .entries
                .iter()
                .map(|e| (e.candidate_digest, e.score))
                .collect();
            prop_assert_eq!(fwd_order, plain_order);

            // Verify canonical tie-break order and presence classification.
            for pair in p_fwd.entries.windows(2) {
                let left = (
                    std::cmp::Reverse(pair[0].score),
                    *pair[0].candidate.signer(),
                    pair[0].candidate_digest,
                );
                let right = (
                    std::cmp::Reverse(pair[1].score),
                    *pair[1].candidate.signer(),
                    pair[1].candidate_digest,
                );
                prop_assert!(left <= right);
            }

            for entry in &p_fwd.entries {
                match &entry.presence {
                    PresenceEvidence::VerifiedPresent { subject_digest, .. } => {
                        prop_assert!(entry.proves_present());
                        prop_assert_eq!(entry.presence.subject_digest(), Some(subject_digest));
                    }
                    PresenceEvidence::StoredUnverified { subject_digest, .. } => {
                        prop_assert!(!entry.proves_present());
                        prop_assert_eq!(entry.presence.subject_digest(), Some(subject_digest));
                    }
                    PresenceEvidence::None => {
                        prop_assert!(!entry.proves_present());
                        prop_assert_eq!(entry.presence.subject_digest(), None);
                    }
                }
            }
        }
    }

    /// `StandingCohort` must score `1` iff at least one claim's issuer is
    /// accepted (never summing multiple claims or interpreting `reference`),
    /// and `0` otherwise.
    #[test]
    fn prop_standing_cohort_binary_membership_and_opaque_references(
        seeds in prop::collection::hash_set(1u8..=150u8, 2..=5),
        issuer_accepted_seed in 151u8..=180u8,
        issuer_other_seed in 181u8..=210u8,
        opaque_ref in "[a-zA-Z0-9:/_ -]{0,24}",
    ) {
        let candidates: Vec<NameCandidate> = seeds
            .into_iter()
            .enumerate()
            .map(|(i, s)| signed_candidate(s, (i as u8).wrapping_add(11), (i as u64) + 1))
            .collect();

        let accepted = key_from_seed(issuer_accepted_seed).verifying_key().to_bytes();
        let other = key_from_seed(issuer_other_seed).verifying_key().to_bytes();

        let mut evidence = LensEvidence::new();
        let member_digest = *candidates[0].candidate_id().unwrap().digest();
        evidence.insert(
            member_digest,
            CandidateEvidence {
                presence: PresenceEvidence::None,
                interactions: Vec::new(),
                standing: vec![
                    StandingClaim { issuer: accepted, reference: opaque_ref.clone() },
                    StandingClaim { issuer: accepted, reference: format!("dup:{opaque_ref}") },
                ],
            },
        );
        let non_member_digest = *candidates[1].candidate_id().unwrap().digest();
        evidence.insert(
            non_member_digest,
            CandidateEvidence {
                presence: PresenceEvidence::None,
                interactions: Vec::new(),
                standing: vec![StandingClaim { issuer: other, reference: opaque_ref }],
            },
        );

        let mut accepted_issuers = BTreeSet::new();
        accepted_issuers.insert(accepted);
        let lens = Lens::StandingCohort { accepted_issuers };
        prop_assert_eq!(lens.name(), "standing_cohort");

        let policy = LensPolicy {
            version: 1,
            local_signers: BTreeSet::new(),
        };
        let proj = project(&candidates, &evidence, &[], &[], &lens, &policy).unwrap();
        prop_assert_eq!(proj.entries.len(), candidates.len());

        for entry in &proj.entries {
            if entry.candidate_digest == member_digest {
                prop_assert_eq!(entry.score, 1);
            } else {
                prop_assert_eq!(entry.score, 0);
            }
        }
    }

    /// `AuthorityGroup` must filter strictly to curated candidates, select the
    /// highest `declared_rank` across repeated curations, ignore other groups'
    /// curations, and reject unknown groups, conflicting registrations, and
    /// signer mismatches.
    #[test]
    fn prop_authority_group_filter_max_rank_and_forgery_rejection(
        group_id in visible_group_id(),
        rank_lo in 0u64..=1000u64,
        rank_delta in 1u64..=1000u64,
        group_key_seed in 200u8..=220u8,
        forger_key_seed in 221u8..=240u8,
    ) {
        let rank_hi = rank_lo + rank_delta;
        let cand_a = signed_candidate(10, 1, 1);
        let cand_b = signed_candidate(20, 2, 2);
        let dig_a = *cand_a.candidate_id().unwrap().digest();
        let dig_b = *cand_b.candidate_id().unwrap().digest();

        let group_key = key_from_seed(group_key_seed);
        let forger_key = key_from_seed(forger_key_seed);
        let group = AuthorityGroup {
            group_id: group_id.clone(),
            group_key: group_key.verifying_key().to_bytes(),
        };

        let cur_lo = GroupCuration::sign(&group_id, dig_a, rank_lo, &group_key).unwrap();
        let cur_hi = GroupCuration::sign(&group_id, dig_a, rank_hi, &group_key).unwrap();
        let other_group_cur = GroupCuration::sign(
            format!("{group_id}-other"),
            dig_b,
            9999,
            &forger_key,
        )
        .unwrap();

        let lens = Lens::AuthorityGroup {
            group_id: group_id.clone(),
        };
        prop_assert_eq!(lens.name(), "authority_group");
        let policy = LensPolicy {
            version: 3,
            local_signers: BTreeSet::new(),
        };

        let proj = project(
            &[cand_a.clone(), cand_b.clone()],
            &LensEvidence::new(),
            &[cur_lo.clone(), cur_hi, other_group_cur],
            &[group.clone()],
            &lens,
            &policy,
        )
        .unwrap();
        prop_assert_eq!(proj.entries.len(), 1);
        prop_assert_eq!(proj.entries[0].candidate_digest, dig_a);
        prop_assert_eq!(proj.entries[0].score, rank_hi);

        // Unregistered group -> UnknownGroup.
        let err_unknown = project(
            &[cand_a.clone()],
            &LensEvidence::new(),
            &[cur_lo.clone()],
            &[],
            &lens,
            &policy,
        )
        .unwrap_err();
        prop_assert_eq!(err_unknown, NameLensError::UnknownGroup);

        // Conflicting key registration -> Invalid.
        let conflict_group = AuthorityGroup {
            group_id: group_id.clone(),
            group_key: forger_key.verifying_key().to_bytes(),
        };
        let err_conflict = project(
            &[cand_a.clone()],
            &LensEvidence::new(),
            &[cur_lo],
            &[group.clone(), conflict_group],
            &lens,
            &policy,
        )
        .unwrap_err();
        prop_assert!(matches!(err_conflict, NameLensError::Invalid(_)));

        // Forged curation naming selected group with wrong signer -> CurationSignerMismatch.
        let forged = GroupCuration::sign(&group_id, dig_b, 42, &forger_key).unwrap();
        let err_forged = project(
            &[cand_a, cand_b],
            &LensEvidence::new(),
            &[forged],
            &[group],
            &lens,
            &policy,
        )
        .unwrap_err();
        prop_assert_eq!(err_forged, NameLensError::CurationSignerMismatch);
    }

    /// `GroupCuration::sign` must verify cleanly, expose exact getters and
    /// deterministic `canonical_bytes`, accept exact `MAX_GROUP_ID_BYTES`, and
    /// reject empty, oversized, or control-character `group_id`s.
    #[test]
    fn prop_group_curation_sign_verify_and_group_id_bounds(
        group_id in visible_group_id(),
        candidate in any::<[u8; 32]>(),
        declared_rank in any::<u64>(),
        key_seed in 1u8..=250u8,
        extra_bytes in 1usize..=32usize,
    ) {
        let key = key_from_seed(key_seed);
        let curation = GroupCuration::sign(&group_id, candidate, declared_rank, &key).unwrap();
        prop_assert!(curation.verify().is_ok());
        prop_assert_eq!(curation.group_id(), group_id.as_str());
        prop_assert_eq!(curation.candidate(), &candidate);
        prop_assert_eq!(curation.declared_rank(), declared_rank);
        prop_assert_eq!(curation.signer(), &key.verifying_key().to_bytes());
        prop_assert_eq!(
            curation.canonical_bytes().unwrap(),
            curation.canonical_bytes().unwrap(),
        );

        let at_cap = "g".repeat(MAX_GROUP_ID_BYTES);
        prop_assert!(GroupCuration::sign(&at_cap, candidate, declared_rank, &key).is_ok());

        let over_cap = "g".repeat(MAX_GROUP_ID_BYTES + extra_bytes);
        prop_assert!(matches!(
            GroupCuration::sign(&over_cap, candidate, declared_rank, &key),
            Err(NameLensError::Invalid(_))
        ));
        prop_assert!(matches!(
            GroupCuration::sign("", candidate, declared_rank, &key),
            Err(NameLensError::Invalid(_))
        ));
        let with_ctrl = format!("{group_id}\n");
        prop_assert!(matches!(
            GroupCuration::sign(&with_ctrl, candidate, declared_rank, &key),
            Err(NameLensError::Invalid(_))
        ));
    }
}
