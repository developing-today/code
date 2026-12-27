#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit tests for `id_store::namespace_binding_resolution`
//! (`pkgs/id/crates/id-store/src/namespace_binding_resolution.rs`).
//!
//! Validates permutation invariance of candidate sorting, strict publisher
//! allowlist isolation, exact lease-expiry boundary (`now == lease_expires_at`),
//! namespace & comparison-profile isolation, distinct-upstream quorum vote caps,
//! and fail-closed `QuorumPolicy` > upstream count rejection.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::graph::namespace_binding::{
    BindingComparison, BindingMode, LogicalObjectId, NamespaceBinding, OpenedNamespaceBinding,
};
use id_core::signed_envelope::LogicalGraphId;
use id_store::name_candidates::{ComparisonProfile, NameCandidateError, NamePath};
use id_store::namespace_binding_resolution::{
    BindingUpstream, resolve_priority_bindings, resolve_quorum_bindings,
};
use id_store::resolution_chain::QuorumPolicy;
use proptest::prelude::*;

fn publisher_pk(seed: u8) -> [u8; 32] {
    SigningKey::from_bytes(&[seed; 32])
        .verifying_key()
        .to_bytes()
}

fn signed_binding(
    seed: u8,
    namespace_id: LogicalGraphId,
    path: &[String],
    comparison: BindingComparison,
    target_byte: u8,
    lease_expires_at: u64,
) -> OpenedNamespaceBinding {
    let key = SigningKey::from_bytes(&[seed; 32]);
    NamespaceBinding::new(
        namespace_id,
        path.to_vec(),
        comparison,
        LogicalObjectId::new([target_byte; 32]),
        BindingMode::FollowCurrent,
        None,
        lease_expires_at,
        None,
    )
    .unwrap()
    .sign(&format!("pub-{seed}"), &key)
    .unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn priority_resolution_is_permutation_invariant_and_filters_unauthorized_publishers(
        ns_bytes in any::<[u8; 32]>(),
        segment in "[a-z0-9]{1,12}",
        auth_seeds in prop::collection::vec(1_u8..16, 1..=4),
        unauth_seeds in prop::collection::vec(16_u8..32, 0..=3),
        targets in prop::collection::vec(1_u8..8, 1..=4),
        now in 1_u64..10_000,
    ) {
        let ns = LogicalGraphId::new(ns_bytes);
        let path = vec![segment];
        let query = NamePath::new(path.clone(), ComparisonProfile::Exact).unwrap();
        let expires = now.saturating_add(500);

        let mut allowed = BTreeSet::new();
        let mut forward = Vec::new();
        for (idx, &seed) in auth_seeds.iter().enumerate() {
            allowed.insert(publisher_pk(seed));
            let target = targets[idx % targets.len()];
            forward.push(signed_binding(
                seed,
                ns,
                &path,
                BindingComparison::Exact,
                target,
                expires,
            ));
        }
        let mut with_unauth = forward.clone();
        for &bad_seed in &unauth_seeds {
            with_unauth.push(signed_binding(
                bad_seed,
                ns,
                &path,
                BindingComparison::Exact,
                99,
                expires,
            ));
        }
        let mut reversed = with_unauth.clone();
        reversed.reverse();

        let u_fwd = [BindingUpstream {
            authority: "primary",
            bindings: &forward,
            authorized_publishers: &allowed,
        }];
        let u_unauth = [BindingUpstream {
            authority: "primary",
            bindings: &with_unauth,
            authorized_publishers: &allowed,
        }];
        let u_rev = [BindingUpstream {
            authority: "primary",
            bindings: &reversed,
            authorized_publishers: &allowed,
        }];

        let res_fwd = resolve_priority_bindings(&ns, &query, now, &u_fwd).unwrap();
        let res_unauth = resolve_priority_bindings(&ns, &query, now, &u_unauth).unwrap();
        let res_rev = resolve_priority_bindings(&ns, &query, now, &u_rev).unwrap();

        prop_assert_eq!(&res_fwd, &res_unauth);
        prop_assert_eq!(&res_fwd, &res_rev);

        let matched = res_fwd.expect("authorized live bindings must match");
        prop_assert_eq!(matched.authority, "primary");
        prop_assert_eq!(matched.candidates.len(), forward.len());
        // Candidates must be strictly sorted by signed envelope digest.
        for pair in matched.candidates.windows(2) {
            prop_assert!(
                pair[0].id().content_id().digest() <= pair[1].id().content_id().digest()
            );
        }
    }

    #[test]
    fn lease_expiry_boundary_and_namespace_profile_isolation_are_enforced(
        ns_bytes in any::<[u8; 32]>(),
        other_ns_byte in 1_u8..=255,
        segment in "[a-z]{2,10}",
        expires_at in 2_u64..100_000,
    ) {
        let ns = LogicalGraphId::new(ns_bytes);
        let mut wrong_ns_bytes = ns_bytes;
        wrong_ns_bytes[0] ^= other_ns_byte;
        let wrong_ns = LogicalGraphId::new(wrong_ns_bytes);

        let path = vec![segment];
        let query_exact = NamePath::new(path.clone(), ComparisonProfile::Exact).unwrap();

        let mut allowed = BTreeSet::new();
        allowed.insert(publisher_pk(1));

        let b_valid = signed_binding(1, ns, &path, BindingComparison::Exact, 7, expires_at);
        let b_wrong_ns = signed_binding(
            1,
            wrong_ns,
            &path,
            BindingComparison::Exact,
            8,
            expires_at.saturating_add(1_000),
        );
        let b_wrong_profile = signed_binding(
            1,
            ns,
            &path,
            BindingComparison::NfkcCaseFold,
            9,
            expires_at.saturating_add(1_000),
        );

        let bindings = [b_valid, b_wrong_ns, b_wrong_profile];
        let upstreams = [BindingUpstream {
            authority: "edge",
            bindings: &bindings,
            authorized_publishers: &allowed,
        }];

        // Strictly before expiry: only b_valid matches (wrong namespace & wrong profile excluded).
        let live = resolve_priority_bindings(&ns, &query_exact, expires_at - 1, &upstreams)
            .unwrap()
            .expect("live binding must match at expires_at - 1");
        prop_assert_eq!(live.candidates.len(), 1);
        prop_assert_eq!(live.candidates[0].binding().target, LogicalObjectId::new([7; 32]));

        // At exact expiry boundary (`now == lease_expires_at`): binding is expired -> None.
        let at_expiry =
            resolve_priority_bindings(&ns, &query_exact, expires_at, &upstreams).unwrap();
        prop_assert_eq!(at_expiry, None);
    }

    #[test]
    fn quorum_caps_each_upstream_to_one_vote_and_rejects_oversized_quorum(
        ns_bytes in any::<[u8; 32]>(),
        segment in "[a-z0-9]{1,10}",
        target_byte in any::<u8>(),
        extra_req in 1_usize..4,
    ) {
        let ns = LogicalGraphId::new(ns_bytes);
        let path = vec![segment];
        let query = NamePath::new(path.clone(), ComparisonProfile::Exact).unwrap();
        let now = 100_u64;
        let expires = 500_u64;

        let mut allow_a = BTreeSet::new();
        allow_a.insert(publisher_pk(1));
        allow_a.insert(publisher_pk(2));
        let mut allow_b = BTreeSet::new();
        allow_b.insert(publisher_pk(3));

        // Upstream A holds two distinct bindings for the SAME target.
        let bindings_a = [
            signed_binding(1, ns, &path, BindingComparison::Exact, target_byte, expires),
            signed_binding(2, ns, &path, BindingComparison::Exact, target_byte, expires),
        ];
        let bindings_b_empty: [OpenedNamespaceBinding; 0] = [];
        let bindings_b_agree = [signed_binding(
            3,
            ns,
            &path,
            BindingComparison::Exact,
            target_byte,
            expires,
        )];

        let two_upstreams_one_active = [
            BindingUpstream {
                authority: "alpha",
                bindings: &bindings_a,
                authorized_publishers: &allow_a,
            },
            BindingUpstream {
                authority: "beta",
                bindings: &bindings_b_empty,
                authorized_publishers: &allow_b,
            },
        ];

        // Quorum 2 must NOT be satisfied by 2 bindings from the same upstream.
        let policy_2 = QuorumPolicy::new(2).unwrap();
        let no_quorum =
            resolve_quorum_bindings(&ns, &query, now, &two_upstreams_one_active, policy_2)
                .unwrap();
        prop_assert_eq!(no_quorum, None);

        // Once beta also agrees, quorum 2 succeeds and preserves all 3 candidates.
        let two_upstreams_both_agree = [
            BindingUpstream {
                authority: "alpha",
                bindings: &bindings_a,
                authorized_publishers: &allow_a,
            },
            BindingUpstream {
                authority: "beta",
                bindings: &bindings_b_agree,
                authorized_publishers: &allow_b,
            },
        ];
        let matched =
            resolve_quorum_bindings(&ns, &query, now, &two_upstreams_both_agree, policy_2)
                .unwrap()
                .expect("two agreeing upstreams must satisfy quorum 2");
        prop_assert_eq!(matched.target, LogicalObjectId::new([target_byte; 32]));
        prop_assert_eq!(
            matched.agreeing_authorities,
            vec!["alpha".to_owned(), "beta".to_owned()]
        );
        prop_assert_eq!(matched.candidates.len(), 3);

        // Requesting quorum > upstreams.len() must fail closed with Invalid.
        let too_large = QuorumPolicy::new(2 + extra_req).unwrap();
        let err =
            resolve_quorum_bindings(&ns, &query, now, &two_upstreams_both_agree, too_large)
                .unwrap_err();
        prop_assert!(matches!(err, NameCandidateError::Invalid(_)));
    }
}
