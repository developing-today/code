//! Property-based audit suite for `id_store::namespace_binding_resolution` (Pass 4, run 105855).
//!
//! Audited module: `pkgs/id/crates/id-store/src/namespace_binding_resolution.rs`

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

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

fn pubkey(seed: u8) -> [u8; 32] {
    SigningKey::from_bytes(&[seed; 32])
        .verifying_key()
        .to_bytes()
}

fn signed_binding(
    seed: u8,
    namespace_id: LogicalGraphId,
    components: &[String],
    comparison: BindingComparison,
    target_byte: u8,
    lease_expires_at: u64,
) -> OpenedNamespaceBinding {
    let key = SigningKey::from_bytes(&[seed; 32]);
    NamespaceBinding::new(
        namespace_id,
        components.to_vec(),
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
    fn priority_preserves_collisions_in_canonical_envelope_digest_order(
        ns_byte in any::<u8>(),
        seg in "[a-z0-9]{1,10}",
        target_bytes in prop::collection::btree_set(1u8..=40, 2..=5),
        now in 1u64..=10_000,
    ) {
        let ns = LogicalGraphId::new([ns_byte; 32]);
        let path = vec![seg];
        let query = NamePath::new(path.clone(), ComparisonProfile::Exact).unwrap();
        let expires = now.saturating_add(100);

        let mut forward: Vec<OpenedNamespaceBinding> = target_bytes
            .iter()
            .enumerate()
            .map(|(idx, &tb)| {
                let seed = u8::try_from(idx + 1).unwrap();
                signed_binding(seed, ns, &path, BindingComparison::Exact, tb, expires)
            })
            .collect();
        let mut reversed = forward.clone();
        reversed.reverse();

        let allowed: BTreeSet<[u8; 32]> = (1..=forward.len())
            .map(|idx| pubkey(u8::try_from(idx).unwrap()))
            .collect();

        let up_fwd = [BindingUpstream {
            authority: "primary",
            bindings: &forward,
            authorized_publishers: &allowed,
        }];
        let up_rev = [BindingUpstream {
            authority: "primary",
            bindings: &reversed,
            authorized_publishers: &allowed,
        }];

        let res_fwd = resolve_priority_bindings(&ns, &query, now, &up_fwd).unwrap().unwrap();
        let res_rev = resolve_priority_bindings(&ns, &query, now, &up_rev).unwrap().unwrap();

        prop_assert_eq!(&res_fwd.authority, &"primary");
        prop_assert_eq!(res_fwd.candidates.len(), forward.len());
        prop_assert_eq!(&res_fwd, &res_rev);

        for pair in res_fwd.candidates.windows(2) {
            prop_assert!(
                pair[0].id().content_id().digest() <= pair[1].id().content_id().digest()
            );
        }
        forward.clear();
    }

    #[test]
    fn lease_expiry_boundary_is_half_open_and_foreign_namespace_is_isolated(
        ns_a_byte in 1u8..=100,
        ns_b_byte in 101u8..=200,
        seg in "[a-z]{1,8}",
        expires_at in 2u64..=10_000,
    ) {
        let ns_a = LogicalGraphId::new([ns_a_byte; 32]);
        let ns_b = LogicalGraphId::new([ns_b_byte; 32]);
        let path = vec![seg];
        let query = NamePath::new(path.clone(), ComparisonProfile::Exact).unwrap();
        let allowed = BTreeSet::from([pubkey(1)]);

        let b_a = [signed_binding(1, ns_a, &path, BindingComparison::Exact, 7, expires_at)];
        let up = [BindingUpstream {
            authority: "auth-a",
            bindings: &b_a,
            authorized_publishers: &allowed,
        }];

        // Live strictly before expiry.
        prop_assert!(resolve_priority_bindings(&ns_a, &query, expires_at - 1, &up).unwrap().is_some());
        // Expired at exact boundary and after.
        prop_assert!(resolve_priority_bindings(&ns_a, &query, expires_at, &up).unwrap().is_none());
        prop_assert!(resolve_priority_bindings(&ns_a, &query, expires_at.saturating_add(1), &up).unwrap().is_none());
        // Foreign namespace never matches even while live.
        prop_assert!(resolve_priority_bindings(&ns_b, &query, expires_at - 1, &up).unwrap().is_none());
    }

    #[test]
    fn quorum_caps_one_vote_per_upstream_and_rejects_excess_threshold(
        seg in "[a-z0-9]{1,8}",
        target_byte in 1u8..=50,
        now in 1u64..=5_000,
    ) {
        let ns = LogicalGraphId::new([0x33; 32]);
        let path = vec![seg];
        let query = NamePath::new(path.clone(), ComparisonProfile::Exact).unwrap();
        let exp = now.saturating_add(250);

        // Upstream 1 has two distinct authorized bindings asserting the same target.
        let b1 = signed_binding(1, ns, &path, BindingComparison::Exact, target_byte, exp);
        let b2 = signed_binding(2, ns, &path, BindingComparison::Exact, target_byte, exp + 10);
        let up1_bindings = [b1, b2];
        let up1_allowed = BTreeSet::from([pubkey(1), pubkey(2)]);

        // Upstream 2 has no bindings.
        let up2_bindings: [OpenedNamespaceBinding; 0] = [];
        let up2_allowed = BTreeSet::from([pubkey(3)]);

        let upstreams = [
            BindingUpstream {
                authority: "u1",
                bindings: &up1_bindings,
                authorized_publishers: &up1_allowed,
            },
            BindingUpstream {
                authority: "u2",
                bindings: &up2_bindings,
                authorized_publishers: &up2_allowed,
            },
        ];

        // 2-of-2 quorum must NOT be satisfied by a single upstream with 2 bindings.
        let q2 = QuorumPolicy::new(2).unwrap();
        prop_assert!(resolve_quorum_bindings(&ns, &query, now, &upstreams, q2).unwrap().is_none());

        // 1-of-2 quorum succeeds and returns both candidates from u1.
        let q1 = QuorumPolicy::new(1).unwrap();
        let matched = resolve_quorum_bindings(&ns, &query, now, &upstreams, q1)
            .unwrap()
            .unwrap();
        prop_assert_eq!(matched.target, LogicalObjectId::new([target_byte; 32]));
        prop_assert_eq!(matched.agreeing_authorities, vec!["u1".to_owned()]);
        prop_assert_eq!(matched.candidates.len(), 2);

        // 3-of-2 quorum must fail closed with NameCandidateError::Invalid.
        let q3 = QuorumPolicy::new(3).unwrap();
        prop_assert!(matches!(
            resolve_quorum_bindings(&ns, &query, now, &upstreams, q3),
            Err(NameCandidateError::Invalid(_))
        ));
    }

    #[test]
    fn comparison_profile_never_cross_matches_exact_and_nfkc(
        seg in "[a-z]{1,8}",
        target in 1u8..=50,
        now in 1u64..=5_000,
    ) {
        let ns = LogicalGraphId::new([0x77; 32]);
        let path = vec![seg];
        let exp = now.saturating_add(100);
        let allowed = BTreeSet::from([pubkey(5)]);

        let exact_b = [signed_binding(5, ns, &path, BindingComparison::Exact, target, exp)];
        let fold_b = [signed_binding(5, ns, &path, BindingComparison::NfkcCaseFold, target, exp)];

        let exact_q = NamePath::new(path.clone(), ComparisonProfile::Exact).unwrap();
        let fold_q = NamePath::new(path, ComparisonProfile::NfkcCaseFold).unwrap();

        let up_exact = [BindingUpstream {
            authority: "exact-only",
            bindings: &exact_b,
            authorized_publishers: &allowed,
        }];
        let up_fold = [BindingUpstream {
            authority: "fold-only",
            bindings: &fold_b,
            authorized_publishers: &allowed,
        }];

        prop_assert!(resolve_priority_bindings(&ns, &exact_q, now, &up_exact).unwrap().is_some());
        prop_assert!(resolve_priority_bindings(&ns, &fold_q, now, &up_exact).unwrap().is_none());
        prop_assert!(resolve_priority_bindings(&ns, &fold_q, now, &up_fold).unwrap().is_some());
        prop_assert!(resolve_priority_bindings(&ns, &exact_q, now, &up_fold).unwrap().is_none());
    }
}
