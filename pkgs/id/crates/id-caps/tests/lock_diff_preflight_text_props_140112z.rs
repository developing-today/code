//! Property-based tests for `lock_diff` structural diffing/effect classification
//! and `preflight_text` deterministic bounded rendering (run `140112z`).
//!
//! Refs #4403, #25105.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::admission_lock::{AdmissionFacts, DomainLocks, LockExpr, Verb};
use id_caps::cap_agreement::PreflightRefusal;
use id_caps::cap_expr::{ShortfallNode, ShortfallReason};
use id_caps::lock_diff::{LockChange, LockEffect, assess_effect, diff_locks, lock_or_pass};
use id_caps::preflight::{DeclaredSide, OfferedSide, ScannedSide, preflight};
use id_caps::preflight_text::{render_compatibility, render_refusal};
use proptest::prelude::*;

fn facts_with_role(role: &str) -> AdmissionFacts {
    let mut roles = BTreeSet::new();
    if !role.is_empty() {
        roles.insert(role.to_owned());
    }
    AdmissionFacts {
        agent: [1; 32],
        keys: BTreeSet::new(),
        roles,
        tags: BTreeSet::new(),
        members: BTreeSet::new(),
        scopes: None,
    }
}

proptest! {
    #[test]
    fn diff_locks_is_empty_for_identical_sets_and_symmetric_for_add_remove(
        verb_idx in 0usize..Verb::ALL.len(),
        role in "[a-z][a-z0-9_-]{1,12}",
    ) {
        let verb = Verb::ALL[verb_idx];
        let empty: DomainLocks = BTreeMap::new();
        let mut with_role: DomainLocks = BTreeMap::new();
        let expr = LockExpr::Role(role);
        with_role.insert(verb, expr.clone());

        prop_assert!(diff_locks(&empty, &empty).is_empty());
        prop_assert!(diff_locks(&with_role, &with_role).is_empty());

        let added = diff_locks(&empty, &with_role);
        prop_assert_eq!(added.len(), 1);
        prop_assert!(added[0].is_added());
        prop_assert_eq!(added[0].verb(), verb);
        prop_assert_eq!(added[0].before_nodes(), None);
        prop_assert_eq!(added[0].after_nodes(), Some(expr.node_count()));
        prop_assert_eq!(added[0].kind_name(), "added");

        let removed = diff_locks(&with_role, &empty);
        prop_assert_eq!(removed.len(), 1);
        prop_assert!(removed[0].is_removed());
        prop_assert_eq!(removed[0].verb(), verb);
        prop_assert_eq!(removed[0].before_nodes(), Some(expr.node_count()));
        prop_assert_eq!(removed[0].after_nodes(), None);
        prop_assert_eq!(removed[0].kind_name(), "removed");

        prop_assert_eq!(lock_or_pass(&empty, verb), LockExpr::Const(true));
        prop_assert_eq!(lock_or_pass(&with_role, verb), expr);
    }

    #[test]
    fn assess_effect_classifies_narrowing_widening_and_mixed_accurately(
        verb_idx in 0usize..Verb::ALL.len(),
        role_a in "[a-z]{2,8}",
        role_b in "[a-z]{2,8}",
    ) {
        prop_assume!(role_a != role_b);
        let verb = Verb::ALL[verb_idx];
        let mut set_a: DomainLocks = BTreeMap::new();
        let mut set_b: DomainLocks = BTreeMap::new();
        let mut set_both: DomainLocks = BTreeMap::new();

        set_a.insert(verb, LockExpr::Role(role_a.clone()));
        set_b.insert(verb, LockExpr::Role(role_b.clone()));
        set_both.insert(
            verb,
            LockExpr::AnyOf(vec![LockExpr::Role(role_a.clone()), LockExpr::Role(role_b.clone())]),
        );

        let probes = vec![facts_with_role(&role_a), facts_with_role(&role_b), facts_with_role("")];

        // Identical lock set is always Neutral.
        let same = assess_effect(&set_a, &set_a, verb, &probes);
        prop_assert_eq!(same, LockEffect::Neutral);
        prop_assert!(same.is_neutral());
        prop_assert_eq!(same.as_str(), "neutral");

        // Replacing Role(a) with AnyOf(a, b) strictly widens.
        let widens = assess_effect(&set_a, &set_both, verb, &probes);
        prop_assert_eq!(widens, LockEffect::Widens);
        prop_assert!(widens.is_widening());
        prop_assert!(!widens.is_narrowing());

        // Replacing AnyOf(a, b) with Role(a) strictly narrows.
        let narrows = assess_effect(&set_both, &set_a, verb, &probes);
        prop_assert_eq!(narrows, LockEffect::Narrows);
        prop_assert!(narrows.is_narrowing());
        prop_assert!(!narrows.is_widening());

        // Swapping disjoint roles a -> b is Mixed.
        let mixed = assess_effect(&set_a, &set_b, verb, &probes);
        prop_assert_eq!(mixed, LockEffect::Mixed);
        prop_assert!(mixed.is_widening());
        prop_assert!(mixed.is_narrowing());

        // Structural diff reports Changed.
        let changes = diff_locks(&set_a, &set_b);
        prop_assert_eq!(changes.len(), 1);
        prop_assert!(matches!(changes[0], LockChange::Changed { .. }));
        prop_assert!(changes[0].is_changed());
    }

    #[test]
    fn render_compatibility_is_order_independent_and_line_bounded(
        caps in prop::collection::btree_set("[a-z]{1,6}\\.[a-z]{1,6}", 0..8),
        certified in any::<bool>(),
    ) {
        let declared = DeclaredSide {
            capabilities: caps.clone(),
            components: BTreeSet::new(),
        };
        let scanned = ScannedSide {
            capabilities: caps.clone(),
            certified,
        };
        let offered = OfferedSide {
            capabilities: caps,
            components: BTreeSet::new(),
        };

        let report = preflight(&declared, &scanned, &offered);
        let rendered = render_compatibility(&report);
        let mut reversed = report.clone();
        reversed.disagreements.reverse();
        prop_assert_eq!(&rendered, &render_compatibility(&reversed));

        if report.passes() {
            prop_assert!(rendered.starts_with("Capability compatibility passed.\n"));
        } else {
            prop_assert!(rendered.starts_with("Capability compatibility blocked.\n"));
        }
        // Header + at most 128 body lines + optional omission line.
        prop_assert!(rendered.lines().count() <= 130);
    }

    #[test]
    fn render_refusal_escapes_control_chars_and_bounds_line_count(
        evil_cap in "[^\0]{1,140}",
        count in 1usize..160,
    ) {
        let children: Vec<ShortfallNode> = (0..count)
            .map(|i| ShortfallNode::Atom {
                cap: format!("{evil_cap}-{i}"),
                param: None,
                reason: ShortfallReason::NotOffered,
                detail: "internal".to_owned(),
            })
            .collect();
        let refusal = PreflightRefusal {
            world_id: "w".to_owned(),
            release_digest: "d".to_owned(),
            client_platform: "p".to_owned(),
            shortfall: Some(ShortfallNode::AllOf(children)),
            remediations: Vec::new(),
            unsupported_specializations: Vec::new(),
            scanned_uncertified: false,
            scanned_exceeds_declared: BTreeSet::new(),
            scanned_not_granted: BTreeSet::new(),
        };
        let out = render_refusal(&refusal);
        prop_assert!(out.lines().count() <= 130);
        prop_assert!(!out.contains('\r'), "rendered text must escape CR controls");
    }
}
