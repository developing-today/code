//! Property-based audit suite for `id_store::namespace_binding_resolution` (run 233143).
//!
//! Audited module: `pkgs/id/crates/id-store/src/namespace_binding_resolution.rs`
//! Refs #4405, #20785

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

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

fn vk(seed: u8) -> [u8; 32] {
    SigningKey::from_bytes(&[seed; 32])
        .verifying_key()
        .to_bytes()
}

fn signed_binding(
    seed: u8,
    namespace_id: LogicalGraphId,
    path: &[&str],
    comparison: BindingComparison,
    target_byte: u8,
    expires_at: u64,
) -> OpenedNamespaceBinding {
    let key = SigningKey::from_bytes(&[seed; 32]);
    NamespaceBinding::new(
        namespace_id,
        path.iter().map(|part| (*part).to_owned()).collect(),
        comparison,
        LogicalObjectId::new([target_byte; 32]),
        BindingMode::FollowCurrent,
        None,
        expires_at,
        None,
    )
    .unwrap()
    .sign(&format!("pub-{seed}"), &key)
    .unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `ComparisonProfile::NfkcCaseFold` matches case-variant bindings while `Exact`
    /// rejects them, and cross-profile bindings never leak across queries.
    #[test]
    fn comparison_profile_isolation_and_case_folding(
        now in 0u64..=10_000,
        target in 1u8..=200,
    ) {
        let ns = LogicalGraphId::new([0x11; 32]);
        let exp = now.saturating_add(500).max(1);
        let auth = BTreeSet::from([vk(1)]);

        let fold_binding = signed_binding(1, ns, &["Docs", "Home"], BindingComparison::NfkcCaseFold, target, exp);
        let exact_binding = signed_binding(1, ns, &["Docs", "Home"], BindingComparison::Exact, target, exp);

        let fold_slice = [fold_binding.clone()];
        let exact_slice = [exact_binding.clone()];

        let fold_query = NamePath::new(vec!["docs".to_owned(), "home".to_owned()], ComparisonProfile::NfkcCaseFold).unwrap();
        let exact_lower_query = NamePath::new(vec!["docs".to_owned(), "home".to_owned()], ComparisonProfile::Exact).unwrap();
        let exact_upper_query = NamePath::new(vec!["Docs".to_owned(), "Home".to_owned()], ComparisonProfile::Exact).unwrap();

        let fold_up = [BindingUpstream {
            authority: "u-fold",
            bindings: &fold_slice,
            authorized_publishers: &auth,
        }];
        let exact_up = [BindingUpstream {
            authority: "u-exact",
            bindings: &exact_slice,
            authorized_publishers: &auth,
        }];

        // NfkcCaseFold matches case-folded query, never Exact query.
        let m = resolve_priority_bindings(&ns, &fold_query, now, &fold_up).unwrap().unwrap();
        prop_assert_eq!(m.candidates, vec![fold_binding]);
        prop_assert!(resolve_priority_bindings(&ns, &exact_upper_query, now, &fold_up).unwrap().is_none());

        // Exact matches only exact case, never NfkcCaseFold query.
        prop_assert!(resolve_priority_bindings(&ns, &exact_lower_query, now, &exact_up).unwrap().is_none());
        prop_assert!(resolve_priority_bindings(&ns, &fold_query, now, &exact_up).unwrap().is_none());
        let m_exact = resolve_priority_bindings(&ns, &exact_upper_query, now, &exact_up).unwrap().unwrap();
        prop_assert_eq!(m_exact.candidates, vec![exact_binding]);
    }

    /// Wrong-namespace bindings are strictly excluded by both priority and quorum resolution.
    #[test]
    fn wrong_namespace_bindings_are_excluded(
        ns_byte in 1u8..=100,
        other_ns_byte in 101u8..=200,
        now in 1u64..=5000,
        target in 1u8..=50,
    ) {
        let query_ns = LogicalGraphId::new([ns_byte; 32]);
        let other_ns = LogicalGraphId::new([other_ns_byte; 32]);
        let query = NamePath::new(vec!["app".to_owned(), "root".to_owned()], ComparisonProfile::Exact).unwrap();
        let auth = BTreeSet::from([vk(2)]);

        let wrong = signed_binding(2, other_ns, &["app", "root"], BindingComparison::Exact, target, now.saturating_add(100));
        let slice = [wrong];
        let upstreams = [BindingUpstream {
            authority: "auth-a",
            bindings: &slice,
            authorized_publishers: &auth,
        }];

        prop_assert!(resolve_priority_bindings(&query_ns, &query, now, &upstreams).unwrap().is_none());
        let q1 = QuorumPolicy::new(1).unwrap();
        prop_assert!(resolve_quorum_bindings(&query_ns, &query, now, &upstreams, q1).unwrap().is_none());
    }

    /// Collisions within a single upstream are all preserved and deterministically
    /// ordered by envelope content-id digest regardless of input slice order.
    #[test]
    fn priority_preserves_all_collisions_in_deterministic_digest_order(
        t1 in 1u8..=80,
        t2 in 81u8..=160,
        t3 in 161u8..=250,
        now in 1u64..=5000,
    ) {
        let ns = LogicalGraphId::new([0x33; 32]);
        let query = NamePath::new(vec!["team".to_owned(), "index".to_owned()], ComparisonProfile::Exact).unwrap();
        let exp = now.saturating_add(50);
        let auth = BTreeSet::from([vk(1), vk(2), vk(3)]);

        let b1 = signed_binding(1, ns, &["team", "index"], BindingComparison::Exact, t1, exp);
        let b2 = signed_binding(2, ns, &["team", "index"], BindingComparison::Exact, t2, exp);
        let b3 = signed_binding(3, ns, &["team", "index"], BindingComparison::Exact, t3, exp);

        let forward = [b1.clone(), b2.clone(), b3.clone()];
        let reversed = [b3, b2, b1];

        let up_fwd = [BindingUpstream {
            authority: "u1",
            bindings: &forward,
            authorized_publishers: &auth,
        }];
        let up_rev = [BindingUpstream {
            authority: "u1",
            bindings: &reversed,
            authorized_publishers: &auth,
        }];

        let m_fwd = resolve_priority_bindings(&ns, &query, now, &up_fwd).unwrap().unwrap();
        let m_rev = resolve_priority_bindings(&ns, &query, now, &up_rev).unwrap().unwrap();

        prop_assert_eq!(m_fwd.candidates.len(), 3);
        prop_assert_eq!(&m_fwd, &m_rev);
        for pair in m_fwd.candidates.windows(2) {
            prop_assert!(
                pair[0].id().content_id().digest() <= pair[1].id().content_id().digest()
            );
        }
    }

    /// Quorum resolution enforces `policy.required() <= upstreams.len()`, requires
    /// distinct-upstream agreement, and rejects lease expiration at `expires_at <= now`.
    #[test]
    fn quorum_threshold_and_lease_boundary(
        now in 1u64..=10_000,
        target in 1u8..=200,
        u2_live in any::<bool>(),
    ) {
        let ns = LogicalGraphId::new([0x77; 32]);
        let query = NamePath::new(vec!["svc".to_owned()], ComparisonProfile::Exact).unwrap();
        let auth1 = BTreeSet::from([vk(10)]);
        let auth2 = BTreeSet::from([vk(11)]);

        // Multiple bindings in u1 for the same target must still count as only 1 vote.
        let b1a = signed_binding(10, ns, &["svc"], BindingComparison::Exact, target, now.saturating_add(10));
        let b1b = signed_binding(10, ns, &["svc"], BindingComparison::Exact, target, now.saturating_add(20));
        let exp2 = if u2_live { now.saturating_add(1) } else { now };
        let b2 = signed_binding(11, ns, &["svc"], BindingComparison::Exact, target, exp2);

        let s1 = [b1a, b1b];
        let s2 = [b2];
        let upstreams = [
            BindingUpstream {
                authority: "u1",
                bindings: &s1,
                authorized_publishers: &auth1,
            },
            BindingUpstream {
                authority: "u2",
                bindings: &s2,
                authorized_publishers: &auth2,
            },
        ];

        // Quorum 3 > 2 configured upstreams -> Invalid error
        let q3 = QuorumPolicy::new(3).unwrap();
        prop_assert!(matches!(
            resolve_quorum_bindings(&ns, &query, now, &upstreams, q3),
            Err(NameCandidateError::Invalid(_))
        ));

        // Quorum 2 succeeds iff u2 is live (u1's two bindings only give 1 vote)
        let q2 = QuorumPolicy::new(2).unwrap();
        let res = resolve_quorum_bindings(&ns, &query, now, &upstreams, q2).unwrap();
        if u2_live {
            let m = res.unwrap();
            prop_assert_eq!(m.target, LogicalObjectId::new([target; 32]));
            prop_assert_eq!(m.agreeing_authorities, vec!["u1".to_owned(), "u2".to_owned()]);
            prop_assert_eq!(m.candidates.len(), 3);
        } else {
            prop_assert!(res.is_none());
        }
    }
}
