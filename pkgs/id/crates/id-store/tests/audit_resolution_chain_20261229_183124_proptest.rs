//! Property-based audit tests for `id_store::resolution_chain`.
//!
//! Validates `QuorumPolicy` bounds, `resolve_priority` first-match and
//! collision-preservation invariants, `resolve_quorum` distinct-upstream
//! counting and deterministic `(earliest_upstream_index, target_bytes)`
//! tie-breaking, monotonicity across quorum thresholds, `k = 1` consistency
//! with `resolve_priority`, `ComparisonProfile` isolation, and duplicate
//! authority-label indexing semantics.
//!
//! ABI boundary note (Refs #20792, Refs #20785): This host-side property test
//! suite executes strictly above the Roc guest ABI boundaries documented in
//! `pkgs/id/examples/roc-world/ABI.md` (`pkgs/id/examples/roc-world/platform.roc`),
//! `pkgs/id/examples/roc-web-wasm/ABI.md` (`pkgs/id/examples/roc-web-wasm/platform.roc`),
//! and `pkgs/id/examples/roc-stdio/platform.roc`; it defines no `extern "C"`,
//! `roc_fx_*`, or `#[no_mangle]` FFI exports.

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_store::name_candidates::{
    ComparisonProfile, NameCandidate, NameCandidateError, NameCandidateStore, NamePath,
};
use id_store::resolution_chain::{
    QuorumPolicy, UpstreamCandidates, resolve_priority, resolve_quorum,
};
use proptest::prelude::*;

fn verifying_key_bytes(seed: u8) -> [u8; 32] {
    SigningKey::from_bytes(&[seed; 32])
        .verifying_key()
        .to_bytes()
}

fn map_err(err: NameCandidateError) -> TestCaseError {
    TestCaseError::fail(format!("unexpected NameCandidateError: {err:?}"))
}

fn make_candidate(
    components: &[&str],
    profile: ComparisonProfile,
    target: &[u8],
    source: &str,
    freshness: u64,
    seed: u8,
) -> Result<NameCandidate, NameCandidateError> {
    let signer = SigningKey::from_bytes(&[seed; 32]);
    let path = NamePath::new(components.iter().copied(), profile)?;
    NameCandidate::sign(path, target.to_vec(), source, "worlds", freshness, &signer)
}

#[derive(Clone, Debug)]
struct CandidateSpec {
    target: Vec<u8>,
    source: &'static str,
    freshness: u64,
    seed: u8,
    authorized: bool,
}

fn candidate_spec_strategy() -> impl Strategy<Value = CandidateSpec> {
    (
        prop_oneof![
            Just(b"target-alpha".to_vec()),
            Just(b"target-beta".to_vec()),
            Just(b"target-gamma".to_vec()),
            Just(b"target-delta".to_vec()),
        ],
        prop_oneof![Just("friends"), Just("guild"), Just("public")],
        1u64..=8,
        1u8..=12,
        any::<bool>(),
    )
        .prop_map(
            |(target, source, freshness, seed, authorized)| CandidateSpec {
                target,
                source,
                freshness,
                seed,
                authorized,
            },
        )
}

fn build_upstreams(
    specs_by_upstream: &[Vec<CandidateSpec>],
    query_components: &[&str],
    profile: ComparisonProfile,
) -> Result<
    (
        Vec<NameCandidateStore>,
        Vec<BTreeSet<[u8; 32]>>,
        Vec<String>,
    ),
    NameCandidateError,
> {
    let mut stores = Vec::with_capacity(specs_by_upstream.len());
    let mut signer_sets = Vec::with_capacity(specs_by_upstream.len());
    let mut authorities = Vec::with_capacity(specs_by_upstream.len());

    for (idx, specs) in specs_by_upstream.iter().enumerate() {
        let mut store = NameCandidateStore::default();
        let mut signers = BTreeSet::new();
        for spec in specs {
            let candidate = make_candidate(
                query_components,
                profile,
                &spec.target,
                spec.source,
                spec.freshness,
                spec.seed,
            )?;
            store.insert(candidate)?;
            if spec.authorized {
                signers.insert(verifying_key_bytes(spec.seed));
            }
        }
        stores.push(store);
        signer_sets.push(signers);
        authorities.push(format!("upstream-{idx}"));
    }

    Ok((stores, signer_sets, authorities))
}

fn candidate_order_key(candidate: &NameCandidate) -> Result<Vec<u8>, NameCandidateError> {
    Ok(candidate.candidate_id()?.digest().to_vec())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn quorum_policy_rejects_zero_and_oversized_thresholds(
        required in 1usize..=16,
        upstream_count in 0usize..=8,
    ) {
        prop_assert!(matches!(
            QuorumPolicy::new(0),
            Err(NameCandidateError::Invalid(_))
        ));

        let policy = QuorumPolicy::new(required).map_err(map_err)?;
        prop_assert_eq!(policy.required(), required);

        let query = NamePath::new(["chess"], ComparisonProfile::Exact).map_err(map_err)?;
        let stores = vec![NameCandidateStore::default(); upstream_count];
        let signers = vec![BTreeSet::new(); upstream_count];
        let authorities = (0..upstream_count)
            .map(|idx| format!("auth-{idx}"))
            .collect::<Vec<_>>();
        let upstreams = stores
            .iter()
            .zip(&signers)
            .zip(&authorities)
            .map(|((store, authorized_signers), authority)| UpstreamCandidates {
                authority,
                store,
                authorized_signers,
            })
            .collect::<Vec<_>>();

        let result = resolve_quorum(&query, &upstreams, policy);
        if required > upstream_count {
            prop_assert!(matches!(result, Err(NameCandidateError::Invalid(_))));
        } else {
            prop_assert_eq!(result.map_err(map_err)?, None);
        }
    }

    #[test]
    fn priority_selects_first_authorized_upstream_and_sorts_collisions(
        specs_by_upstream in proptest::collection::vec(
            proptest::collection::vec(candidate_spec_strategy(), 0..=5),
            0..=6,
        ),
    ) {
        let query = NamePath::new(["apps", "chess"], ComparisonProfile::Exact).map_err(map_err)?;
        let (stores, signer_sets, authorities) =
            build_upstreams(&specs_by_upstream, &["apps", "chess"], ComparisonProfile::Exact)
                .map_err(map_err)?;
        let upstreams = stores
            .iter()
            .zip(&signer_sets)
            .zip(&authorities)
            .map(|((store, authorized_signers), authority)| UpstreamCandidates {
                authority,
                store,
                authorized_signers,
            })
            .collect::<Vec<_>>();

        let actual = resolve_priority(&query, &upstreams).map_err(map_err)?;

        let mut expected_idx = None;
        let mut expected_candidates = Vec::new();
        for (idx, (store, signers)) in stores.iter().zip(&signer_sets).enumerate() {
            let mut matched = store.query(&query, signers).map_err(map_err)?;
            if !matched.is_empty() {
                matched.sort_by(|left, right| {
                    let left_key = candidate_order_key(left).ok();
                    let right_key = candidate_order_key(right).ok();
                    left_key.cmp(&right_key)
                });
                expected_idx = Some(idx);
                expected_candidates = matched;
                break;
            }
        }

        match (actual, expected_idx) {
            (None, None) => {}
            (Some(found), Some(idx)) => {
                prop_assert_eq!(&found.authority, &authorities[idx]);
                prop_assert_eq!(&found.candidates, &expected_candidates);
                let keys = found
                    .candidates
                    .iter()
                    .map(candidate_order_key)
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(map_err)?;
                for pair in keys.windows(2) {
                    prop_assert!(pair[0] <= pair[1]);
                }
            }
            (actual_val, expected_val) => {
                return Err(TestCaseError::fail(format!(
                    "priority mismatch: actual={actual_val:?}, expected_idx={expected_val:?}"
                )));
            }
        }
    }

    #[test]
    fn quorum_matches_reference_oracle_for_distinct_upstreams_and_tie_breaks(
        specs_by_upstream in proptest::collection::vec(
            proptest::collection::vec(candidate_spec_strategy(), 0..=5),
            1..=6,
        ),
        required_raw in 1usize..=6,
    ) {
        let required = required_raw.min(specs_by_upstream.len());
        let policy = QuorumPolicy::new(required).map_err(map_err)?;
        let query = NamePath::new(["chess"], ComparisonProfile::Exact).map_err(map_err)?;
        let (stores, signer_sets, authorities) =
            build_upstreams(&specs_by_upstream, &["chess"], ComparisonProfile::Exact)
                .map_err(map_err)?;
        let upstreams = stores
            .iter()
            .zip(&signer_sets)
            .zip(&authorities)
            .map(|((store, authorized_signers), authority)| UpstreamCandidates {
                authority,
                store,
                authorized_signers,
            })
            .collect::<Vec<_>>();

        let actual = resolve_quorum(&query, &upstreams, policy).map_err(map_err)?;

        let mut grouped: BTreeMap<Vec<u8>, BTreeMap<usize, Vec<NameCandidate>>> = BTreeMap::new();
        for (idx, (store, signers)) in stores.iter().zip(&signer_sets).enumerate() {
            for candidate in store.query(&query, signers).map_err(map_err)? {
                grouped
                    .entry(candidate.target().to_vec())
                    .or_default()
                    .entry(idx)
                    .or_default()
                    .push(candidate);
            }
        }

        let oracle_winner = grouped
            .into_iter()
            .filter(|(_, by_upstream)| by_upstream.len() >= required)
            .min_by(|(left_target, left_map), (right_target, right_map)| {
                left_map
                    .keys()
                    .next()
                    .cmp(&right_map.keys().next())
                    .then_with(|| left_target.cmp(right_target))
            });

        match (actual, oracle_winner) {
            (None, None) => {}
            (Some(found), Some((target, by_upstream))) => {
                let mut expected_authorities = Vec::with_capacity(by_upstream.len());
                let mut expected_candidates = Vec::new();
                for (idx, mut list) in by_upstream {
                    expected_authorities.push(authorities[idx].clone());
                    list.sort_by(|left, right| {
                        let left_key = candidate_order_key(left).ok();
                        let right_key = candidate_order_key(right).ok();
                        left_key.cmp(&right_key)
                    });
                    expected_candidates.extend(list);
                }
                prop_assert_eq!(found.target, target);
                prop_assert_eq!(found.agreeing_authorities, expected_authorities);
                prop_assert_eq!(&found.candidates, &expected_candidates);
            }
            (actual_val, expected_val) => {
                return Err(TestCaseError::fail(format!(
                    "quorum mismatch: actual={actual_val:?}, expected={expected_val:?}"
                )));
            }
        }
    }

    #[test]
    fn quorum_is_monotone_in_k_and_k1_aligns_with_priority_first_authority(
        specs_by_upstream in proptest::collection::vec(
            proptest::collection::vec(candidate_spec_strategy(), 0..=4),
            1..=5,
        ),
    ) {
        let query = NamePath::new(["chess"], ComparisonProfile::Exact).map_err(map_err)?;
        let (stores, signer_sets, authorities) =
            build_upstreams(&specs_by_upstream, &["chess"], ComparisonProfile::Exact)
                .map_err(map_err)?;
        let upstreams = stores
            .iter()
            .zip(&signer_sets)
            .zip(&authorities)
            .map(|((store, authorized_signers), authority)| UpstreamCandidates {
                authority,
                store,
                authorized_signers,
            })
            .collect::<Vec<_>>();

        let priority = resolve_priority(&query, &upstreams).map_err(map_err)?;
        let quorum_one = resolve_quorum(
            &query,
            &upstreams,
            QuorumPolicy::new(1).map_err(map_err)?,
        )
        .map_err(map_err)?;

        prop_assert_eq!(priority.is_some(), quorum_one.is_some());
        if let (Some(prio), Some(q1)) = (priority, quorum_one) {
            prop_assert_eq!(q1.agreeing_authorities.first(), Some(&prio.authority));
            let min_priority_target = prio
                .candidates
                .iter()
                .map(NameCandidate::target)
                .min()
                .map(<[u8]>::to_vec);
            prop_assert_eq!(Some(q1.target), min_priority_target);
        }

        let mut prev_found = true;
        for k in 1..=upstreams.len() {
            let found = resolve_quorum(
                &query,
                &upstreams,
                QuorumPolicy::new(k).map_err(map_err)?,
            )
            .map_err(map_err)?
            .is_some();
            if found {
                prop_assert!(prev_found);
            }
            prev_found = found;
        }
    }

    #[test]
    fn nfkc_case_fold_matches_across_upstreams_without_exact_profile_leakage(
        seed_a in 1u8..=16,
        seed_b in 17u8..=32,
        target in proptest::collection::vec(any::<u8>(), 1..=16),
    ) {
        let mut store_a = NameCandidateStore::default();
        store_a
            .insert(
                make_candidate(
                    &["Chess"],
                    ComparisonProfile::NfkcCaseFold,
                    &target,
                    "friends",
                    1,
                    seed_a,
                )
                .map_err(map_err)?,
            )
            .map_err(map_err)?;
        store_a
            .insert(
                make_candidate(
                    &["chess"],
                    ComparisonProfile::Exact,
                    b"exact-only-target",
                    "friends",
                    2,
                    seed_a,
                )
                .map_err(map_err)?,
            )
            .map_err(map_err)?;

        let mut store_b = NameCandidateStore::default();
        store_b
            .insert(
                make_candidate(
                    &["CHESS"],
                    ComparisonProfile::NfkcCaseFold,
                    &target,
                    "guild",
                    1,
                    seed_b,
                )
                .map_err(map_err)?,
            )
            .map_err(map_err)?;

        let signers_a = BTreeSet::from([verifying_key_bytes(seed_a)]);
        let signers_b = BTreeSet::from([verifying_key_bytes(seed_b)]);
        let upstreams = [
            UpstreamCandidates {
                authority: "friends",
                store: &store_a,
                authorized_signers: &signers_a,
            },
            UpstreamCandidates {
                authority: "guild",
                store: &store_b,
                authorized_signers: &signers_b,
            },
        ];

        let folded_query =
            NamePath::new(["cHeSs"], ComparisonProfile::NfkcCaseFold).map_err(map_err)?;
        let quorum = resolve_quorum(
            &folded_query,
            &upstreams,
            QuorumPolicy::new(2).map_err(map_err)?,
        )
        .map_err(map_err)?;
        let Some(matched) = quorum else {
            return Err(TestCaseError::fail("expected NfkcCaseFold quorum match"));
        };
        prop_assert_eq!(matched.target, target);
        prop_assert_eq!(
            matched.agreeing_authorities,
            vec!["friends".to_owned(), "guild".to_owned()]
        );

        let exact_query = NamePath::new(["chess"], ComparisonProfile::Exact).map_err(map_err)?;
        let exact_quorum = resolve_quorum(
            &exact_query,
            &upstreams,
            QuorumPolicy::new(2).map_err(map_err)?,
        )
        .map_err(map_err)?;
        prop_assert_eq!(exact_quorum, None);
    }

    #[test]
    fn duplicate_authority_labels_count_by_distinct_upstream_index(
        label in prop_oneof![Just("shared"), Just("mirror"), Just("")],
        seed_a in 1u8..=16,
        seed_b in 17u8..=32,
    ) {
        let mut store_a = NameCandidateStore::default();
        store_a
            .insert(
                make_candidate(
                    &["chess"],
                    ComparisonProfile::Exact,
                    b"target-shared",
                    "guild",
                    1,
                    seed_a,
                )
                .map_err(map_err)?,
            )
            .map_err(map_err)?;
        let mut store_b = NameCandidateStore::default();
        store_b
            .insert(
                make_candidate(
                    &["chess"],
                    ComparisonProfile::Exact,
                    b"target-shared",
                    "guild",
                    2,
                    seed_b,
                )
                .map_err(map_err)?,
            )
            .map_err(map_err)?;

        let signers_a = BTreeSet::from([verifying_key_bytes(seed_a)]);
        let signers_b = BTreeSet::from([verifying_key_bytes(seed_b)]);
        let upstreams = [
            UpstreamCandidates {
                authority: label,
                store: &store_a,
                authorized_signers: &signers_a,
            },
            UpstreamCandidates {
                authority: label,
                store: &store_b,
                authorized_signers: &signers_b,
            },
        ];

        let query = NamePath::new(["chess"], ComparisonProfile::Exact).map_err(map_err)?;
        let quorum = resolve_quorum(
            &query,
            &upstreams,
            QuorumPolicy::new(2).map_err(map_err)?,
        )
        .map_err(map_err)?;
        let Some(matched) = quorum else {
            return Err(TestCaseError::fail(
                "expected duplicate-label upstreams to reach quorum by index",
            ));
        };
        prop_assert_eq!(matched.target, b"target-shared".to_vec());
        prop_assert_eq!(
            matched.agreeing_authorities,
            vec![label.to_owned(), label.to_owned()]
        );
        prop_assert_eq!(matched.candidates.len(), 2);
    }
}
