//! Property-based tests for `id_store::namespace_binding_resolution` (Refs #4405, Refs #20785).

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

fn signer_vk(seed: u8) -> [u8; 32] {
    SigningKey::from_bytes(&[seed; 32])
        .verifying_key()
        .to_bytes()
}

fn make_binding(
    seed: u8,
    namespace_id: LogicalGraphId,
    path: &[&str],
    comparison: BindingComparison,
    target: u8,
    expires_at: u64,
) -> OpenedNamespaceBinding {
    let key = SigningKey::from_bytes(&[seed; 32]);
    NamespaceBinding::new(
        namespace_id,
        path.iter().map(|part| (*part).to_owned()).collect(),
        comparison,
        LogicalObjectId::new([target; 32]),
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

    #[test]
    fn priority_resolution_respects_authority_order_lease_and_allowlist(
        now in 1u64..=1000,
        u1_live in any::<bool>(),
        u1_auth in any::<bool>(),
        u2_live in any::<bool>(),
        u2_auth in any::<bool>(),
        target1 in 1u8..=10,
        target2 in 11u8..=20,
    ) {
        let ns = LogicalGraphId::new([0x42; 32]);
        let query = NamePath::new(vec!["docs".to_owned(), "home".to_owned()], ComparisonProfile::Exact).unwrap();

        let exp1 = if u1_live { now.saturating_add(10) } else { now };
        let exp2 = if u2_live { now.saturating_add(10) } else { now };

        let b1 = make_binding(1, ns, &["docs", "home"], BindingComparison::Exact, target1, exp1);
        let b2 = make_binding(2, ns, &["docs", "home"], BindingComparison::Exact, target2, exp2);

        let auth1: BTreeSet<[u8; 32]> = if u1_auth {
            BTreeSet::from([signer_vk(1)])
        } else {
            BTreeSet::new()
        };
        let auth2: BTreeSet<[u8; 32]> = if u2_auth {
            BTreeSet::from([signer_vk(2)])
        } else {
            BTreeSet::new()
        };

        let bindings1 = vec![b1.clone()];
        let bindings2 = vec![b2.clone()];
        let upstreams = [
            BindingUpstream {
                authority: "primary",
                bindings: &bindings1,
                authorized_publishers: &auth1,
            },
            BindingUpstream {
                authority: "secondary",
                bindings: &bindings2,
                authorized_publishers: &auth2,
            },
        ];

        let res = resolve_priority_bindings(&ns, &query, now, &upstreams).unwrap();
        match (u1_live && u1_auth, u2_live && u2_auth) {
            (true, _) => {
                let m = res.unwrap();
                prop_assert_eq!(m.authority, "primary");
                prop_assert_eq!(m.candidates, vec![b1]);
            }
            (false, true) => {
                let m = res.unwrap();
                prop_assert_eq!(m.authority, "secondary");
                prop_assert_eq!(m.candidates, vec![b2]);
            }
            (false, false) => {
                prop_assert!(res.is_none());
            }
        }
    }

    #[test]
    fn quorum_resolution_rejects_oversized_quorum_and_deduplicates_per_upstream_votes(
        target in 1u8..=50,
        u2_agrees in any::<bool>(),
        extra_copies in 1usize..=4,
    ) {
        let ns = LogicalGraphId::new([0x77; 32]);
        let query = NamePath::new(vec!["App".to_owned()], ComparisonProfile::NfkcCaseFold).unwrap();
        let now = 50u64;

        // Upstream 1 submits multiple bindings for the same target; it must still count as 1 vote.
        let mut b1 = Vec::new();
        for i in 0..extra_copies {
            b1.push(make_binding(
                10 + (i as u8),
                ns,
                &["app"],
                BindingComparison::NfkcCaseFold,
                target,
                now + 100,
            ));
        }
        let auth1: BTreeSet<[u8; 32]> = (0..extra_copies).map(|i| signer_vk(10 + (i as u8))).collect();

        let u2_target = if u2_agrees { target } else { target.wrapping_add(1).max(1) };
        prop_assume!(u2_agrees || u2_target != target);
        let b2 = vec![make_binding(
            99,
            ns,
            &["APP"],
            BindingComparison::NfkcCaseFold,
            u2_target,
            now + 100,
        )];
        let auth2 = BTreeSet::from([signer_vk(99)]);

        let upstreams = [
            BindingUpstream {
                authority: "u1",
                bindings: &b1,
                authorized_publishers: &auth1,
            },
            BindingUpstream {
                authority: "u2",
                bindings: &b2,
                authorized_publishers: &auth2,
            },
        ];

        // Quorum > configured upstreams must fail with Invalid.
        let too_large = QuorumPolicy::new(3).unwrap();
        let err = resolve_quorum_bindings(&ns, &query, now, &upstreams, too_large).unwrap_err();
        prop_assert!(matches!(err, NameCandidateError::Invalid(_)));

        // Quorum of 2 succeeds iff u2 agrees with u1's target (u1's extra copies cannot reach quorum alone).
        let quorum2 = QuorumPolicy::new(2).unwrap();
        let res = resolve_quorum_bindings(&ns, &query, now, &upstreams, quorum2).unwrap();
        if u2_agrees {
            let m = res.unwrap();
            prop_assert_eq!(m.target, LogicalObjectId::new([target; 32]));
            prop_assert_eq!(m.agreeing_authorities, vec!["u1".to_owned(), "u2".to_owned()]);
            prop_assert_eq!(m.candidates.len(), extra_copies + 1);
        } else {
            prop_assert!(res.is_none());
        }
    }
}
