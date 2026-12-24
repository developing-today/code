//! Cross-module property-based tests for `admission_lock`, `lock_diff`, and `cap_diff`.
//!
//! Run 51 (`20261224-080210z`), Refs #20785, Refs #4403.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use id_caps::admission_lock::{
    AdmissionFacts, DomainLocks, LockError, LockExpr, LockRef, MAX_INDIRECT_HOPS, NoLocks, Verb,
    evaluate, scope_by_name, validate_lock, validate_references, validate_stored_lock,
};
use id_caps::cap_class::{
    CLASS_CHAT_READ, CLASS_CHAT_WRITE, CLASS_DEVICE_KEYBOARD, CLASS_DEVICE_MICROPHONE,
    CLASS_DEVICE_MICROPHONE_CAPTURE, CLASS_DEVICE_SCREEN, CLASS_FS_READ_ARBITRARY,
    CLASS_FS_SANDBOX, CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_PAGE, CLASS_LAYOUT_PAGES,
    CLASS_NET_OUT, CLASS_NONE, CLASS_UNKNOWN, CLASS_WORLD_PRESENCE,
};
use id_caps::cap_diff::{
    compare, covered_by, maximal_classes, message_set, subsumes, uncomputable_diff,
};
use id_caps::lock_diff::{LockChange, LockEffect, assess_effect, diff_locks, lock_or_pass};
use id_caps::world_caps::PROVIDER_REGISTRY;
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

const ROLES: [&str; 4] = ["moderator", "builder", "guest", "host"];
const TAGS: [&str; 4] = ["muted", "verified", "banned", "vip"];
const SCOPE_NAMES: [&str; 7] = [
    "join",
    "chat",
    "input",
    "delegate",
    "history",
    "builder",
    "moderator",
];

fn arb_verb() -> impl Strategy<Value = Verb> {
    prop::sample::select(Verb::ALL.to_vec())
}

fn arb_world_held_atom() -> impl Strategy<Value = LockExpr> {
    prop_oneof![
        prop::sample::select(ROLES.to_vec()).prop_map(|r| LockExpr::Role(r.to_owned())),
        prop::sample::select(TAGS.to_vec()).prop_map(|t| LockExpr::Tag(t.to_owned())),
        any::<bool>().prop_map(LockExpr::Const),
    ]
}

fn arb_valid_lock_expr() -> impl Strategy<Value = LockExpr> {
    let leaf = prop_oneof![
        arb_world_held_atom(),
        prop::sample::select(SCOPE_NAMES.to_vec()).prop_map(|s| LockExpr::Scope(s.to_owned())),
        arb_world_held_atom().prop_map(|a| LockExpr::Not(Box::new(a))),
    ];
    prop_oneof![
        leaf.clone(),
        prop::collection::vec(leaf.clone(), 0..=4).prop_map(LockExpr::AllOf),
        prop::collection::vec(leaf, 0..=4).prop_map(LockExpr::AnyOf),
    ]
}

fn arb_domain_locks() -> impl Strategy<Value = DomainLocks> {
    prop::collection::btree_map(arb_verb(), arb_valid_lock_expr(), 0..=5)
}

fn arb_world_scopes() -> impl Strategy<Value = Option<WorldScopes>> {
    prop_oneof![
        Just(None),
        prop::collection::vec(prop::sample::select(SCOPE_NAMES.to_vec()), 0..=7).prop_map(
            |names| {
                let mut acc = WorldScopes::EMPTY;
                for name in names {
                    if let Some(s) = scope_by_name(name) {
                        acc = acc.union(s);
                    }
                }
                Some(acc)
            }
        ),
    ]
}

fn arb_facts() -> impl Strategy<Value = AdmissionFacts> {
    (
        prop::collection::btree_set(
            prop::sample::select(ROLES.to_vec()).prop_map(ToOwned::to_owned),
            0..=4,
        ),
        prop::collection::btree_set(
            prop::sample::select(TAGS.to_vec()).prop_map(ToOwned::to_owned),
            0..=4,
        ),
        arb_world_scopes(),
    )
        .prop_map(|(roles, tags, scopes)| AdmissionFacts {
            agent: [0u8; 32],
            keys: BTreeSet::new(),
            roles,
            tags,
            members: BTreeSet::new(),
            scopes,
        })
}

fn verb_scope_name(verb: Verb) -> &'static str {
    match verb {
        Verb::Enter => "join",
        Verb::Use => "input",
        Verb::Speak => "chat",
        Verb::Build => "builder",
        Verb::Delegate => "delegate",
    }
}

fn invert_effect(effect: LockEffect) -> LockEffect {
    match effect {
        LockEffect::Widens => LockEffect::Narrows,
        LockEffect::Narrows => LockEffect::Widens,
        LockEffect::Mixed => LockEffect::Mixed,
        LockEffect::Neutral => LockEffect::Neutral,
    }
}

proptest! {
    #[test]
    fn prop_lock_diff_and_effect_symmetry_over_admission_locks(
        before in arb_domain_locks(),
        after in arb_domain_locks(),
        probes in prop::collection::vec(arb_facts(), 0..=12),
    ) {
        // Every generated lock must pass validation.
        for lock in before.values().chain(after.values()) {
            prop_assert!(validate_lock(lock).is_ok());
            prop_assert!(validate_stored_lock(lock).is_ok());
        }

        // Reflexivity of diff_locks.
        prop_assert!(diff_locks(&before, &before).is_empty());

        let fwd = diff_locks(&before, &after);
        let rev = diff_locks(&after, &before);
        prop_assert_eq!(fwd.len(), rev.len());

        // Verb order is strictly ascending in diff_locks output.
        for pair in fwd.windows(2) {
            prop_assert!(pair[0].verb() < pair[1].verb());
        }

        // Exact Added <-> Removed and Changed swap symmetry.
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
                _ => prop_assert!(false, "asymmetric LockChange pair: {f:?} vs {r:?}"),
            }
        }

        // Antisymmetry of assess_effect and consistency with lock_or_pass.
        for verb in Verb::ALL {
            let eff_fwd = assess_effect(&before, &after, verb, &probes);
            let eff_rev = assess_effect(&after, &before, verb, &probes);
            prop_assert_eq!(eff_fwd, invert_effect(eff_rev));
            prop_assert_eq!(assess_effect(&before, &before, verb, &probes), LockEffect::Neutral);

            let eff_before = lock_or_pass(&before, verb);
            let eff_after = lock_or_pass(&after, verb);
            let mut saw_widen = false;
            let mut saw_narrow = false;
            for probe in &probes {
                let b_ok = evaluate(&eff_before, probe, &NoLocks).admitted;
                let a_ok = evaluate(&eff_after, probe, &NoLocks).admitted;
                if !b_ok && a_ok {
                    saw_widen = true;
                } else if b_ok && !a_ok {
                    saw_narrow = true;
                }
            }
            let expected = match (saw_widen, saw_narrow) {
                (true, true) => LockEffect::Mixed,
                (true, false) => LockEffect::Widens,
                (false, true) => LockEffect::Narrows,
                (false, false) => LockEffect::Neutral,
            };
            prop_assert_eq!(eff_fwd, expected);
        }
    }

    #[test]
    fn prop_lock_scope_monotone_and_negated_presented_fact_refused(
        verb in arb_verb(),
        extra_scope_idx in 0usize..7,
        base_facts in arb_facts(),
    ) {
        let sname = verb_scope_name(verb);
        prop_assert_eq!(scope_by_name(sname), Some(verb.scope()));

        let scope_lock = LockExpr::Scope(sname.to_owned());
        prop_assert!(validate_lock(&scope_lock).is_ok());

        // Monotonicity: adding a scope bit never turns an admitted Scope lock into a refusal.
        let before_ok = evaluate(&scope_lock, &base_facts, &NoLocks).admitted;
        let mut widened = base_facts;
        let extra = scope_by_name(SCOPE_NAMES[extra_scope_idx]).unwrap_or(WorldScopes::EMPTY);
        widened.scopes = Some(widened.scopes.unwrap_or(WorldScopes::EMPTY).union(extra));
        let after_ok = evaluate(&scope_lock, &widened, &NoLocks).admitted;
        if before_ok {
            prop_assert!(after_ok);
        }

        // Negating Scope or indirect Lock (even nested under AllOf) must be refused.
        let neg_scope = LockExpr::Not(Box::new(LockExpr::AllOf(vec![
            LockExpr::Const(true),
            scope_lock,
        ])));
        let err_scope = validate_lock(&neg_scope);
        prop_assert_eq!(err_scope, Err(LockError::NegatedPresentedFact));
        prop_assert_eq!(validate_stored_lock(&neg_scope), Err(LockError::NegatedPresentedFact));
        prop_assert_eq!(LockError::NegatedPresentedFact.code(), "lock.negated_presented_fact");

        let neg_indirect = LockExpr::Not(Box::new(LockExpr::Lock(LockRef {
            domain: "room:stage".to_owned(),
            verb,
        })));
        prop_assert_eq!(validate_lock(&neg_indirect), Err(LockError::NegatedPresentedFact));
    }

    #[test]
    fn prop_indirect_lock_chain_hops_and_cycle_fail_closed(
        chain_len in 1usize..=6,
        leaf_admits in any::<bool>(),
        verb in arb_verb(),
    ) {
        let mut resolver: BTreeMap<LockRef, LockExpr> = BTreeMap::new();
        for idx in 1..chain_len {
            let cur = LockRef {
                domain: format!("room:hop{idx}"),
                verb,
            };
            let next = LockRef {
                domain: format!("room:hop{}", idx + 1),
                verb,
            };
            resolver.insert(cur, LockExpr::Lock(next));
        }
        resolver.insert(
            LockRef {
                domain: format!("room:hop{chain_len}"),
                verb,
            },
            LockExpr::Const(leaf_admits),
        );

        let root_ref = LockRef {
            domain: "world".to_owned(),
            verb,
        };
        let root_lock = LockExpr::Lock(LockRef {
            domain: "room:hop1".to_owned(),
            verb,
        });
        let facts = AdmissionFacts::default();

        if chain_len <= MAX_INDIRECT_HOPS {
            prop_assert!(validate_references(&root_ref, &root_lock, &resolver).is_ok());
            prop_assert_eq!(evaluate(&root_lock, &facts, &resolver).admitted, leaf_admits);
        } else {
            prop_assert_eq!(
                validate_references(&root_ref, &root_lock, &resolver),
                Err(LockError::TooManyHops)
            );
            // Fail-closed at evaluation time when exceeding MAX_INDIRECT_HOPS.
            prop_assert!(!evaluate(&root_lock, &facts, &resolver).admitted);
        }

        // Introduce a back-edge from the last hop to root_ref when within hop limit -> Cycle.
        if chain_len <= MAX_INDIRECT_HOPS {
            let mut cyclic = resolver;
            cyclic.insert(
                LockRef {
                    domain: format!("room:hop{chain_len}"),
                    verb,
                },
                LockExpr::Lock(root_ref.clone()),
            );
            prop_assert_eq!(
                validate_references(&root_ref, &root_lock, &cyclic),
                Err(LockError::Cycle(root_ref))
            );
        }
    }

    #[test]
    fn prop_cap_diff_subsumption_lattice_and_idempotence(
        subset_mask in 0u32..(1u32 << 13),
        host_slug in "[a-z0-9]{1,8}",
    ) {
        let pool: [&str; 13] = [
            CLASS_NONE,
            CLASS_WORLD_PRESENCE,
            CLASS_CHAT_READ,
            CLASS_CHAT_WRITE,
            CLASS_DEVICE_KEYBOARD,
            CLASS_DEVICE_SCREEN,
            CLASS_DEVICE_MICROPHONE,
            CLASS_DEVICE_MICROPHONE_CAPTURE,
            CLASS_FS_SANDBOX,
            CLASS_FS_READ_ARBITRARY,
            CLASS_LAYOUT_PAGE,
            CLASS_LAYOUT_PAGES,
            CLASS_LAYOUT_BACKGROUND,
        ];
        let host_class = format!("net.host.{host_slug}");
        let mut classes: BTreeSet<&str> = BTreeSet::new();
        for (bit, &cls) in pool.iter().enumerate() {
            if (subset_mask & (1u32 << bit)) != 0 {
                classes.insert(cls);
            }
        }
        if (subset_mask & 1) == 0 {
            classes.insert(host_class.as_str());
        }
        if (subset_mask & 2) != 0 {
            classes.insert(CLASS_NET_OUT);
        }
        if (subset_mask & 4) != 0 {
            classes.insert(CLASS_UNKNOWN);
        }

        // Reflexivity & bottom element.
        for &c in &classes {
            prop_assert!(subsumes(c, c));
            prop_assert!(subsumes(c, CLASS_NONE));
        }

        // Declared ladder & host subsumption facts.
        prop_assert!(subsumes(CLASS_NET_OUT, host_class.as_str()));
        prop_assert!(!subsumes(host_class.as_str(), CLASS_NET_OUT));
        prop_assert!(subsumes(CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_PAGE));
        prop_assert!(!subsumes(CLASS_LAYOUT_PAGE, CLASS_LAYOUT_BACKGROUND));

        // CLASS_UNKNOWN is isolated (subsumed only by itself, subsumes only itself and cap.none).
        for &c in &pool {
            if c != CLASS_NONE {
                prop_assert!(!subsumes(c, CLASS_UNKNOWN));
                prop_assert!(!subsumes(CLASS_UNKNOWN, c));
            }
        }

        // maximal_classes is idempotent, covers every original class, and self-compare never triggers.
        let max1 = maximal_classes(&classes);
        let max2 = maximal_classes(&max1);
        prop_assert_eq!(&max1, &max2);
        for &c in &classes {
            prop_assert!(covered_by(&max1, c));
        }
        let self_diff = compare(&max1, &max1);
        prop_assert!(!self_diff.triggers());
        prop_assert!(self_diff.new_classes.is_empty());
    }

    #[test]
    fn prop_cap_diff_message_set_optional_exclusion_and_monotone_baseline(
        base_indices in prop::collection::vec(0usize..64, 0..=8),
        extra_indices in prop::collection::vec(0usize..64, 0..=8),
        opt_indices in prop::collection::vec(0usize..64, 0..=6),
    ) {
        let entries = PROVIDER_REGISTRY.entries();
        let pick = |indices: &[usize]| -> BTreeSet<String> {
            indices
                .iter()
                .filter_map(|&i| entries.get(i % entries.len()).map(|e| e.name.to_owned()))
                .collect()
        };

        let base_decl = pick(&base_indices);
        let extra_decl = pick(&extra_indices);
        let optional = pick(&opt_indices);

        let mut union_decl = base_decl.clone();
        union_decl.extend(extra_decl.iter().cloned());

        // Optional capabilities are excluded before class computation.
        let msg_base = message_set(&PROVIDER_REGISTRY, &base_decl, &optional);
        let msg_with_opt = message_set(&PROVIDER_REGISTRY, &union_decl, &optional);
        let mut opt_plus_extra = optional.clone();
        opt_plus_extra.extend(extra_decl.iter().cloned());
        let msg_extra_optional = message_set(&PROVIDER_REGISTRY, &union_decl, &opt_plus_extra);
        for c in &msg_extra_optional {
            prop_assert!(covered_by(&msg_base, c));
        }
        prop_assert!(!compare(&msg_base, &msg_extra_optional).triggers());

        // Enlarging baseline monotonically reduces (never expands) triggered new_classes.
        let diff_small_base = compare(&msg_base, &msg_with_opt);
        let diff_large_base = compare(&msg_with_opt, &msg_with_opt);
        prop_assert!(!diff_large_base.triggers());
        prop_assert!(diff_large_base.new_classes.len() <= diff_small_base.new_classes.len());

        // uncomputable_diff always fails closed with CLASS_UNKNOWN.
        let uncomp = uncomputable_diff();
        prop_assert!(uncomp.triggers());
        prop_assert_eq!(uncomp.new_classes, vec![CLASS_UNKNOWN.to_owned()]);
    }
}
