//! Cross-module property-based tests for `id_caps::cap_diff` and
//! `id_caps::lock_diff` (run `193758z`, Refs #4403, Refs #25105).

use std::collections::{BTreeMap, BTreeSet};

use id_caps::admission_lock::{AdmissionFacts, DomainLocks, LockExpr, Verb};
use id_caps::cap_class::{
    CLASS_CHAT_READ, CLASS_CHAT_WRITE, CLASS_DEVICE_MICROPHONE, CLASS_DEVICE_MICROPHONE_CAPTURE,
    CLASS_FS_READ_ARBITRARY, CLASS_FS_SANDBOX, CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_PAGE,
    CLASS_LAYOUT_PAGES, CLASS_NET_OUT, CLASS_NONE, CLASS_UNKNOWN, CLASS_WORLD_PRESENCE,
};
use id_caps::cap_diff::{
    compare, covered_by, maximal_classes, message_set, subsumes, uncomputable_diff,
};
use id_caps::lock_diff::{LockChange, LockEffect, assess_effect, diff_locks, lock_or_pass};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

const KNOWN_CLASSES: &[&str] = &[
    CLASS_NONE,
    CLASS_WORLD_PRESENCE,
    CLASS_CHAT_READ,
    CLASS_CHAT_WRITE,
    CLASS_FS_SANDBOX,
    CLASS_FS_READ_ARBITRARY,
    CLASS_DEVICE_MICROPHONE,
    CLASS_DEVICE_MICROPHONE_CAPTURE,
    CLASS_LAYOUT_PAGE,
    CLASS_LAYOUT_PAGES,
    CLASS_LAYOUT_BACKGROUND,
    CLASS_NET_OUT,
    "net.host.example.com",
    "net.host.api.internal",
    CLASS_UNKNOWN,
];

fn arb_class_set() -> impl Strategy<Value = BTreeSet<&'static str>> {
    proptest::collection::btree_set(proptest::sample::select(KNOWN_CLASSES), 0..=8)
}

fn arb_verb() -> impl Strategy<Value = Verb> {
    prop_oneof![
        Just(Verb::Enter),
        Just(Verb::Use),
        Just(Verb::Speak),
        Just(Verb::Build),
        Just(Verb::Delegate),
    ]
}

fn arb_atom_lock() -> impl Strategy<Value = LockExpr> {
    prop_oneof![
        Just(LockExpr::Const(true)),
        Just(LockExpr::Const(false)),
        prop_oneof![
            Just("moderator".to_owned()),
            Just("builder".to_owned()),
            Just("member".to_owned()),
        ]
        .prop_map(LockExpr::Role),
        prop_oneof![Just("muted".to_owned()), Just("verified".to_owned())]
            .prop_map(LockExpr::Tag),
    ]
}

fn arb_lock_expr() -> impl Strategy<Value = LockExpr> {
    prop_oneof![
        arb_atom_lock(),
        arb_atom_lock().prop_map(|e| LockExpr::Not(Box::new(e))),
        proptest::collection::vec(arb_atom_lock(), 0..=3).prop_map(LockExpr::AllOf),
        proptest::collection::vec(arb_atom_lock(), 0..=3).prop_map(LockExpr::AnyOf),
    ]
}

fn arb_domain_locks() -> impl Strategy<Value = DomainLocks> {
    proptest::collection::btree_map(arb_verb(), arb_lock_expr(), 0..=5)
}

fn arb_probe() -> impl Strategy<Value = AdmissionFacts> {
    (
        proptest::collection::btree_set(
            prop_oneof![
                Just("moderator".to_owned()),
                Just("builder".to_owned()),
                Just("member".to_owned()),
            ],
            0..=3,
        ),
        proptest::collection::btree_set(
            prop_oneof![Just("muted".to_owned()), Just("verified".to_owned())],
            0..=2,
        ),
    )
        .prop_map(|(roles, tags)| AdmissionFacts {
            agent: [0u8; 32],
            keys: BTreeSet::new(),
            roles,
            tags,
            members: BTreeSet::new(),
            scopes: None,
        })
}

proptest! {
    #[test]
    fn prop_subsumes_preorder_and_maximal_classes_idempotence(
        classes in arb_class_set(),
        host_suffix in "[a-z0-9.-]{1,16}",
    ) {
        for &c in &classes {
            prop_assert!(subsumes(c, c));
            prop_assert!(subsumes(c, CLASS_NONE));
        }
        let valid_host = format!("net.host.{host_suffix}");
        prop_assert!(subsumes(CLASS_NET_OUT, &valid_host));
        prop_assert!(!subsumes(CLASS_NET_OUT, "net.host."));
        prop_assert!(!subsumes(CLASS_NET_OUT, "net.host.*"));
        prop_assert!(!subsumes(CLASS_NET_OUT, "net.host.bad host"));

        // Known subsumption chains.
        prop_assert!(subsumes(CLASS_FS_READ_ARBITRARY, CLASS_FS_SANDBOX));
        prop_assert!(subsumes(CLASS_DEVICE_MICROPHONE_CAPTURE, CLASS_DEVICE_MICROPHONE));
        prop_assert!(subsumes(CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_PAGES));
        prop_assert!(subsumes(CLASS_LAYOUT_PAGES, CLASS_LAYOUT_PAGE));
        prop_assert!(subsumes(CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_PAGE));

        let max1 = maximal_classes(&classes);
        let max2 = maximal_classes(&max1);
        prop_assert_eq!(&max1, &max2);
        for &c in &classes {
            prop_assert!(covered_by(&max1, c));
        }
    }

    #[test]
    fn prop_cap_diff_compare_silence_monotonicity_and_fail_closed(
        baseline in arb_class_set(),
        extra_baseline in arb_class_set(),
        new_set in arb_class_set(),
    ) {
        let self_diff = compare(&baseline, &baseline);
        prop_assert!(self_diff.is_silent());
        prop_assert!(!self_diff.triggers());
        prop_assert_eq!(self_diff.len(), 0);

        let base_diff = compare(&baseline, &new_set);
        prop_assert_eq!(base_diff.triggers(), !base_diff.is_silent());

        let mut larger_baseline = baseline.clone();
        larger_baseline.extend(extra_baseline);
        let larger_diff = compare(&larger_baseline, &new_set);
        prop_assert!(larger_diff.len() <= base_diff.len());
        for cls in &larger_diff.new_classes {
            prop_assert!(base_diff.contains(cls));
        }

        let uncomp = uncomputable_diff();
        prop_assert!(uncomp.triggers());
        prop_assert!(uncomp.has_unknown());
        prop_assert_eq!(uncomp.len(), 1);

        // Optional capabilities are excluded before computing message_set.
        let mut declared = BTreeSet::new();
        let mut optional = BTreeSet::new();
        for entry in PROVIDER_REGISTRY.entries().iter().take(4) {
            declared.insert(entry.name.to_owned());
            optional.insert(entry.name.to_owned());
        }
        let msgs = message_set(&PROVIDER_REGISTRY, &declared, &optional);
        prop_assert!(msgs.is_empty());
    }

    #[test]
    fn prop_diff_locks_symmetry_and_node_depth_accounting(
        before in arb_domain_locks(),
        after in arb_domain_locks(),
    ) {
        prop_assert!(diff_locks(&before, &before).is_empty());

        let fwd = diff_locks(&before, &after);
        let rev = diff_locks(&after, &before);
        prop_assert_eq!(fwd.len(), rev.len());

        for (f, r) in fwd.iter().zip(rev.iter()) {
            prop_assert_eq!(f.verb(), r.verb());
            match (f, r) {
                (
                    LockChange::Added { nodes: fnodes, depth: fdepth, .. },
                    LockChange::Removed { nodes: rnodes, depth: rdepth, .. },
                )
                | (
                    LockChange::Removed { nodes: fnodes, depth: fdepth, .. },
                    LockChange::Added { nodes: rnodes, depth: rdepth, .. },
                ) => {
                    prop_assert_eq!(fnodes, rnodes);
                    prop_assert_eq!(fdepth, rdepth);
                }
                (
                    LockChange::Changed {
                        before_nodes: fbn,
                        after_nodes: fan,
                        before_depth: fbd,
                        after_depth: fad,
                        ..
                    },
                    LockChange::Changed {
                        before_nodes: rbn,
                        after_nodes: ran,
                        before_depth: rbd,
                        after_depth: rad,
                        ..
                    },
                ) => {
                    prop_assert_eq!(fbn, ran);
                    prop_assert_eq!(fan, rbn);
                    prop_assert_eq!(fbd, rad);
                    prop_assert_eq!(fad, rbd);
                }
                _ => {
                    return Err(TestCaseError::fail("diff_locks forward/reverse variant mismatch"));
                }
            }
        }

        for verb in Verb::ALL {
            let expr = lock_or_pass(&before, verb);
            if let Some(expected) = before.get(&verb) {
                prop_assert_eq!(&expr, expected);
            } else {
                prop_assert_eq!(expr, LockExpr::Const(true));
            }
        }
    }

    #[test]
    fn prop_assess_effect_symmetry_and_cross_module_identity_neutrality(
        before in arb_domain_locks(),
        after in arb_domain_locks(),
        verb in arb_verb(),
        probes in proptest::collection::vec(arb_probe(), 1..=8),
        classes in arb_class_set(),
    ) {
        // Identity transition is always neutral in lock_diff and silent in cap_diff.
        prop_assert_eq!(assess_effect(&before, &before, verb, &probes), LockEffect::Neutral);
        prop_assert!(compare(&classes, &classes).is_silent());

        let fwd = assess_effect(&before, &after, verb, &probes);
        let rev = assess_effect(&after, &before, verb, &probes);
        let expected_rev = match fwd {
            LockEffect::Widens => LockEffect::Narrows,
            LockEffect::Narrows => LockEffect::Widens,
            LockEffect::Mixed => LockEffect::Mixed,
            LockEffect::Neutral => LockEffect::Neutral,
        };
        prop_assert_eq!(rev, expected_rev);

        // Adding a lock where none existed can never widen; removing one can never narrow.
        let empty: DomainLocks = BTreeMap::new();
        let adding = assess_effect(&empty, &after, verb, &probes);
        prop_assert!(!adding.is_widening());
        let removing = assess_effect(&before, &empty, verb, &probes);
        prop_assert!(!removing.is_narrowing());
    }
}
