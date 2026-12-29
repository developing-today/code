//! Cross-module property-based tests for `admission_lock` x `embed_coupling`
//! (`id-caps` audit run `2026-12-26T10:13:24Z`).
//!
//! Verifies [`id_caps::admission_lock`] fail-closed negation/scope/cycle rules
//! alongside [`id_caps::embed_coupling`] viewport-vs-data-coupled classification,
//! exfiltration warnings, and uncertified/unannotated admission refusals.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::admission_lock::{
    AdmissionFacts, LockError, LockExpr, LockRef, NoLocks, Verb, evaluate, scope_by_name,
    validate_lock, validate_references,
};
use id_caps::composition_purity::CapabilityProfile;
use id_caps::embed_coupling::{
    CouplingDirection, EmbedChannel, EmbedDisclosure, EmbedKind, EmbedRefusal, evaluate_embed,
    unannotated_names,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

const SCOPE_NAMES: &[&str] = &[
    "join",
    "chat",
    "input",
    "delegate",
    "history",
    "builder",
    "moderator",
];

fn arb_direction() -> impl Strategy<Value = CouplingDirection> {
    prop_oneof![
        Just(CouplingDirection::HostToChild),
        Just(CouplingDirection::ChildToHost),
        Just(CouplingDirection::Both),
    ]
}

fn arb_profile(certified: bool, pure: &[&str], impure: &[&str]) -> CapabilityProfile {
    CapabilityProfile {
        pure: pure.iter().map(|s| (*s).to_owned()).collect(),
        impure: impure.iter().map(|s| (*s).to_owned()).collect(),
        certified,
    }
}

proptest! {
    #[test]
    fn admission_lock_forbids_negating_scope_or_lock_and_honors_implied_scopes(
        scope_idx in 0usize..SCOPE_NAMES.len(),
        held_bits in 0u8..=WorldScopes::all_recognized().bits(),
        has_scope in any::<bool>(),
    ) {
        let sname = SCOPE_NAMES[scope_idx];
        let Some(req_scope) = scope_by_name(sname) else {
            return Err(TestCaseError::fail("known scope name must resolve"));
        };

        let scope_expr = LockExpr::Scope(sname.to_owned());
        prop_assert_eq!(validate_lock(&scope_expr), Ok(()));

        // Negating a subject-presented scope or indirect lock must fail closed.
        let neg_scope = LockExpr::Not(Box::new(scope_expr.clone()));
        prop_assert_eq!(validate_lock(&neg_scope), Err(LockError::NegatedPresentedFact));

        let neg_lock = LockExpr::Not(Box::new(LockExpr::Lock(LockRef {
            domain: "room:stage".to_owned(),
            verb: Verb::Speak,
        })));
        prop_assert_eq!(validate_lock(&neg_lock), Err(LockError::NegatedPresentedFact));

        // AdmissionFacts.scopes are the *effective* scopes of the
        // presented chain: implication (CHAT -> HISTORY) is applied
        // when the facts are built, not inside evaluate.
        let scopes = has_scope
            .then(|| WorldScopes::from_bits(held_bits))
            .flatten()
            .map(|s| s.implied());
        let facts = AdmissionFacts {
            agent: [1; 32],
            keys: BTreeSet::new(),
            roles: BTreeSet::new(),
            tags: BTreeSet::new(),
            members: BTreeSet::new(),
            scopes,
        };
        let decision = evaluate(&scope_expr, &facts, &NoLocks);
        let expected = scopes.is_some_and(|s| s.contains(req_scope));
        prop_assert_eq!(decision.admitted, expected);
    }

    #[test]
    fn embed_coupling_classifies_viewport_vs_data_coupled_and_exfiltration(
        has_channel in any::<bool>(),
        direction in arb_direction(),
        child_has_egress in any::<bool>(),
        channel_name in "[a-z][a-z0-9_]{0,12}",
    ) {
        let host = arb_profile(true, &["layout.self"], &[]);
        let child = if child_has_egress {
            arb_profile(true, &[], &["http.fetch"])
        } else {
            arb_profile(true, &["layout.self"], &[])
        };
        let channels = if has_channel {
            vec![EmbedChannel::new(&channel_name, direction)]
        } else {
            Vec::new()
        };

        let eval = evaluate_embed(&host, &child, &channels, &BTreeSet::new(), &PROVIDER_REGISTRY);
        prop_assert!(eval.admitted());
        prop_assert!(eval.unannotated.is_empty());

        if has_channel {
            prop_assert_eq!(eval.kind, EmbedKind::DataCoupled);
            prop_assert!(matches!(eval.disclosure, EmbedDisclosure::Union { .. }), "expected Union disclosure");
        } else {
            prop_assert_eq!(eval.kind, EmbedKind::ViewportOnly);
            prop_assert!(matches!(eval.disclosure, EmbedDisclosure::Separate { .. }), "expected Separate disclosure");
        }

        let expect_warning = has_channel && direction.carries_host_data() && child_has_egress;
        prop_assert_eq!(!eval.exfiltration_warnings.is_empty(), expect_warning);
        if expect_warning {
            prop_assert_eq!(eval.exfiltration_warnings[0].channel.as_str(), channel_name.as_str());
            prop_assert!(eval.exfiltration_warnings[0].egress_capabilities.contains("http.fetch"));
        }
    }

    #[test]
    fn embed_coupling_refuses_uncertified_or_unwaived_unannotated_providers(
        host_certified in any::<bool>(),
        child_certified in any::<bool>(),
        waive_custom in any::<bool>(),
        custom_cap in "custom\\.[a-z]{3,8}",
    ) {
        let host = arb_profile(host_certified, &["layout.self"], &[]);
        let child = CapabilityProfile {
            pure: BTreeSet::new(),
            impure: BTreeSet::from([custom_cap.clone()]),
            certified: child_certified,
        };
        let waived = if waive_custom {
            BTreeSet::from([custom_cap.clone()])
        } else {
            BTreeSet::new()
        };

        prop_assert!(unannotated_names(&child, &PROVIDER_REGISTRY).contains(&custom_cap));
        let eval = evaluate_embed(&host, &child, &[], &waived, &PROVIDER_REGISTRY);

        let expect_admitted = host_certified && child_certified && waive_custom;
        prop_assert_eq!(eval.admitted(), expect_admitted);
        if !host_certified {
            prop_assert!(
                eval.refusals.contains(&EmbedRefusal::UncertifiedScan {
                    side: "host".to_owned(),
                }),
                "expected UncertifiedScan refusal for host"
            );
        }
        if !child_certified {
            prop_assert!(
                eval.refusals.contains(&EmbedRefusal::UncertifiedScan {
                    side: "child".to_owned(),
                }),
                "expected UncertifiedScan refusal for child"
            );
        }
        if !waive_custom {
            prop_assert!(
                eval.refusals.contains(&EmbedRefusal::UnannotatedProviders {
                    names: BTreeSet::from([custom_cap]),
                }),
                "expected UnannotatedProviders refusal"
            );
        }
    }

    #[test]
    fn admission_lock_cycle_detection_and_tree_metrics(
        domain_a in "room:[a-z]{2,8}",
        domain_b in "parcel:[a-z]{2,8}",
        leaf_count in 1usize..6usize,
    ) {
        let ref_a = LockRef {
            domain: domain_a,
            verb: Verb::Enter,
        };
        let ref_b = LockRef {
            domain: domain_b,
            verb: Verb::Enter,
        };
        let mut store = BTreeMap::new();
        store.insert(ref_a.clone(), LockExpr::Lock(ref_b.clone()));
        store.insert(ref_b, LockExpr::Lock(ref_a.clone()));

        let cycle_res = validate_references(&ref_a, &LockExpr::Lock(ref_a.clone()), &store);
        prop_assert!(matches!(cycle_res, Err(LockError::Cycle(_))));

        // Depth and node count on a flat AllOf of Const leaves.
        let expr = LockExpr::AllOf(vec![LockExpr::Const(true); leaf_count]);
        prop_assert_eq!(expr.depth(), 2);
        prop_assert_eq!(expr.node_count(), 1 + leaf_count);
        prop_assert_eq!(validate_lock(&expr), Ok(()));
    }
}
