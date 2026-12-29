//! Property-based audit tests for `id_store::resolution_chain` (run 185633).
//!
//! Verifies `QuorumPolicy` bounds validation, `resolve_priority` first-match
//! selection and collision preservation, unauthorized signer invisibility,
//! distinct-upstream quorum counting, deterministic tie-breaking by
//! `(earliest_upstream_index, target_bytes)`, and insertion-order invariance.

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

fn signed_candidate(
    name: &str,
    target: Vec<u8>,
    source: &str,
    seed: u8,
) -> Result<NameCandidate, NameCandidateError> {
    let signer = SigningKey::from_bytes(&[seed; 32]);
    let path = NamePath::new([name], ComparisonProfile::Exact)?;
    NameCandidate::sign(path, target, source, "worlds", 1, &signer)
}

#[derive(Clone, Debug)]
struct SpecEntry {
    target: Vec<u8>,
    source: &'static str,
    seed: u8,
    authorized: bool,
}

fn spec_entry_strategy() -> impl Strategy<Value = SpecEntry> {
    (
        prop_oneof![
            Just(b"target-alpha".to_vec()),
            Just(b"target-beta".to_vec()),
            Just(b"target-gamma".to_vec()),
        ],
        prop_oneof![Just("guild"), Just("friends"), Just("public")],
        1u8..=8,
        any::<bool>(),
    )
        .prop_map(|(target, source, seed, authorized)| SpecEntry {
            target,
            source,
            seed,
            authorized,
        })
}

fn build_stores(
    specs: &[Vec<SpecEntry>],
    reverse_insert: bool,
) -> Result<Vec<(String, NameCandidateStore, BTreeSet<[u8; 32]>)>, NameCandidateError> {
    let mut out = Vec::with_capacity(specs.len());
    for (idx, entries) in specs.iter().enumerate() {
        let mut store = NameCandidateStore::default();
        let mut auth = BTreeSet::new();
        let mut ordered: Vec<&SpecEntry> = entries.iter().collect();
        if reverse_insert {
            ordered.reverse();
        }
        for entry in ordered {
            let cand = signed_candidate("chess", entry.target.clone(), entry.source, entry.seed)?;
            store.insert(cand)?;
            if entry.authorized {
                auth.insert(verifying_key_bytes(entry.seed));
            }
        }
        out.push((format!("upstream-{idx}"), store, auth));
    }
    Ok(out)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn quorum_policy_validation_and_bounds(
        n_upstreams in 0usize..=4,
        extra in 1usize..=4,
    ) {
        prop_assert!(matches!(
            QuorumPolicy::new(0),
            Err(NameCandidateError::Invalid(_))
        ));

        let Ok(query) = NamePath::new(["chess"], ComparisonProfile::Exact) else {
            return Err(TestCaseError::fail("valid NamePath rejected"));
        };
        let empty_store = NameCandidateStore::default();
        let empty_signers = BTreeSet::new();
        let labels: Vec<String> = (0..n_upstreams).map(|i| format!("u-{i}")).collect();
        let upstreams: Vec<UpstreamCandidates<'_>> = labels
            .iter()
            .map(|label| UpstreamCandidates {
                authority: label.as_str(),
                store: &empty_store,
                authorized_signers: &empty_signers,
            })
            .collect();

        // Priority returns Ok(None) even when upstreams is empty.
        prop_assert_eq!(resolve_priority(&query, &upstreams), Ok(None));

        // Quorum requiring more than configured upstreams rejects.
        let too_high = n_upstreams + extra;
        let Ok(policy) = QuorumPolicy::new(too_high) else {
            return Err(TestCaseError::fail("non-zero QuorumPolicy must succeed"));
        };
        prop_assert_eq!(policy.required(), too_high);
        prop_assert!(matches!(
            resolve_quorum(&query, &upstreams, policy),
            Err(NameCandidateError::Invalid(_))
        ));
    }

    #[test]
    fn priority_matches_lowest_index_authorized_upstream_oracle(
        specs in prop::collection::vec(prop::collection::vec(spec_entry_strategy(), 0..=4), 1..=5),
    ) {
        let Ok(query) = NamePath::new(["chess"], ComparisonProfile::Exact) else {
            return Err(TestCaseError::fail("valid NamePath rejected"));
        };
        let Ok(built) = build_stores(&specs, false) else {
            return Err(TestCaseError::fail("failed to build candidate stores"));
        };
        let upstreams: Vec<UpstreamCandidates<'_>> = built
            .iter()
            .map(|(label, store, auth)| UpstreamCandidates {
                authority: label.as_str(),
                store,
                authorized_signers: auth,
            })
            .collect();

        let Ok(actual) = resolve_priority(&query, &upstreams) else {
            return Err(TestCaseError::fail("resolve_priority failed"));
        };

        // Reference oracle: lowest-index upstream with >= 1 authorized candidate.
        let mut expected: Option<(String, Vec<NameCandidate>)> = None;
        for (label, store, auth) in &built {
            let Ok(mut matches) = store.query(&query, auth) else {
                return Err(TestCaseError::fail("store query failed"));
            };
            if !matches.is_empty() {
                matches.sort_by(|a, b| {
                    let da = a.candidate_id().map(|id| *id.digest()).unwrap_or([0u8; 32]);
                    let db = b.candidate_id().map(|id| *id.digest()).unwrap_or([0u8; 32]);
                    da.cmp(&db)
                });
                expected = Some((label.clone(), matches));
                break;
            }
        }

        match (actual, expected) {
            (None, None) => {}
            (Some(got), Some((exp_auth, exp_cands))) => {
                prop_assert_eq!(got.authority, exp_auth);
                prop_assert_eq!(got.candidates, exp_cands);
            }
            (got, exp) => {
                return Err(TestCaseError::fail(format!(
                    "priority mismatch: got={got:?}, expected={exp:?}"
                )));
            }
        }
    }

    #[test]
    fn unauthorized_signers_invisible_to_both_priority_and_quorum(
        specs in prop::collection::vec(prop::collection::vec(spec_entry_strategy(), 0..=3), 1..=4),
        noise_seeds in prop::collection::vec(20u8..=30, 1..=4),
    ) {
        let Ok(query) = NamePath::new(["chess"], ComparisonProfile::Exact) else {
            return Err(TestCaseError::fail("valid NamePath rejected"));
        };
        let Ok(base) = build_stores(&specs, false) else {
            return Err(TestCaseError::fail("failed to build base stores"));
        };
        let Ok(mut noisy) = build_stores(&specs, false) else {
            return Err(TestCaseError::fail("failed to build noisy stores"));
        };
        for (idx, (_, store, _)) in noisy.iter_mut().enumerate() {
            for &seed in &noise_seeds {
                let Ok(cand) = signed_candidate(
                    "chess",
                    format!("rogue-{idx}-{seed}").into_bytes(),
                    "rogue",
                    seed,
                ) else {
                    return Err(TestCaseError::fail("rogue candidate sign failed"));
                };
                if store.insert(cand).is_err() {
                    return Err(TestCaseError::fail("rogue candidate insert failed"));
                }
            }
        }

        let base_up: Vec<UpstreamCandidates<'_>> = base
            .iter()
            .map(|(label, store, auth)| UpstreamCandidates {
                authority: label.as_str(),
                store,
                authorized_signers: auth,
            })
            .collect();
        let noisy_up: Vec<UpstreamCandidates<'_>> = noisy
            .iter()
            .map(|(label, store, auth)| UpstreamCandidates {
                authority: label.as_str(),
                store,
                authorized_signers: auth,
            })
            .collect();

        prop_assert_eq!(
            resolve_priority(&query, &base_up),
            resolve_priority(&query, &noisy_up)
        );
        for k in 1..=base_up.len() {
            let Ok(policy) = QuorumPolicy::new(k) else {
                return Err(TestCaseError::fail("QuorumPolicy::new failed"));
            };
            prop_assert_eq!(
                resolve_quorum(&query, &base_up, policy),
                resolve_quorum(&query, &noisy_up, policy)
            );
        }
    }

    #[test]
    fn quorum_counts_distinct_upstreams_not_duplicate_candidates(
        extra_copies in 2usize..=5,
        target_byte in any::<u8>(),
    ) {
        let Ok(query) = NamePath::new(["chess"], ComparisonProfile::Exact) else {
            return Err(TestCaseError::fail("valid NamePath rejected"));
        };
        let target = vec![target_byte; 8];
        let mut store_a = NameCandidateStore::default();
        let mut auth_a = BTreeSet::new();
        for idx in 0..extra_copies {
            let seed = u8::try_from(idx + 1).unwrap_or(1);
            let Ok(cand) = signed_candidate("chess", target.clone(), "guild", seed) else {
                return Err(TestCaseError::fail("sign failed"));
            };
            if store_a.insert(cand).is_err() {
                return Err(TestCaseError::fail("insert failed"));
            }
            auth_a.insert(verifying_key_bytes(seed));
        }
        let store_b = NameCandidateStore::default();
        let auth_b = BTreeSet::new();

        let upstreams = [
            UpstreamCandidates {
                authority: "a",
                store: &store_a,
                authorized_signers: &auth_a,
            },
            UpstreamCandidates {
                authority: "b",
                store: &store_b,
                authorized_signers: &auth_b,
            },
        ];

        let Ok(policy_two) = QuorumPolicy::new(2) else {
            return Err(TestCaseError::fail("QuorumPolicy(2) failed"));
        };
        // Multiple authorized candidates inside upstream "a" still count as 1 upstream.
        prop_assert_eq!(resolve_quorum(&query, &upstreams, policy_two), Ok(None));

        let Ok(policy_one) = QuorumPolicy::new(1) else {
            return Err(TestCaseError::fail("QuorumPolicy(1) failed"));
        };
        let Ok(Some(matched)) = resolve_quorum(&query, &upstreams, policy_one) else {
            return Err(TestCaseError::fail("QuorumPolicy(1) must match"));
        };
        prop_assert_eq!(matched.target, target);
        prop_assert_eq!(matched.agreeing_authorities, vec!["a".to_owned()]);
        prop_assert_eq!(matched.candidates.len(), extra_copies);
    }

    #[test]
    fn quorum_winner_matches_earliest_upstream_then_target_bytes_oracle(
        specs in prop::collection::vec(prop::collection::vec(spec_entry_strategy(), 0..=4), 2..=5),
        k_offset in 0usize..=4,
    ) {
        let Ok(query) = NamePath::new(["chess"], ComparisonProfile::Exact) else {
            return Err(TestCaseError::fail("valid NamePath rejected"));
        };
        let Ok(built) = build_stores(&specs, false) else {
            return Err(TestCaseError::fail("failed to build stores"));
        };
        let upstreams: Vec<UpstreamCandidates<'_>> = built
            .iter()
            .map(|(label, store, auth)| UpstreamCandidates {
                authority: label.as_str(),
                store,
                authorized_signers: auth,
            })
            .collect();
        let required = (k_offset % upstreams.len()) + 1;
        let Ok(policy) = QuorumPolicy::new(required) else {
            return Err(TestCaseError::fail("QuorumPolicy::new failed"));
        };
        let Ok(actual) = resolve_quorum(&query, &upstreams, policy) else {
            return Err(TestCaseError::fail("resolve_quorum failed"));
        };

        // Independent oracle grouping authorized matches by (target -> upstream_idx -> candidates).
        let mut grouped: BTreeMap<Vec<u8>, BTreeMap<usize, Vec<NameCandidate>>> = BTreeMap::new();
        for (idx, (_, store, auth)) in built.iter().enumerate() {
            let Ok(matches) = store.query(&query, auth) else {
                return Err(TestCaseError::fail("store query failed"));
            };
            for cand in matches {
                grouped
                    .entry(cand.target().to_vec())
                    .or_default()
                    .entry(idx)
                    .or_default()
                    .push(cand);
            }
        }
        let oracle = grouped
            .into_iter()
            .filter(|(_, by_up)| by_up.len() >= required)
            .min_by(|(lt, lm), (rt, rm)| {
                lm.keys().next().cmp(&rm.keys().next()).then_with(|| lt.cmp(rt))
            });

        match (actual, oracle) {
            (None, None) => {}
            (Some(got), Some((exp_target, exp_by_up))) => {
                prop_assert_eq!(got.target, exp_target);
                let exp_authorities: Vec<String> = exp_by_up
                    .keys()
                    .filter_map(|&idx| built.get(idx).map(|(l, _, _)| l.clone()))
                    .collect();
                prop_assert_eq!(got.agreeing_authorities, exp_authorities);
                let mut exp_cands = Vec::new();
                for (_, mut cands) in exp_by_up {
                    cands.sort_by(|a, b| {
                        let da = a.candidate_id().map(|id| *id.digest()).unwrap_or([0u8; 32]);
                        let db = b.candidate_id().map(|id| *id.digest()).unwrap_or([0u8; 32]);
                        da.cmp(&db)
                    });
                    exp_cands.extend(cands);
                }
                prop_assert_eq!(got.candidates, exp_cands);
            }
            (got, exp) => {
                return Err(TestCaseError::fail(format!(
                    "quorum mismatch: got={got:?}, expected={exp:?}"
                )));
            }
        }
    }

    #[test]
    fn priority_and_quorum_invariant_under_reversed_insertion_order(
        specs in prop::collection::vec(prop::collection::vec(spec_entry_strategy(), 0..=4), 1..=4),
    ) {
        let Ok(query) = NamePath::new(["chess"], ComparisonProfile::Exact) else {
            return Err(TestCaseError::fail("valid NamePath rejected"));
        };
        let Ok(fwd) = build_stores(&specs, false) else {
            return Err(TestCaseError::fail("forward build failed"));
        };
        let Ok(rev) = build_stores(&specs, true) else {
            return Err(TestCaseError::fail("reverse build failed"));
        };

        let fwd_up: Vec<UpstreamCandidates<'_>> = fwd
            .iter()
            .map(|(label, store, auth)| UpstreamCandidates {
                authority: label.as_str(),
                store,
                authorized_signers: auth,
            })
            .collect();
        let rev_up: Vec<UpstreamCandidates<'_>> = rev
            .iter()
            .map(|(label, store, auth)| UpstreamCandidates {
                authority: label.as_str(),
                store,
                authorized_signers: auth,
            })
            .collect();

        prop_assert_eq!(
            resolve_priority(&query, &fwd_up),
            resolve_priority(&query, &rev_up)
        );
        for k in 1..=fwd_up.len() {
            let Ok(policy) = QuorumPolicy::new(k) else {
                return Err(TestCaseError::fail("QuorumPolicy::new failed"));
            };
            prop_assert_eq!(
                resolve_quorum(&query, &fwd_up, policy),
                resolve_quorum(&query, &rev_up, policy)
            );
        }
    }
}
