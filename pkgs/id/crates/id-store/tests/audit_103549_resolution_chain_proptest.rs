#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit suite for `id_store::resolution_chain`
//! (`pkgs/id/crates/id-store/src/resolution_chain.rs`).
//!
//! Run telemetry: model=Gemini (generic runtime), UTC=2026-12-26T10:35:49Z,
//! local=2026-12-26T04:35:49-06:00.

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_store::name_candidates::{
    ComparisonProfile, NameCandidate, NameCandidateError, NameCandidateStore, NamePath,
};
use id_store::resolution_chain::{
    QuorumPolicy, UpstreamCandidates, resolve_priority, resolve_quorum,
};
use proptest::prelude::*;

fn signed_candidate(name: &str, target: &[u8], source: &str, seed: u8) -> NameCandidate {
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

fn pubkey_bytes(seed: u8) -> [u8; 32] {
    SigningKey::from_bytes(&[seed; 32])
        .verifying_key()
        .to_bytes()
}

fn arb_target() -> impl Strategy<Value = Vec<u8>> {
    prop_oneof![
        Just(b"target-alpha".to_vec()),
        Just(b"target-beta".to_vec()),
        Just(b"target-gamma".to_vec()),
        Just(b"target-delta".to_vec()),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_quorum_policy_rejects_zero_and_oversized_k(
        n in 0usize..=4,
        extra in 1usize..=4,
    ) {
        prop_assert!(matches!(
            QuorumPolicy::new(0),
            Err(NameCandidateError::Invalid(_))
        ));

        let k = n + extra;
        let policy = QuorumPolicy::new(k).unwrap();
        prop_assert_eq!(policy.required(), k);

        let query = NamePath::new(["chess"], ComparisonProfile::Exact).unwrap();
        let stores: Vec<NameCandidateStore> = (0..n).map(|_| NameCandidateStore::default()).collect();
        let signers = BTreeSet::new();
        let labels: Vec<String> = (0..n).map(|i| format!("up-{i}")).collect();
        let upstreams: Vec<UpstreamCandidates<'_>> = (0..n)
            .map(|i| UpstreamCandidates {
                authority: labels[i].as_str(),
                store: &stores[i],
                authorized_signers: &signers,
            })
            .collect();

        prop_assert!(matches!(
            resolve_quorum(&query, &upstreams, policy),
            Err(NameCandidateError::Invalid(_))
        ));
    }

    #[test]
    fn prop_priority_matches_lowest_nonempty_upstream_oracle(
        entries in prop::collection::vec(
            prop::collection::vec((arb_target(), 1u8..=8u8, any::<bool>()), 0..=4),
            1..=4,
        )
    ) {
        let query = NamePath::new(["arena"], ComparisonProfile::Exact).unwrap();
        let mut stores = Vec::with_capacity(entries.len());
        let mut auth_sets = Vec::with_capacity(entries.len());
        let mut labels = Vec::with_capacity(entries.len());

        for (idx, specs) in entries.iter().enumerate() {
            let mut store = NameCandidateStore::default();
            let mut signers = BTreeSet::new();
            let label = format!("upstream-{idx}");
            for (target, seed, is_auth) in specs {
                let cand = signed_candidate("arena", target, &label, *seed);
                let _ = store.insert(cand);
                if *is_auth {
                    signers.insert(pubkey_bytes(*seed));
                }
            }
            stores.push(store);
            auth_sets.push(signers);
            labels.push(label);
        }

        let upstreams: Vec<UpstreamCandidates<'_>> = (0..entries.len())
            .map(|i| UpstreamCandidates {
                authority: labels[i].as_str(),
                store: &stores[i],
                authorized_signers: &auth_sets[i],
            })
            .collect();

        let actual = resolve_priority(&query, &upstreams).unwrap();

        // Reference oracle: lowest index whose store.query returns non-empty.
        let mut expected_idx = None;
        let mut expected_cands = Vec::new();
        for i in 0..entries.len() {
            let mut found = stores[i].query(&query, &auth_sets[i]).unwrap();
            if !found.is_empty() {
                found.sort_by(|l, r| {
                    l.candidate_id()
                        .unwrap()
                        .digest()
                        .cmp(r.candidate_id().unwrap().digest())
                });
                expected_idx = Some(i);
                expected_cands = found;
                break;
            }
        }

        match (actual, expected_idx) {
            (None, None) => {}
            (Some(matched), Some(idx)) => {
                prop_assert_eq!(matched.authority, labels[idx].clone());
                prop_assert_eq!(matched.candidates, expected_cands);
            }
            (a, e) => prop_assert!(false, "priority mismatch: actual={a:?}, expected_idx={e:?}"),
        }
    }

    #[test]
    fn prop_quorum_counts_distinct_upstreams_and_tiebreaks_deterministically(
        entries in prop::collection::vec(
            prop::collection::vec((arb_target(), 1u8..=6u8), 0..=4),
            2..=4,
        ),
        k_offset in 0usize..4,
    ) {
        let n = entries.len();
        let required = (k_offset % n) + 1;
        let policy = QuorumPolicy::new(required).unwrap();
        let query = NamePath::new(["lobby"], ComparisonProfile::Exact).unwrap();

        let mut stores = Vec::with_capacity(n);
        let mut auth_sets = Vec::with_capacity(n);
        let mut labels = Vec::with_capacity(n);

        for (idx, specs) in entries.iter().enumerate() {
            let mut store = NameCandidateStore::default();
            let mut signers = BTreeSet::new();
            let label = format!("auth-{idx}");
            for (target, seed) in specs {
                let cand = signed_candidate("lobby", target, &label, *seed);
                let _ = store.insert(cand);
                signers.insert(pubkey_bytes(*seed));
            }
            stores.push(store);
            auth_sets.push(signers);
            labels.push(label);
        }

        let upstreams: Vec<UpstreamCandidates<'_>> = (0..n)
            .map(|i| UpstreamCandidates {
                authority: labels[i].as_str(),
                store: &stores[i],
                authorized_signers: &auth_sets[i],
            })
            .collect();

        let actual = resolve_quorum(&query, &upstreams, policy).unwrap();

        // Oracle: group authorized candidates by target -> distinct upstream indices.
        let mut by_target: BTreeMap<Vec<u8>, BTreeSet<usize>> = BTreeMap::new();
        for i in 0..n {
            for cand in stores[i].query(&query, &auth_sets[i]).unwrap() {
                by_target
                    .entry(cand.target().to_vec())
                    .or_default()
                    .insert(i);
            }
        }
        let oracle = by_target
            .into_iter()
            .filter(|(_, idxs)| idxs.len() >= required)
            .min_by(|(lt, li), (rt, ri)| {
                li.iter()
                    .next()
                    .cmp(&ri.iter().next())
                    .then_with(|| lt.cmp(rt))
            });

        match (actual, oracle) {
            (None, None) => {}
            (Some(matched), Some((expected_target, expected_idxs))) => {
                prop_assert_eq!(matched.target.clone(), expected_target);
                let expected_auths: Vec<String> = expected_idxs
                    .iter()
                    .map(|&i| labels[i].clone())
                    .collect();
                prop_assert_eq!(matched.agreeing_authorities, expected_auths);
                prop_assert!(matched.candidates.len() >= required);
                for c in &matched.candidates {
                    prop_assert_eq!(c.target(), matched.target.as_slice());
                }
            }
            (a, o) => prop_assert!(false, "quorum mismatch: actual={a:?}, oracle={o:?}"),
        }
    }

    #[test]
    fn prop_single_upstream_multiple_signers_cannot_satisfy_quorum_two(
        target in arb_target(),
        seeds in prop::collection::btree_set(1u8..=16u8, 2..=5),
    ) {
        let query = NamePath::new(["solo"], ComparisonProfile::Exact).unwrap();
        let mut store0 = NameCandidateStore::default();
        let mut signers0 = BTreeSet::new();
        for seed in seeds {
            let _ = store0.insert(signed_candidate("solo", &target, "u0", seed));
            signers0.insert(pubkey_bytes(seed));
        }
        let empty = NameCandidateStore::default();
        let no_signers = BTreeSet::new();

        let upstreams = [
            UpstreamCandidates {
                authority: "u0",
                store: &store0,
                authorized_signers: &signers0,
            },
            UpstreamCandidates {
                authority: "u1",
                store: &empty,
                authorized_signers: &no_signers,
            },
        ];

        // Priority succeeds with u0, but 2-of-2 quorum must return None.
        let prio = resolve_priority(&query, &upstreams).unwrap();
        prop_assert!(prio.is_some());
        let quorum = resolve_quorum(&query, &upstreams, QuorumPolicy::new(2).unwrap()).unwrap();
        prop_assert_eq!(quorum, None);
    }
}
