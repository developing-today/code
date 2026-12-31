//! Property-based audit tests for `id_store::resolution_chain` priority and quorum policies.
//!
//! Producer batch: `id-store-audit-resolution-chain-20261231-193543-v1`
//! Model: `Gemini` (runtime exposes only the generic name `Gemini`)
//! Timestamp: `2026-12-31T19:35:43Z` (`2026-12-31T13:35:43-06:00`)

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_store::name_candidates::{ComparisonProfile, NameCandidate, NameCandidateStore, NamePath};
use id_store::resolution_chain::{
    QuorumPolicy, UpstreamCandidates, resolve_priority, resolve_quorum,
};
use proptest::prelude::*;

fn make_path(name: &str) -> Result<NamePath, TestCaseError> {
    NamePath::new([name], ComparisonProfile::Exact)
        .map_err(|err| TestCaseError::fail(format!("NamePath::new failed: {err}")))
}

fn make_candidate(
    name: &str,
    target: &[u8],
    source: &str,
    seed: u8,
) -> Result<NameCandidate, TestCaseError> {
    let signer = SigningKey::from_bytes(&[seed; 32]);
    let path = make_path(name)?;
    NameCandidate::sign(path, target.to_vec(), source, "worlds", 1, &signer)
        .map_err(|err| TestCaseError::fail(format!("NameCandidate::sign failed: {err}")))
}

fn pubkey_for(seed: u8) -> [u8; 32] {
    SigningKey::from_bytes(&[seed; 32])
        .verifying_key()
        .to_bytes()
}

fn target_bytes_for(tag: u8) -> &'static [u8] {
    match tag % 3 {
        0 => b"target-alpha",
        1 => b"target-beta",
        _ => b"target-gamma",
    }
}

fn assert_sorted_by_candidate_id(candidates: &[NameCandidate]) -> Result<(), TestCaseError> {
    let mut prev: Option<Vec<u8>> = None;
    for item in candidates {
        let digest = item
            .candidate_id()
            .map_err(|err| TestCaseError::fail(format!("candidate_id failed: {err}")))?
            .digest()
            .to_vec();
        if let Some(prev_digest) = prev {
            prop_assert!(prev_digest <= digest);
        }
        prev = Some(digest);
    }
    Ok(())
}

proptest! {
    #[test]
    fn prop_quorum_multi_target_tie_break_matches_reference_model(
        upstream_specs in prop::collection::vec(
            prop::collection::vec((0u8..3u8, 1u8..=40u8), 0..=3),
            1..=5,
        ),
        required_offset in 0usize..5usize,
    ) {
        let query = make_path("arena")?;
        let n = upstream_specs.len();
        let required = (required_offset % n) + 1;
        let policy = QuorumPolicy::new(required)
            .map_err(|err| TestCaseError::fail(format!("QuorumPolicy::new failed: {err}")))?;
        prop_assert_eq!(policy.required(), required);

        let mut stores = Vec::with_capacity(n);
        let mut signer_sets = Vec::with_capacity(n);
        let mut authorities = Vec::with_capacity(n);

        // Reference model: target -> ordered set of upstream indices asserting it.
        let mut ref_groups: BTreeMap<Vec<u8>, BTreeSet<usize>> = BTreeMap::new();

        for (idx, entries) in upstream_specs.iter().enumerate() {
            let mut store = NameCandidateStore::default();
            let mut signers = BTreeSet::new();
            for (entry_idx, (target_tag, raw_seed)) in entries.iter().enumerate() {
                let seed_base = u8::try_from(idx.saturating_mul(10).saturating_add(entry_idx))
                    .unwrap_or(200);
                let seed = raw_seed.wrapping_add(seed_base).max(1);
                let target = target_bytes_for(*target_tag);
                let cand = make_candidate("arena", target, "guild", seed)?;
                store
                    .insert(cand)
                    .map_err(|err| TestCaseError::fail(format!("store.insert failed: {err}")))?;
                signers.insert(pubkey_for(seed));
                ref_groups.entry(target.to_vec()).or_default().insert(idx);
            }
            stores.push(store);
            signer_sets.push(signers);
            authorities.push(format!("upstream-{idx}"));
        }

        let upstreams: Vec<UpstreamCandidates<'_>> = stores
            .iter()
            .zip(&signer_sets)
            .zip(&authorities)
            .map(|((store, authorized_signers), authority)| UpstreamCandidates {
                authority: authority.as_str(),
                store,
                authorized_signers,
            })
            .collect();

        let actual = resolve_quorum(&query, &upstreams, policy)
            .map_err(|err| TestCaseError::fail(format!("resolve_quorum failed: {err}")))?;

        let expected = ref_groups
            .into_iter()
            .filter(|(_, indices)| indices.len() >= required)
            .min_by(|(lt, li), (rt, ri)| {
                li.iter()
                    .next()
                    .cmp(&ri.iter().next())
                    .then_with(|| lt.cmp(rt))
            });

        match (actual, expected) {
            (None, None) => {}
            (Some(matched), Some((exp_target, exp_indices))) => {
                prop_assert_eq!(&matched.target, &exp_target);
                let exp_authorities: Vec<String> = exp_indices
                    .iter()
                    .map(|idx| format!("upstream-{idx}"))
                    .collect();
                prop_assert_eq!(&matched.agreeing_authorities, &exp_authorities);
                prop_assert!(
                    matched
                        .candidates
                        .iter()
                        .all(|item| item.target() == exp_target.as_slice())
                );
                prop_assert!(matched.candidates.len() >= exp_indices.len());
            }
            (got, exp) => {
                return Err(TestCaseError::fail(format!(
                    "quorum mismatch: got {got:?}, expected {exp:?}"
                )));
            }
        }
    }

    #[test]
    fn prop_quorum_policy_bounds_and_oversized_required_rejected(
        upstream_count in 0usize..=6usize,
        extra in 1usize..=16usize,
    ) {
        prop_assert!(QuorumPolicy::new(0).is_err());

        let query = make_path("chess")?;
        let stores: Vec<NameCandidateStore> =
            (0..upstream_count).map(|_| NameCandidateStore::default()).collect();
        let signers: Vec<BTreeSet<[u8; 32]>> =
            (0..upstream_count).map(|_| BTreeSet::new()).collect();
        let authorities: Vec<String> =
            (0..upstream_count).map(|idx| format!("u-{idx}")).collect();
        let upstreams: Vec<UpstreamCandidates<'_>> = stores
            .iter()
            .zip(&signers)
            .zip(&authorities)
            .map(|((store, authorized_signers), authority)| UpstreamCandidates {
                authority: authority.as_str(),
                store,
                authorized_signers,
            })
            .collect();

        let oversized = upstream_count.saturating_add(extra);
        let policy = QuorumPolicy::new(oversized)
            .map_err(|err| TestCaseError::fail(format!("QuorumPolicy::new failed: {err}")))?;
        prop_assert_eq!(policy.required(), oversized);
        prop_assert!(resolve_quorum(&query, &upstreams, policy).is_err());
    }

    #[test]
    fn prop_priority_filters_unauthorized_and_orders_collisions_by_candidate_id(
        flags in prop::collection::vec((any::<bool>(), 1usize..=3usize), 1..=5),
    ) {
        let query = make_path("hub")?;
        let mut stores = Vec::with_capacity(flags.len());
        let mut signer_sets = Vec::with_capacity(flags.len());
        let mut authorities = Vec::with_capacity(flags.len());

        let mut expected_winner: Option<(usize, usize)> = None;

        for (idx, (has_authorized, auth_count)) in flags.iter().enumerate() {
            let mut store = NameCandidateStore::default();
            let mut signers = BTreeSet::new();

            // Always insert one unauthorized candidate to verify filtering.
            let unauth_seed = u8::try_from(200usize.saturating_add(idx)).unwrap_or(250);
            store
                .insert(make_candidate("hub", b"unauthorized-target", "untrusted", unauth_seed)?)
                .map_err(|err| TestCaseError::fail(format!("insert unauth failed: {err}")))?;

            if *has_authorized {
                let mut distinct_auth_seeds = BTreeSet::new();
                for k in 0..*auth_count {
                    let seed = u8::try_from(idx.saturating_mul(10).saturating_add(k).saturating_add(1))
                        .unwrap_or(199);
                    let target = format!("auth-target-{idx}-{k}");
                    store
                        .insert(make_candidate("hub", target.as_bytes(), "trusted", seed)?)
                        .map_err(|err| TestCaseError::fail(format!("insert auth failed: {err}")))?;
                    signers.insert(pubkey_for(seed));
                    distinct_auth_seeds.insert(seed);
                }
                if expected_winner.is_none() {
                    expected_winner = Some((idx, distinct_auth_seeds.len()));
                }
            }

            stores.push(store);
            signer_sets.push(signers);
            authorities.push(format!("prio-{idx}"));
        }

        let upstreams: Vec<UpstreamCandidates<'_>> = stores
            .iter()
            .zip(&signer_sets)
            .zip(&authorities)
            .map(|((store, authorized_signers), authority)| UpstreamCandidates {
                authority: authority.as_str(),
                store,
                authorized_signers,
            })
            .collect();

        let first_run = resolve_priority(&query, &upstreams)
            .map_err(|err| TestCaseError::fail(format!("resolve_priority failed: {err}")))?;
        let second_run = resolve_priority(&query, &upstreams)
            .map_err(|err| TestCaseError::fail(format!("second resolve_priority failed: {err}")))?;
        prop_assert_eq!(&first_run, &second_run);

        match (first_run, expected_winner) {
            (None, None) => {}
            (Some(matched), Some((win_idx, exp_len))) => {
                prop_assert_eq!(matched.authority, format!("prio-{win_idx}"));
                prop_assert_eq!(matched.candidates.len(), exp_len);
                prop_assert!(
                    matched
                        .candidates
                        .iter()
                        .all(|item| item.target() != b"unauthorized-target")
                );
                assert_sorted_by_candidate_id(&matched.candidates)?;
            }
            (got, exp) => {
                return Err(TestCaseError::fail(format!(
                    "priority mismatch: got {got:?}, expected {exp:?}"
                )));
            }
        }
    }

    #[test]
    fn prop_quorum_never_counts_duplicate_candidates_in_one_upstream_or_unauthorized_peers(
        dup_count in 2usize..=5usize,
        unauth_peers in 1usize..=4usize,
    ) {
        let query = make_path("vault")?;
        let mut primary = NameCandidateStore::default();
        let mut primary_signers = BTreeSet::new();

        for i in 0..dup_count {
            let seed = u8::try_from(i.saturating_add(1)).unwrap_or(10);
            primary
                .insert(make_candidate("vault", b"target-shared", "primary", seed)?)
                .map_err(|err| TestCaseError::fail(format!("insert primary failed: {err}")))?;
            primary_signers.insert(pubkey_for(seed));
        }

        let mut peer_stores = Vec::with_capacity(unauth_peers);
        let mut peer_signers = Vec::with_capacity(unauth_peers);
        let mut peer_labels = Vec::with_capacity(unauth_peers);
        for p in 0..unauth_peers {
            let mut s = NameCandidateStore::default();
            let seed = u8::try_from(100usize.saturating_add(p)).unwrap_or(150);
            s.insert(make_candidate("vault", b"target-shared", "peer", seed)?)
                .map_err(|err| TestCaseError::fail(format!("insert peer failed: {err}")))?;
            peer_stores.push(s);
            // Empty authorized_signers => peer's assertion is unauthorized.
            peer_signers.push(BTreeSet::new());
            peer_labels.push(format!("peer-{p}"));
        }

        let mut upstreams = Vec::with_capacity(unauth_peers.saturating_add(1));
        upstreams.push(UpstreamCandidates {
            authority: "primary",
            store: &primary,
            authorized_signers: &primary_signers,
        });
        for ((store, authorized_signers), label) in
            peer_stores.iter().zip(&peer_signers).zip(&peer_labels)
        {
            upstreams.push(UpstreamCandidates {
                authority: label.as_str(),
                store,
                authorized_signers,
            });
        }

        // k = 2 must NOT be reached because only 1 distinct upstream is authorized.
        let k2 = QuorumPolicy::new(2)
            .map_err(|err| TestCaseError::fail(format!("QuorumPolicy::new(2) failed: {err}")))?;
        let res_k2 = resolve_quorum(&query, &upstreams, k2)
            .map_err(|err| TestCaseError::fail(format!("resolve_quorum(2) failed: {err}")))?;
        prop_assert_eq!(res_k2, None);

        // k = 1 MUST succeed with primary and retain all `dup_count` candidates.
        let k1 = QuorumPolicy::new(1)
            .map_err(|err| TestCaseError::fail(format!("QuorumPolicy::new(1) failed: {err}")))?;
        let res_k1 = resolve_quorum(&query, &upstreams, k1)
            .map_err(|err| TestCaseError::fail(format!("resolve_quorum(1) failed: {err}")))?;
        let Some(matched) = res_k1 else {
            return Err(TestCaseError::fail("expected quorum match for k=1"));
        };
        prop_assert_eq!(matched.target, b"target-shared".to_vec());
        prop_assert_eq!(matched.agreeing_authorities, vec!["primary".to_owned()]);
        prop_assert_eq!(matched.candidates.len(), dup_count);
        assert_sorted_by_candidate_id(&matched.candidates)?;
    }
}
