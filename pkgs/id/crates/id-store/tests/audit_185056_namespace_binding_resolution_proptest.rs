#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based audit suite for `id_store::namespace_binding_resolution`.
//!
//! Verifies priority first-match resolution, publisher authorization filtering,
//! lease expiry boundaries, comparison-profile filtering, and k-of-n quorum
//! resolution with over-configured quorum rejection.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::graph::namespace_binding::{
    BindingComparison, BindingMode, LogicalObjectId, NamespaceBinding,
};
use id_core::signed_envelope::LogicalGraphId;
use id_store::name_candidates::{ComparisonProfile, NameCandidateError, NamePath};
use id_store::namespace_binding_resolution::{
    BindingUpstream, resolve_priority_bindings, resolve_quorum_bindings,
};
use id_store::resolution_chain::QuorumPolicy;
use proptest::prelude::*;

fn arb_component() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,12}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn priority_resolution_respects_upstream_order_auth_and_lease_liveness(
        ns_bytes in prop::array::uniform32(any::<u8>()),
        key1_bytes in prop::array::uniform32(any::<u8>()),
        key2_bytes in prop::array::uniform32(any::<u8>()),
        target1_bytes in prop::array::uniform32(any::<u8>()),
        target2_bytes in prop::array::uniform32(any::<u8>()),
        comp in arb_component(),
        expires in 10u64..=100_000u64,
    ) {
        prop_assume!(key1_bytes != key2_bytes);
        let ns_id = LogicalGraphId::new(ns_bytes);
        let k1 = SigningKey::from_bytes(&key1_bytes);
        let k2 = SigningKey::from_bytes(&key2_bytes);
        let t1 = LogicalObjectId::new(target1_bytes);
        let t2 = LogicalObjectId::new(target2_bytes);

        let b1 = NamespaceBinding::new(
            ns_id,
            vec![comp.clone()],
            BindingComparison::Exact,
            t1,
            BindingMode::FollowCurrent,
            None,
            expires,
            None,
        )
        .unwrap()
        .sign("pub-1", &k1)
        .unwrap();

        let b2 = NamespaceBinding::new(
            ns_id,
            vec![comp.clone()],
            BindingComparison::Exact,
            t2,
            BindingMode::FollowCurrent,
            None,
            expires.saturating_add(100),
            None,
        )
        .unwrap()
        .sign("pub-2", &k2)
        .unwrap();

        let query = NamePath::new(vec![comp], ComparisonProfile::Exact).unwrap();
        let auth1: BTreeSet<[u8; 32]> = [k1.verifying_key().to_bytes()].into_iter().collect();
        let auth2: BTreeSet<[u8; 32]> = [k2.verifying_key().to_bytes()].into_iter().collect();
        let empty_auth: BTreeSet<[u8; 32]> = BTreeSet::new();

        // While b1 is live (now = expires - 1), upstream-1 wins by priority.
        let upstreams_live = [
            BindingUpstream {
                authority: "up-1",
                bindings: std::slice::from_ref(&b1),
                authorized_publishers: &auth1,
            },
            BindingUpstream {
                authority: "up-2",
                bindings: std::slice::from_ref(&b2),
                authorized_publishers: &auth2,
            },
        ];
        let matched = resolve_priority_bindings(&ns_id, &query, expires - 1, &upstreams_live)
            .unwrap()
            .unwrap();
        prop_assert_eq!(matched.authority, "up-1");
        prop_assert_eq!(matched.candidates, vec![b1.clone()]);

        // At exact expiry (now = expires), b1 is no longer live -> falls through to up-2.
        let expired_fallthrough =
            resolve_priority_bindings(&ns_id, &query, expires, &upstreams_live)
                .unwrap()
                .unwrap();
        prop_assert_eq!(expired_fallthrough.authority, "up-2");
        prop_assert_eq!(expired_fallthrough.candidates, vec![b2.clone()]);

        // If up-1 publisher is unauthorized, falls through to up-2 even before expiry.
        let upstreams_unauth = [
            BindingUpstream {
                authority: "up-1",
                bindings: std::slice::from_ref(&b1),
                authorized_publishers: &empty_auth,
            },
            BindingUpstream {
                authority: "up-2",
                bindings: std::slice::from_ref(&b2),
                authorized_publishers: &auth2,
            },
        ];
        let unauth_fallthrough =
            resolve_priority_bindings(&ns_id, &query, expires - 1, &upstreams_unauth)
                .unwrap()
                .unwrap();
        prop_assert_eq!(unauth_fallthrough.authority, "up-2");
    }

    #[test]
    fn quorum_resolution_requires_k_distinct_upstreams_and_rejects_impossible_k(
        ns_bytes in prop::array::uniform32(any::<u8>()),
        k1_bytes in prop::array::uniform32(any::<u8>()),
        k2_bytes in prop::array::uniform32(any::<u8>()),
        k3_bytes in prop::array::uniform32(any::<u8>()),
        shared_target_bytes in prop::array::uniform32(any::<u8>()),
        other_target_bytes in prop::array::uniform32(any::<u8>()),
        comp in arb_component(),
    ) {
        prop_assume!(shared_target_bytes != other_target_bytes);
        let ns_id = LogicalGraphId::new(ns_bytes);
        let k1 = SigningKey::from_bytes(&k1_bytes);
        let k2 = SigningKey::from_bytes(&k2_bytes);
        let k3 = SigningKey::from_bytes(&k3_bytes);
        let shared = LogicalObjectId::new(shared_target_bytes);
        let other = LogicalObjectId::new(other_target_bytes);

        let mk = |key: &SigningKey, target: LogicalObjectId| {
            NamespaceBinding::new(
                ns_id,
                vec![comp.clone()],
                BindingComparison::Exact,
                target,
                BindingMode::FollowCurrent,
                None,
                500,
                None,
            )
            .unwrap()
            .sign("pub", key)
            .unwrap()
        };

        let b1 = mk(&k1, shared);
        let b2 = mk(&k2, other);
        let b3 = mk(&k3, shared);
        let auth1: BTreeSet<[u8; 32]> = [k1.verifying_key().to_bytes()].into_iter().collect();
        let auth2: BTreeSet<[u8; 32]> = [k2.verifying_key().to_bytes()].into_iter().collect();
        let auth3: BTreeSet<[u8; 32]> = [k3.verifying_key().to_bytes()].into_iter().collect();
        let query = NamePath::new(vec![comp], ComparisonProfile::Exact).unwrap();

        let upstreams = [
            BindingUpstream {
                authority: "up-1",
                bindings: std::slice::from_ref(&b1),
                authorized_publishers: &auth1,
            },
            BindingUpstream {
                authority: "up-2",
                bindings: std::slice::from_ref(&b2),
                authorized_publishers: &auth2,
            },
            BindingUpstream {
                authority: "up-3",
                bindings: std::slice::from_ref(&b3),
                authorized_publishers: &auth3,
            },
        ];

        // 2-of-3 succeeds with shared target from up-1 and up-3.
        let q2 = QuorumPolicy::new(2).unwrap();
        let res2 = resolve_quorum_bindings(&ns_id, &query, 100, &upstreams, q2)
            .unwrap()
            .unwrap();
        prop_assert_eq!(res2.target, shared);
        prop_assert_eq!(res2.agreeing_authorities, vec!["up-1", "up-3"]);

        // 3-of-3 returns Ok(None) because only 2 upstreams agree.
        let q3 = QuorumPolicy::new(3).unwrap();
        prop_assert_eq!(
            resolve_quorum_bindings(&ns_id, &query, 100, &upstreams, q3).unwrap(),
            None
        );

        // 4-of-3 fails with NameCandidateError::Invalid.
        let q4 = QuorumPolicy::new(4).unwrap();
        prop_assert!(matches!(
            resolve_quorum_bindings(&ns_id, &query, 100, &upstreams, q4),
            Err(NameCandidateError::Invalid(_))
        ));
    }
}
