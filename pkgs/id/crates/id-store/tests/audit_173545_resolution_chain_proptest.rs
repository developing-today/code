//! Property-based audit tests for `id_store::resolution_chain` (run 173545).
//!
//! Audits `pkgs/id/crates/id-store/src/resolution_chain.rs` (Rank #7, seed `39218dd8a2`):
//! - `QuorumPolicy::new` zero rejection and `resolve_quorum` oversized `k` rejection
//! - `resolve_priority` lowest-index first-match and intra-upstream collision preservation
//! - `resolve_quorum` k-of-n reference-model equivalence, per-upstream deduplicated voting,
//!   and `(earliest_upstream_index, target_bytes)` deterministic tie-breaking
//! - Unauthorized signer filtering across both policies
//!
//! Refs #4405, #20785

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_store::name_candidates::{
    ComparisonProfile, NameCandidate, NameCandidateError, NameCandidateStore, NamePath,
};
use id_store::resolution_chain::{
    QuorumPolicy, UpstreamCandidates, resolve_priority, resolve_quorum,
};
use proptest::prelude::*;

fn make_candidate(name: &str, target: &[u8], source: &str, seed: u8) -> NameCandidate {
    let signer = SigningKey::from_bytes(&[seed; 32]);
    NameCandidate::sign(
        NamePath::new([name], ComparisonProfile::Exact).unwrap(),
        target.to_vec(),
        source,
        "worlds",
        1,
        &signer,
    )
    .unwrap()
}

fn verifying_bytes(seed: u8) -> [u8; 32] {
    SigningKey::from_bytes(&[seed; 32])
        .verifying_key()
        .to_bytes()
}

#[test]
fn quorum_policy_rejects_zero() {
    assert!(matches!(
        QuorumPolicy::new(0),
        Err(NameCandidateError::Invalid(_))
    ));
}

proptest! {
    #[test]
    fn resolve_quorum_rejects_required_above_upstream_count(
        upstream_count in 0usize..=5usize,
        extra in 1usize..=4usize,
    ) {
        let query = NamePath::new(["audit-name"], ComparisonProfile::Exact).unwrap();
        let stores: Vec<NameCandidateStore> = (0..upstream_count)
            .map(|_| NameCandidateStore::default())
            .collect();
        let empty_signers = BTreeSet::new();
        let labels: Vec<String> = (0..upstream_count).map(|i| format!("up-{i}")).collect();
        let upstreams: Vec<UpstreamCandidates<'_>> = (0..upstream_count)
            .map(|i| UpstreamCandidates {
                authority: &labels[i],
                store: &stores[i],
                authorized_signers: &empty_signers,
            })
            .collect();

        let policy = QuorumPolicy::new(upstream_count + extra).unwrap();
        prop_assert_eq!(policy.required(), upstream_count + extra);
        prop_assert!(matches!(
            resolve_quorum(&query, &upstreams, policy),
            Err(NameCandidateError::Invalid(_))
        ));
    }

    #[test]
    fn resolve_priority_returns_all_authorized_matches_from_lowest_index_upstream(
        // Each upstream has a list of (target_id, signer_seed, is_authorized)
        upstream_specs in prop::collection::vec(
            prop::collection::vec((0u8..4u8, 1u8..20u8, any::<bool>()), 0..5),
            1..=5,
        ),
    ) {
        let query = NamePath::new(["service"], ComparisonProfile::Exact).unwrap();
        let labels: Vec<String> = (0..upstream_specs.len()).map(|i| format!("auth-{i}")).collect();
        let mut stores = Vec::with_capacity(upstream_specs.len());
        let mut auth_sets = Vec::with_capacity(upstream_specs.len());

        for (u_idx, entries) in upstream_specs.iter().enumerate() {
            let mut store = NameCandidateStore::default();
            let mut signers = BTreeSet::new();
            for (c_idx, (target_id, seed, is_auth)) in entries.iter().enumerate() {
                let target = format!("tgt-{target_id}");
                let source = format!("src-{u_idx}-{c_idx}");
                let cand = make_candidate("service", target.as_bytes(), &source, *seed);
                let _ = store.insert(cand);
                if *is_auth {
                    signers.insert(verifying_bytes(*seed));
                }
            }
            stores.push(store);
            auth_sets.push(signers);
        }

        let upstreams: Vec<UpstreamCandidates<'_>> = (0..upstream_specs.len())
            .map(|i| UpstreamCandidates {
                authority: &labels[i],
                store: &stores[i],
                authorized_signers: &auth_sets[i],
            })
            .collect();

        let actual = resolve_priority(&query, &upstreams).unwrap();

        let expected = upstreams.iter().find_map(|u| {
            let mut matches = u.store.query(&query, u.authorized_signers).unwrap();
            if matches.is_empty() {
                None
            } else {
                matches.sort_by(|a, b| {
                    a.candidate_id()
                        .unwrap()
                        .digest()
                        .cmp(b.candidate_id().unwrap().digest())
                });
                Some((u.authority.to_owned(), matches))
            }
        });

        match (actual, expected) {
            (None, None) => {}
            (Some(got), Some((exp_auth, exp_cands))) => {
                prop_assert_eq!(got.authority, exp_auth);
                prop_assert_eq!(got.candidates, exp_cands);
            }
            (got, exp) => {
                prop_assert!(false, "mismatch: got={got:?}, expected={exp:?}");
            }
        }
    }

    #[test]
    fn resolve_quorum_matches_reference_model_and_counts_each_upstream_once(
        upstream_specs in prop::collection::vec(
            prop::collection::vec((0u8..3u8, 1u8..16u8, any::<bool>()), 0..4),
            1..=5,
        ),
        k_seed in 0usize..5usize,
    ) {
        let query = NamePath::new(["world"], ComparisonProfile::Exact).unwrap();
        let n = upstream_specs.len();
        let required = (k_seed % n) + 1;
        let policy = QuorumPolicy::new(required).unwrap();

        let labels: Vec<String> = (0..n).map(|i| format!("up-{i}")).collect();
        let mut stores = Vec::with_capacity(n);
        let mut auth_sets = Vec::with_capacity(n);

        for (u_idx, entries) in upstream_specs.iter().enumerate() {
            let mut store = NameCandidateStore::default();
            let mut signers = BTreeSet::new();
            for (c_idx, (target_id, seed, is_auth)) in entries.iter().enumerate() {
                let target = format!("tgt-{target_id}");
                let source = format!("src-{u_idx}-{c_idx}");
                let cand = make_candidate("world", target.as_bytes(), &source, *seed);
                let _ = store.insert(cand);
                if *is_auth {
                    signers.insert(verifying_bytes(*seed));
                }
            }
            stores.push(store);
            auth_sets.push(signers);
        }

        let upstreams: Vec<UpstreamCandidates<'_>> = (0..n)
            .map(|i| UpstreamCandidates {
                authority: &labels[i],
                store: &stores[i],
                authorized_signers: &auth_sets[i],
            })
            .collect();

        let actual = resolve_quorum(&query, &upstreams, policy).unwrap();

        // Reference k-of-n model.
        let mut by_target: BTreeMap<Vec<u8>, BTreeMap<usize, Vec<NameCandidate>>> = BTreeMap::new();
        for (u_idx, u) in upstreams.iter().enumerate() {
            for cand in u.store.query(&query, u.authorized_signers).unwrap() {
                by_target
                    .entry(cand.target().to_vec())
                    .or_default()
                    .entry(u_idx)
                    .or_default()
                    .push(cand);
            }
        }

        let expected = by_target
            .into_iter()
            .filter(|(_, by_u)| by_u.len() >= required)
            .min_by(|(lt, lm), (rt, rm)| {
                lm.keys()
                    .next()
                    .cmp(&rm.keys().next())
                    .then_with(|| lt.cmp(rt))
            });

        match (actual, expected) {
            (None, None) => {}
            (Some(got), Some((exp_target, exp_by_u))) => {
                prop_assert_eq!(got.target, exp_target);
                let exp_auths: Vec<String> = exp_by_u.keys().map(|&i| labels[i].clone()).collect();
                prop_assert_eq!(got.agreeing_authorities, exp_auths);
                let mut exp_cands = Vec::new();
                for (_, mut cands) in exp_by_u {
                    cands.sort_by(|a, b| {
                        a.candidate_id()
                            .unwrap()
                            .digest()
                            .cmp(b.candidate_id().unwrap().digest())
                    });
                    exp_cands.extend(cands);
                }
                prop_assert_eq!(got.candidates, exp_cands);
            }
            (got, exp) => {
                prop_assert!(false, "mismatch: got={got:?}, expected={exp:?}");
            }
        }
    }
}
