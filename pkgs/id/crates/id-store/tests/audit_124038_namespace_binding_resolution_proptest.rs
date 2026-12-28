#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_core::graph::namespace_binding::{
    BindingComparison, BindingMode, LogicalObjectId, NamespaceBinding, OpenedNamespaceBinding,
};
use id_core::signed_envelope::LogicalGraphId;
use id_store::name_candidates::{ComparisonProfile, NameCandidateError, NamePath};
use id_store::namespace_binding_resolution::{
    BindingPriorityMatch, BindingUpstream, resolve_priority_bindings, resolve_quorum_bindings,
};
use id_store::resolution_chain::QuorumPolicy;
use proptest::prelude::*;

fn pubkey_for(seed: u8) -> [u8; 32] {
    SigningKey::from_bytes(&[seed; 32])
        .verifying_key()
        .to_bytes()
}

fn make_binding(
    signer_seed: u8,
    namespace_id: LogicalGraphId,
    component: &str,
    comparison: BindingComparison,
    target_byte: u8,
    expires_at: u64,
) -> OpenedNamespaceBinding {
    let key = SigningKey::from_bytes(&[signer_seed; 32]);
    NamespaceBinding::new(
        namespace_id,
        vec![component.to_owned()],
        comparison,
        LogicalObjectId::new([target_byte; 32]),
        BindingMode::FollowCurrent,
        None,
        expires_at,
        None,
    )
    .unwrap()
    .sign(&format!("pub-{signer_seed}"), &key)
    .unwrap()
}

fn reference_eligible(
    upstream: &BindingUpstream<'_>,
    binding: &OpenedNamespaceBinding,
    namespace_id: &LogicalGraphId,
    query: &NamePath,
    now: u64,
) -> bool {
    let rec = binding.binding();
    if !upstream
        .authorized_publishers
        .contains(&binding.envelope().body.key)
        || rec.namespace_id != *namespace_id
        || !binding.is_live(now)
    {
        return false;
    }
    let profile = match rec.comparison {
        BindingComparison::Exact => ComparisonProfile::Exact,
        BindingComparison::NfkcCaseFold => ComparisonProfile::NfkcCaseFold,
    };
    if profile != query.profile() {
        return false;
    }
    let Ok(path) = NamePath::new(rec.path_components.clone(), profile) else {
        return false;
    };
    path.comparison_key() == query.comparison_key()
}

fn reference_priority(
    namespace_id: &LogicalGraphId,
    query: &NamePath,
    now: u64,
    upstreams: &[BindingUpstream<'_>],
) -> Option<BindingPriorityMatch> {
    for upstream in upstreams {
        let mut eligible: Vec<OpenedNamespaceBinding> = upstream
            .bindings
            .iter()
            .filter(|b| reference_eligible(upstream, b, namespace_id, query, now))
            .cloned()
            .collect();
        eligible.sort_by_key(|b| b.id().content_id().digest().to_vec());
        if !eligible.is_empty() {
            return Some(BindingPriorityMatch {
                authority: upstream.authority.to_owned(),
                candidates: eligible,
            });
        }
    }
    None
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_priority_resolution_matches_reference_oracle_and_preserves_sorted_collisions(
        now in 10u64..100,
        specs in prop::collection::vec(
            prop::collection::vec(
                // `lease_expires_at` must be positive under the current
                // NamespaceBinding validation; expiry is still exercised
                // by values below `now`.
                (1u8..=4, any::<bool>(), any::<bool>(), 1u8..=4, 1u64..120),
                0..=4,
            ),
            1..=4,
        ),
    ) {
        let target_ns = LogicalGraphId::new([0x11; 32]);
        let other_ns = LogicalGraphId::new([0x22; 32]);
        let query = NamePath::new(vec!["alpha".to_owned()], ComparisonProfile::Exact).unwrap();

        let mut owned_bindings: Vec<Vec<OpenedNamespaceBinding>> = Vec::new();
        let mut owned_auth: Vec<BTreeSet<[u8; 32]>> = Vec::new();
        let mut auth_names: Vec<String> = Vec::new();

        for (u_idx, entries) in specs.iter().enumerate() {
            let mut allow = BTreeSet::new();
            allow.insert(pubkey_for(1));
            allow.insert(pubkey_for(2));
            let mut list = Vec::new();
            for &(signer_seed, right_ns, right_name, target_byte, expires_at) in entries {
                let ns = if right_ns { target_ns } else { other_ns };
                let name = if right_name { "alpha" } else { "beta" };
                list.push(make_binding(
                    signer_seed,
                    ns,
                    name,
                    BindingComparison::Exact,
                    target_byte,
                    expires_at,
                ));
            }
            owned_bindings.push(list);
            owned_auth.push(allow);
            auth_names.push(format!("upstream-{u_idx}"));
        }

        let upstreams: Vec<BindingUpstream<'_>> = (0..specs.len())
            .map(|i| BindingUpstream {
                authority: &auth_names[i],
                bindings: &owned_bindings[i],
                authorized_publishers: &owned_auth[i],
            })
            .collect();

        let actual = resolve_priority_bindings(&target_ns, &query, now, &upstreams).unwrap();
        let expected = reference_priority(&target_ns, &query, now, &upstreams);
        prop_assert_eq!(&actual, &expected);

        if let Some(matched) = &actual {
            for win in matched.candidates.windows(2) {
                prop_assert!(win[0].id().content_id().digest() <= win[1].id().content_id().digest());
            }
        }

        let reversed_bindings: Vec<Vec<OpenedNamespaceBinding>> = owned_bindings
            .iter()
            .map(|v| v.iter().rev().cloned().collect())
            .collect();
        let rev_upstreams: Vec<BindingUpstream<'_>> = (0..specs.len())
            .map(|i| BindingUpstream {
                authority: &auth_names[i],
                bindings: &reversed_bindings[i],
                authorized_publishers: &owned_auth[i],
            })
            .collect();
        let rev_actual = resolve_priority_bindings(&target_ns, &query, now, &rev_upstreams).unwrap();
        prop_assert_eq!(rev_actual, actual);
    }

    #[test]
    fn prop_quorum_deduplicates_per_upstream_votes_and_rejects_oversized_k(
        targets_per_upstream in prop::collection::vec(
            prop::collection::vec(1u8..=3, 0..=4),
            1..=4,
        ),
        k_raw in 1usize..=6,
    ) {
        let ns = LogicalGraphId::new([0x33; 32]);
        let query = NamePath::new(vec!["svc".to_owned()], ComparisonProfile::Exact).unwrap();
        let now = 50u64;

        let mut allow = BTreeSet::new();
        allow.insert(pubkey_for(1));
        allow.insert(pubkey_for(2));

        let mut owned_bindings: Vec<Vec<OpenedNamespaceBinding>> = Vec::new();
        let mut auth_names: Vec<String> = Vec::new();
        let mut distinct_votes: BTreeMap<LogicalObjectId, Vec<String>> = BTreeMap::new();

        for (u_idx, target_list) in targets_per_upstream.iter().enumerate() {
            let name = format!("quorum-up-{u_idx}");
            let mut bindings = Vec::new();
            let mut seen_in_upstream = BTreeSet::new();
            for (b_idx, &t) in target_list.iter().enumerate() {
                let signer = if b_idx % 2 == 0 { 1 } else { 2 };
                bindings.push(make_binding(
                    signer,
                    ns,
                    "svc",
                    BindingComparison::Exact,
                    t,
                    now + 10,
                ));
                let tid = LogicalObjectId::new([t; 32]);
                if seen_in_upstream.insert(tid) {
                    distinct_votes.entry(tid).or_default().push(name.clone());
                }
            }
            owned_bindings.push(bindings);
            auth_names.push(name);
        }

        let upstreams: Vec<BindingUpstream<'_>> = (0..targets_per_upstream.len())
            .map(|i| BindingUpstream {
                authority: &auth_names[i],
                bindings: &owned_bindings[i],
                authorized_publishers: &allow,
            })
            .collect();

        let policy = QuorumPolicy::new(k_raw).unwrap();
        let res = resolve_quorum_bindings(&ns, &query, now, &upstreams, policy);

        if k_raw > upstreams.len() {
            prop_assert!(matches!(res, Err(NameCandidateError::Invalid(_))));
        } else {
            let matched = res.unwrap();
            let any_reaches = distinct_votes.values().any(|v| v.len() >= k_raw);
            prop_assert_eq!(matched.is_some(), any_reaches);
            if let Some(m) = matched {
                let expected_voters = distinct_votes.get(&m.target).unwrap();
                prop_assert_eq!(&m.agreeing_authorities, expected_voters);
                prop_assert!(m.agreeing_authorities.len() >= k_raw);
                for cand in &m.candidates {
                    prop_assert_eq!(cand.binding().target, m.target);
                }
            }
        }
    }

    #[test]
    fn prop_profile_mismatch_and_lease_boundary_strictly_exclude(
        now in 1u64..10_000,
        use_nfkc_query in any::<bool>(),
        target_byte in 1u8..=200,
    ) {
        let ns = LogicalGraphId::new([0x44; 32]);
        let mut allow = BTreeSet::new();
        allow.insert(pubkey_for(7));

        let (query_profile, binding_cmp, mismatch_cmp) = if use_nfkc_query {
            (
                ComparisonProfile::NfkcCaseFold,
                BindingComparison::NfkcCaseFold,
                BindingComparison::Exact,
            )
        } else {
            (
                ComparisonProfile::Exact,
                BindingComparison::Exact,
                BindingComparison::NfkcCaseFold,
            )
        };
        let query = NamePath::new(vec!["doc".to_owned()], query_profile).unwrap();

        let expired_at_boundary = make_binding(7, ns, "doc", binding_cmp, target_byte, now);
        let mismatched_profile = make_binding(7, ns, "doc", mismatch_cmp, target_byte, now + 5);
        let excluded_bindings = vec![expired_at_boundary, mismatched_profile];
        let up_excluded = [BindingUpstream {
            authority: "edge-authority",
            bindings: &excluded_bindings,
            authorized_publishers: &allow,
        }];
        prop_assert!(
            resolve_priority_bindings(&ns, &query, now, &up_excluded)
                .unwrap()
                .is_none()
        );

        let live_binding = make_binding(7, ns, "doc", binding_cmp, target_byte, now + 1);
        let live_bindings = vec![live_binding];
        let up_live = [BindingUpstream {
            authority: "edge-authority",
            bindings: &live_bindings,
            authorized_publishers: &allow,
        }];
        let matched = resolve_priority_bindings(&ns, &query, now, &up_live)
            .unwrap()
            .unwrap();
        prop_assert_eq!(matched.authority, "edge-authority");
        prop_assert_eq!(matched.candidates.len(), 1);
        prop_assert_eq!(
            matched.candidates[0].binding().target,
            LogicalObjectId::new([target_byte; 32])
        );
    }
}
