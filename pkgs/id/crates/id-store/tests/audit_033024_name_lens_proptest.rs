//! Property-based tests for `name_lens` projection invariants, authority-group
//! curations, and presence evidence preservation (Refs #10281, #9121, #4405, #20785).
//!
//! Validates:
//! - Permutation invariance and deterministic total ordering (`score desc`,
//!   `signer asc`, `candidate_digest asc`) across `LocalOverrides`,
//!   `TotalPopularity`, `InteractionCohort`, `StandingCohort`, and
//!   `AuthorityGroup` lenses.
//! - Saturating arithmetic on `TotalPopularity` and `InteractionCohort` scores
//!   (no overflow even near `u64::MAX`).
//! - Exact preservation of `PresenceEvidence` classification (`StoredUnverified`
//!   never upgraded to `proves_present()`).
//! - `GroupCuration::sign`, `verify`, `canonical_bytes`, `UnknownGroup`,
//!   `CurationSignerMismatch`, and invalid/oversized `group_id` rejection.

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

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
    let path = NamePath::new(["org", "service"], ComparisonProfile::Exact).unwrap();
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

fn group_id_strategy() -> BoxedStrategy<String> {
    proptest::string::string_regex("[a-zA-Z0-9._:-]{1,32}")
        .map(Strategy::boxed)
        .unwrap_or_else(|_| Just("curators".to_owned()).boxed())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `TotalPopularity` and `InteractionCohort` must be permutation-invariant,
    /// use saturating addition without panicking at `u64::MAX`, obey
    /// `(score desc, signer asc, candidate_digest asc)`, and preserve
    /// `PresenceEvidence` verbatim.
    #[test]
    fn prop_popularity_and_cohort_lenses_permutation_invariance_and_saturation(
        seeds in prop::collection::hash_set(1u8..=200u8, 2..=5),
        counts in prop::collection::vec(
            prop_oneof![Just(0u64), Just(1u64), Just(u64::MAX / 2), Just(u64::MAX - 1), 0u64..1000u64],
            4..=12,
        ),
        policy_version in 1u64..=100u64,
        observer_a in 201u8..=220u8,
        observer_b in 221u8..=240u8,
    ) {
        let candidates: Vec<NameCandidate> = seeds
            .into_iter()
            .enumerate()
            .map(|(i, s)| signed_candidate(s, (i as u8).wrapping_add(1), i as u64 + 1))
            .collect();
        let mut reversed = candidates.clone();
        reversed.reverse();

        let obs_a = key_from_seed(observer_a).verifying_key().to_bytes();
        let obs_b = key_from_seed(observer_b).verifying_key().to_bytes();

        let mut evidence = LensEvidence::new();
        for (idx, cand) in candidates.iter().enumerate() {
            let digest = *cand.candidate_id().unwrap().digest();
            let c1 = counts[idx % counts.len()];
            let c2 = counts[(idx + 1) % counts.len()];
            let presence = if idx % 2 == 0 {
                PresenceEvidence::StoredUnverified {
                    subject_digest: digest,
                    observed_at: 10,
                    location: "disk-a".to_owned(),
                }
            } else {
                PresenceEvidence::None
            };
            evidence.insert(
                digest,
                CandidateEvidence {
                    presence,
                    interactions: vec![
                        InteractionAttestation { observer: obs_a, interactions: c1 },
                        InteractionAttestation { observer: obs_b, interactions: c2 },
                    ],
                    standing: Vec::new(),
                },
            );
        }

        let policy = LensPolicy {
            version: policy_version,
            local_signers: BTreeSet::new(),
        };

        let proj_fwd = project(&candidates, &evidence, &[], &[], &Lens::TotalPopularity, &policy).unwrap();
        let proj_rev = project(&reversed, &evidence, &[], &[], &Lens::TotalPopularity, &policy).unwrap();

        prop_assert_eq!(proj_fwd.lens_version, LENS_VERSION);
        prop_assert_eq!(proj_fwd.policy_version, policy_version);
        prop_assert_eq!(&proj_fwd.entries, &proj_rev.entries);
        prop_assert_eq!(proj_fwd.entries.len(), candidates.len());

        for pair in proj_fwd.entries.windows(2) {
            let left = &pair[0];
            let right = &pair[1];
            let ord = right
                .score
                .cmp(&left.score)
                .then_with(|| left.candidate.signer().cmp(right.candidate.signer()))
                .then_with(|| left.candidate_digest.cmp(&right.candidate_digest));
            prop_assert!(ord != std::cmp::Ordering::Greater);
        }
        for entry in &proj_fwd.entries {
            // StoredUnverified and None must never prove presence.
            prop_assert!(!entry.proves_present());
        }

        let mut cohort = BTreeSet::new();
        cohort.insert(obs_a);
        let cohort_lens = Lens::InteractionCohort { cohort };
        let cohort_fwd = project(&candidates, &evidence, &[], &[], &cohort_lens, &policy).unwrap();
        let cohort_rev = project(&reversed, &evidence, &[], &[], &cohort_lens, &policy).unwrap();
        prop_assert_eq!(&cohort_fwd.entries, &cohort_rev.entries);

        // Cohort score must never exceed TotalPopularity score for the same candidate.
        for c_entry in &cohort_fwd.entries {
            let total_entry = proj_fwd
                .entries
                .iter()
                .find(|e| e.candidate_digest == c_entry.candidate_digest)
                .unwrap();
            prop_assert!(c_entry.score <= total_entry.score);
        }
    }

    /// `LocalOverrides` and `StandingCohort` must produce binary scores `{0, 1}`
    /// and rank all matching candidates strictly ahead of non-matching ones.
    #[test]
    fn prop_local_overrides_and_standing_cohort_binary_scoring(
        seeds in prop::collection::hash_set(1u8..=150u8, 2..=5),
        issuer_seed in 200u8..=250u8,
        claim_ref in group_id_strategy(),
    ) {
        let candidates: Vec<NameCandidate> = seeds
            .into_iter()
            .enumerate()
            .map(|(i, s)| signed_candidate(s, i as u8 + 7, 42))
            .collect();

        let local_signer = *candidates[0].signer();
        let mut local_signers = BTreeSet::new();
        local_signers.insert(local_signer);
        let policy = LensPolicy {
            version: 3,
            local_signers,
        };

        let local_proj = project(
            &candidates,
            &LensEvidence::new(),
            &[],
            &[],
            &Lens::LocalOverrides,
            &policy,
        )
        .unwrap();
        prop_assert_eq!(local_proj.entries[0].score, 1);
        prop_assert_eq!(*local_proj.entries[0].candidate.signer(), local_signer);
        for entry in &local_proj.entries[1..] {
            prop_assert_eq!(entry.score, 0);
        }

        let issuer_key = key_from_seed(issuer_seed).verifying_key().to_bytes();
        let mut evidence = LensEvidence::new();
        let target_digest = *candidates[0].candidate_id().unwrap().digest();
        evidence.insert(
            target_digest,
            CandidateEvidence {
                presence: PresenceEvidence::None,
                interactions: Vec::new(),
                standing: vec![StandingClaim {
                    issuer: issuer_key,
                    reference: claim_ref,
                }],
            },
        );
        let mut accepted = BTreeSet::new();
        accepted.insert(issuer_key);
        let standing_proj = project(
            &candidates,
            &evidence,
            &[],
            &[],
            &Lens::StandingCohort { accepted_issuers: accepted },
            &policy,
        )
        .unwrap();
        prop_assert_eq!(standing_proj.entries[0].score, 1);
        prop_assert_eq!(standing_proj.entries[0].candidate_digest, target_digest);
        for entry in &standing_proj.entries[1..] {
            prop_assert_eq!(entry.score, 0);
        }
    }

    /// `GroupCuration::sign` / `verify` / `canonical_bytes` and `Lens::AuthorityGroup`
    /// must filter to curated candidates, resolve duplicate curations via `max(rank)`,
    /// reject unregistered groups (`UnknownGroup`), reject foreign signers
    /// (`CurationSignerMismatch`), and reject invalid/oversized group IDs.
    #[test]
    fn prop_authority_group_curation_filtering_max_rank_and_guards(
        group_id in group_id_strategy(),
        group_seed in 1u8..=80u8,
        wrong_seed in 81u8..=160u8,
        rank_a in 0u64..=10_000u64,
        rank_b in 0u64..=10_000u64,
    ) {
        let group_key = key_from_seed(group_seed);
        let wrong_key = key_from_seed(wrong_seed);
        let cand_1 = signed_candidate(170, 1, 1);
        let cand_2 = signed_candidate(171, 2, 2);
        let digest_1 = *cand_1.candidate_id().unwrap().digest();

        // Invalid group IDs (empty, containing a control character, or
        // > MAX_GROUP_ID_BYTES) must fail. The production contract in
        // `checked_group_id` (name_lens.rs) rejects exactly empty,
        // oversized, or control-bearing IDs; a plain space is a valid
        // visible-label character, so the invalid case uses a tab.
        prop_assert!(matches!(
            GroupCuration::sign("", digest_1, rank_a, &group_key),
            Err(NameLensError::Invalid(_))
        ));
        prop_assert!(matches!(
            GroupCuration::sign("bad\tgroup", digest_1, rank_a, &group_key),
            Err(NameLensError::Invalid(_))
        ));
        let oversized = "g".repeat(MAX_GROUP_ID_BYTES + 1);
        prop_assert!(matches!(
            GroupCuration::sign(oversized, digest_1, rank_a, &group_key),
            Err(NameLensError::Invalid(_))
        ));

        let cur_a = GroupCuration::sign(group_id.clone(), digest_1, rank_a, &group_key).unwrap();
        let cur_b = GroupCuration::sign(group_id.clone(), digest_1, rank_b, &group_key).unwrap();
        prop_assert!(cur_a.verify().is_ok());
        prop_assert_eq!(cur_a.group_id(), group_id.as_str());
        prop_assert_eq!(cur_a.declared_rank(), rank_a);
        prop_assert!(!cur_a.canonical_bytes().unwrap().is_empty());

        let policy = LensPolicy {
            version: 1,
            local_signers: BTreeSet::new(),
        };
        let lens = Lens::AuthorityGroup { group_id: group_id.clone() };

        // Unregistered group must return UnknownGroup.
        prop_assert_eq!(
            project(&[cand_1.clone(), cand_2.clone()], &LensEvidence::new(), &[cur_a.clone()], &[], &lens, &policy),
            Err(NameLensError::UnknownGroup)
        );

        let group = AuthorityGroup {
            group_id: group_id.clone(),
            group_key: group_key.verifying_key().to_bytes(),
        };

        // Registered group filters out uncurated cand_2 and takes max(rank_a, rank_b).
        let proj = project(
            &[cand_1.clone(), cand_2.clone()],
            &LensEvidence::new(),
            &[cur_a, cur_b],
            std::slice::from_ref(&group),
            &lens,
            &policy,
        )
        .unwrap();
        prop_assert_eq!(proj.entries.len(), 1);
        prop_assert_eq!(proj.entries[0].candidate_digest, digest_1);
        prop_assert_eq!(proj.entries[0].score, rank_a.max(rank_b));

        // Curation signed by wrong key for the selected group must fail closed.
        let forged = GroupCuration::sign(group_id, digest_1, rank_a, &wrong_key).unwrap();
        prop_assert_eq!(
            project(
                &[cand_1],
                &LensEvidence::new(),
                &[forged],
                std::slice::from_ref(&group),
                &lens,
                &policy,
            ),
            Err(NameLensError::CurationSignerMismatch)
        );
    }
}
