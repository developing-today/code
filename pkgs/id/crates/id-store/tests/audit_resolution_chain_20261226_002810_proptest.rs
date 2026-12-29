//! Property-based audit tests for `id_store::resolution_chain`.
//!
//! Validates `QuorumPolicy` bounds, `resolve_priority` first-match and
//! collision-preservation invariants, prefix stability against trailing
//! upstreams, `resolve_quorum` distinct-upstream counting (immune to duplicate
//! candidates from one upstream), deterministic `(earliest_upstream, target)`
//! tie-breaking, and `k = 1` agreement with priority selection.

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_store::name_candidates::{
    ComparisonProfile, NameCandidate, NameCandidateError, NameCandidateStore, NamePath,
};
use id_store::resolution_chain::{
    QuorumPolicy, UpstreamCandidates, resolve_priority, resolve_quorum,
};
use proptest::prelude::*;

fn make_candidate(
    name: &str,
    target: &[u8],
    source: &str,
    seed: u8,
) -> Result<NameCandidate, NameCandidateError> {
    let signer = SigningKey::from_bytes(&[seed; 32]);
    let path = NamePath::new([name], ComparisonProfile::Exact)?;
    NameCandidate::sign(path, target.to_vec(), source, "worlds", 1, &signer)
}

fn verifying_key_bytes(seed: u8) -> [u8; 32] {
    SigningKey::from_bytes(&[seed; 32])
        .verifying_key()
        .to_bytes()
}

proptest! {
    #[test]
    fn prop_quorum_policy_rejects_zero_and_oversized_requirements(
        required in 1usize..=64,
        upstream_count in 0usize..=6,
        extra in 1usize..=8,
    ) {
        prop_assert!(matches!(
            QuorumPolicy::new(0),
            Err(NameCandidateError::Invalid(_))
        ));

        let policy_res = QuorumPolicy::new(required);
        prop_assert!(policy_res.is_ok());
        if let Ok(policy) = policy_res {
            prop_assert_eq!(policy.required(), required);
        }

        let Ok(query) = NamePath::new(["chess"], ComparisonProfile::Exact) else {
            prop_assert!(false, "valid exact NamePath must construct");
            return Ok(());
        };
        let stores: Vec<NameCandidateStore> = (0..upstream_count)
            .map(|_| NameCandidateStore::default())
            .collect();
        let signers = BTreeSet::new();
        let labels: Vec<String> = (0..upstream_count)
            .map(|idx| format!("upstream-{idx}"))
            .collect();
        let upstreams: Vec<UpstreamCandidates<'_>> = stores
            .iter()
            .zip(&labels)
            .map(|(store, authority)| UpstreamCandidates {
                authority,
                store,
                authorized_signers: &signers,
            })
            .collect();

        let oversized = upstream_count.saturating_add(extra);
        if let Ok(oversized_policy) = QuorumPolicy::new(oversized) {
            prop_assert!(matches!(
                resolve_quorum(&query, &upstreams, oversized_policy),
                Err(NameCandidateError::Invalid(_))
            ));
        } else {
            prop_assert!(false, "positive oversized policy must construct");
        }
    }

    #[test]
    fn prop_priority_matches_first_authorized_upstream_and_preserves_collisions(
        specs in prop::collection::vec(
            prop::collection::vec((0u8..6, 1u8..=40, any::<bool>()), 0..=4),
            1..=5,
        ),
    ) {
        let Ok(query) = NamePath::new(["chess"], ComparisonProfile::Exact) else {
            prop_assert!(false, "valid exact NamePath must construct");
            return Ok(());
        };

        let mut stores = Vec::with_capacity(specs.len());
        let mut signer_sets = Vec::with_capacity(specs.len());
        let mut labels = Vec::with_capacity(specs.len());
        let mut expected_first: Option<(usize, usize)> = None;

        for (up_idx, entries) in specs.iter().enumerate() {
            let mut store = NameCandidateStore::default();
            let mut auth_signers = BTreeSet::new();
            let mut auth_count = 0usize;

            for (cand_idx, (target_tag, seed, is_auth)) in entries.iter().enumerate() {
                let target = format!("target-{target_tag}");
                let source = format!("src-{up_idx}-{cand_idx}");
                let Ok(cand) = make_candidate("chess", target.as_bytes(), &source, *seed) else {
                    prop_assert!(false, "candidate signing must succeed");
                    return Ok(());
                };
                prop_assert!(store.insert(cand).is_ok());
                if *is_auth {
                    auth_signers.insert(verifying_key_bytes(*seed));
                }
            }

            // Count how many inserted candidates are actually authorized by `auth_signers`
            // (a shared seed across two entries authorizes both).
            if let Ok(queried) = store.query(&query, &auth_signers) {
                auth_count = queried.len();
            } else {
                prop_assert!(false, "store query must succeed");
                return Ok(());
            }

            if expected_first.is_none() && auth_count > 0 {
                expected_first = Some((up_idx, auth_count));
            }
            stores.push(store);
            signer_sets.push(auth_signers);
            labels.push(format!("upstream-{up_idx}"));
        }

        let upstreams: Vec<UpstreamCandidates<'_>> = stores
            .iter()
            .zip(&signer_sets)
            .zip(&labels)
            .map(|((store, authorized_signers), authority)| UpstreamCandidates {
                authority,
                store,
                authorized_signers,
            })
            .collect();

        let res = resolve_priority(&query, &upstreams);
        prop_assert!(res.is_ok());
        if let Ok(actual) = res {
            match (expected_first, actual) {
                (None, None) => {}
                (Some((exp_idx, exp_count)), Some(matched)) => {
                    prop_assert_eq!(matched.authority, format!("upstream-{exp_idx}"));
                    prop_assert_eq!(matched.candidates.len(), exp_count);
                    // Candidates must be sorted by candidate_id digest.
                    let mut prev_digest: Option<Vec<u8>> = None;
                    for cand in &matched.candidates {
                        let Ok(cid) = cand.candidate_id() else {
                            prop_assert!(false, "candidate_id must succeed");
                            return Ok(());
                        };
                        let digest = cid.digest().to_vec();
                        if let Some(prev) = &prev_digest {
                            prop_assert!(prev <= &digest);
                        }
                        prev_digest = Some(digest);
                    }
                }
                _ => prop_assert!(false, "priority match presence disagreed with oracle"),
            }
        }
    }

    #[test]
    fn prop_priority_ignores_trailing_upstreams_after_first_match(
        prefix_seed in 1u8..=30,
        trailing_targets in prop::collection::vec(0u8..8, 1..=4),
    ) {
        let Ok(query) = NamePath::new(["chess"], ComparisonProfile::Exact) else {
            prop_assert!(false, "valid exact NamePath must construct");
            return Ok(());
        };

        let mut primary = NameCandidateStore::default();
        let Ok(c0) = make_candidate("chess", b"primary-target", "primary", prefix_seed) else {
            prop_assert!(false, "primary candidate must sign");
            return Ok(());
        };
        prop_assert!(primary.insert(c0).is_ok());
        let primary_signers = BTreeSet::from([verifying_key_bytes(prefix_seed)]);

        let mut stores = vec![primary];
        let mut signer_sets = vec![primary_signers];
        let mut labels = vec!["primary".to_owned()];

        for (step, tag) in (1u8..).zip(trailing_targets.iter()) {
            let seed = 40u8.saturating_add(step);
            let mut store = NameCandidateStore::default();
            let target = format!("trailing-{tag}");
            let Ok(cand) = make_candidate("chess", target.as_bytes(), "trailing", seed) else {
                prop_assert!(false, "trailing candidate must sign");
                return Ok(());
            };
            prop_assert!(store.insert(cand).is_ok());
            stores.push(store);
            signer_sets.push(BTreeSet::from([verifying_key_bytes(seed)]));
            labels.push(format!("trailing-{step}"));
        }

        let all_upstreams: Vec<UpstreamCandidates<'_>> = stores
            .iter()
            .zip(&signer_sets)
            .zip(&labels)
            .map(|((store, authorized_signers), authority)| UpstreamCandidates {
                authority,
                store,
                authorized_signers,
            })
            .collect();

        let prefix_only = resolve_priority(&query, &all_upstreams[..1]);
        let with_trailing = resolve_priority(&query, &all_upstreams);
        prop_assert_eq!(prefix_only, with_trailing);
    }

    #[test]
    fn prop_quorum_counts_distinct_upstreams_not_candidates_in_one_upstream(
        required in 2usize..=4,
        extra_upstreams in 0usize..=2,
        extra_dups in 0usize..=3,
    ) {
        let Ok(query) = NamePath::new(["chess"], ComparisonProfile::Exact) else {
            prop_assert!(false, "valid exact NamePath must construct");
            return Ok(());
        };
        let total_upstreams = required.saturating_add(extra_upstreams);
        let cand_count = required.saturating_add(extra_dups);

        let mut crowded = NameCandidateStore::default();
        let mut crowded_signers = BTreeSet::new();
        for (step, _) in (1u8..).zip(0..cand_count) {
            let source = format!("dup-{step}");
            let Ok(cand) = make_candidate("chess", b"shared-target", &source, step) else {
                prop_assert!(false, "candidate must sign");
                return Ok(());
            };
            prop_assert!(crowded.insert(cand).is_ok());
            crowded_signers.insert(verifying_key_bytes(step));
        }

        let mut stores = vec![crowded];
        let mut signer_sets = vec![crowded_signers];
        let mut labels = vec!["crowded-0".to_owned()];
        for idx in 1..total_upstreams {
            stores.push(NameCandidateStore::default());
            signer_sets.push(BTreeSet::new());
            labels.push(format!("empty-{idx}"));
        }

        let upstreams: Vec<UpstreamCandidates<'_>> = stores
            .iter()
            .zip(&signer_sets)
            .zip(&labels)
            .map(|((store, authorized_signers), authority)| UpstreamCandidates {
                authority,
                store,
                authorized_signers,
            })
            .collect();

        let Ok(policy) = QuorumPolicy::new(required) else {
            prop_assert!(false, "valid quorum policy must construct");
            return Ok(());
        };
        let res = resolve_quorum(&query, &upstreams, policy);
        prop_assert_eq!(res, Ok(None));
    }

    #[test]
    fn prop_quorum_matches_oracle_for_tiebreaks_and_agreeing_authorities(
        matrix in prop::collection::vec(prop::collection::vec(0u8..4, 0..=3), 2..=5),
        req_raw in 1usize..=3,
    ) {
        let Ok(query) = NamePath::new(["chess"], ComparisonProfile::Exact) else {
            prop_assert!(false, "valid exact NamePath must construct");
            return Ok(());
        };
        let required = req_raw.min(matrix.len());
        let Ok(policy) = QuorumPolicy::new(required) else {
            prop_assert!(false, "valid quorum policy must construct");
            return Ok(());
        };

        let mut stores = Vec::with_capacity(matrix.len());
        let mut signer_sets = Vec::with_capacity(matrix.len());
        let mut labels = Vec::with_capacity(matrix.len());
        // Oracle: target bytes -> BTreeMap<upstream_idx, candidate_count>
        let mut oracle_groups: BTreeMap<Vec<u8>, BTreeMap<usize, usize>> = BTreeMap::new();

        for (up_idx, targets) in matrix.iter().enumerate() {
            let mut store = NameCandidateStore::default();
            let mut signers = BTreeSet::new();
            for (cand_step, tag) in (1u8..).zip(targets.iter()) {
                let seed = 10u8.saturating_add(cand_step);
                let target_bytes = format!("t-{tag}").into_bytes();
                let source = format!("u{up_idx}-c{cand_step}");
                let Ok(cand) = make_candidate("chess", &target_bytes, &source, seed) else {
                    prop_assert!(false, "candidate must sign");
                    return Ok(());
                };
                prop_assert!(store.insert(cand).is_ok());
                signers.insert(verifying_key_bytes(seed));
                *oracle_groups
                    .entry(target_bytes)
                    .or_default()
                    .entry(up_idx)
                    .or_insert(0) += 1;
            }
            stores.push(store);
            signer_sets.push(signers);
            labels.push(format!("upstream-{up_idx}"));
        }

        let upstreams: Vec<UpstreamCandidates<'_>> = stores
            .iter()
            .zip(&signer_sets)
            .zip(&labels)
            .map(|((store, authorized_signers), authority)| UpstreamCandidates {
                authority,
                store,
                authorized_signers,
            })
            .collect();

        let expected = oracle_groups
            .into_iter()
            .filter(|(_, by_up)| by_up.len() >= required)
            .min_by(|(lt, lmap), (rt, rmap)| {
                lmap.keys()
                    .next()
                    .cmp(&rmap.keys().next())
                    .then_with(|| lt.cmp(rt))
            });

        let actual = resolve_quorum(&query, &upstreams, policy);
        prop_assert!(actual.is_ok());
        if let Ok(actual_opt) = actual {
            match (expected, actual_opt) {
                (None, None) => {}
                (Some((exp_target, exp_by_up)), Some(matched)) => {
                    prop_assert_eq!(matched.target, exp_target.clone());
                    let exp_auths: Vec<String> = exp_by_up
                        .keys()
                        .map(|idx| format!("upstream-{idx}"))
                        .collect();
                    let exp_total: usize = exp_by_up.values().sum();
                    prop_assert_eq!(matched.agreeing_authorities, exp_auths);
                    prop_assert_eq!(matched.candidates.len(), exp_total);
                    prop_assert!(matched.candidates.iter().all(|c| c.target() == exp_target.as_slice()));
                }
                _ => prop_assert!(false, "quorum presence disagreed with oracle"),
            }
        }
    }

    #[test]
    fn prop_quorum_k1_agrees_with_priority_on_single_target_upstreams(
        slots in prop::collection::vec(proptest::option::of(0u8..5), 1..=5),
    ) {
        let Ok(query) = NamePath::new(["chess"], ComparisonProfile::Exact) else {
            prop_assert!(false, "valid exact NamePath must construct");
            return Ok(());
        };
        let Ok(policy) = QuorumPolicy::new(1) else {
            prop_assert!(false, "k=1 policy must construct");
            return Ok(());
        };

        let mut stores = Vec::with_capacity(slots.len());
        let mut signer_sets = Vec::with_capacity(slots.len());
        let mut labels = Vec::with_capacity(slots.len());

        for (step, maybe_tag) in (1u8..).zip(slots.iter()) {
            let mut store = NameCandidateStore::default();
            let mut signers = BTreeSet::new();
            if let Some(tag) = maybe_tag {
                let target = format!("t-{tag}");
                let Ok(cand) = make_candidate("chess", target.as_bytes(), "solo", step) else {
                    prop_assert!(false, "candidate must sign");
                    return Ok(());
                };
                prop_assert!(store.insert(cand).is_ok());
                signers.insert(verifying_key_bytes(step));
            }
            stores.push(store);
            signer_sets.push(signers);
            labels.push(format!("upstream-{step}"));
        }

        let upstreams: Vec<UpstreamCandidates<'_>> = stores
            .iter()
            .zip(&signer_sets)
            .zip(&labels)
            .map(|((store, authorized_signers), authority)| UpstreamCandidates {
                authority,
                store,
                authorized_signers,
            })
            .collect();

        let prio = resolve_priority(&query, &upstreams);
        let quorum = resolve_quorum(&query, &upstreams, policy);
        prop_assert!(prio.is_ok() && quorum.is_ok());
        if let (Ok(p_opt), Ok(q_opt)) = (prio, quorum) {
            match (p_opt, q_opt) {
                (None, None) => {}
                (Some(p), Some(q)) => {
                    prop_assert_eq!(p.candidates.len(), 1);
                    if let Some(first_cand) = p.candidates.first() {
                        prop_assert_eq!(q.target, first_cand.target().to_vec());
                    }
                    prop_assert_eq!(
                        q.agreeing_authorities.first().map(String::as_str),
                        Some(p.authority.as_str())
                    );
                }
                _ => prop_assert!(false, "k=1 quorum must match priority presence"),
            }
        }
    }
}
