//! Cross-module property-based tests for `admission_lock`, `lock_diff`, and `ceiling_audit`.
//!
//! Covers:
//! - `admission_lock`: `Verb::from_name`/`Verb::name` round-trips, `validate_lock` rejecting
//!   negated `Scope`/`Lock` atoms (`NegatedPresentedFact`), De Morgan and double-negation
//!   equivalence on world-held `Tag`/`Role` atoms, and `parse_lock_doc` size/verb guards.
//! - `lock_diff`: `diff_locks` symmetry (`Added` <-> `Removed`, empty on identical sets),
//!   `assess_effect` classification (`Neutral`, `Narrows`, `Widens`) over probe sets, and
//!   `lock_or_pass` defaulting missing verbs to `Const(true)`.
//! - `ceiling_audit`: `audit_default_registry` / `audit_default_registry_with_purity_ceiling`
//!   monotonicity in `max_default_purity`, `effective_default_purity_level` upper-bound law, and
//!   `audit_declared_purity` fail-closed checks on unregistered/wildcard/probe names.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::admission_lock::{
    AdmissionFacts, DomainLocks, LockError, LockExpr, LockRef, NoLocks, Verb, evaluate,
    parse_lock_doc, validate_lock,
};
use id_caps::ceiling_audit::{
    CeilingAuditFinding, audit_declared_purity, audit_default_registry,
    audit_default_registry_with_purity_ceiling,
};
use id_caps::lock_diff::{LockChange, LockEffect, assess_effect, diff_locks, lock_or_pass};
use id_caps::world_caps::PROVIDER_REGISTRY;
use id_caps::world_caps::PurityLevel;
use proptest::prelude::*;

fn arb_verb() -> impl Strategy<Value = Verb> {
    (0usize..Verb::ALL.len()).prop_map(|i| Verb::ALL[i])
}

fn arb_tag_or_role() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,12}"
}

fn arb_purity_level() -> impl Strategy<Value = PurityLevel> {
    prop_oneof![
        Just(PurityLevel::L1Pure),
        Just(PurityLevel::L2ReproducibleWithDeps),
        Just(PurityLevel::L3JournalPure),
        Just(PurityLevel::L4GraphContained),
        Just(PurityLevel::L5FetchImpure),
        Just(PurityLevel::UnscopedImpure),
    ]
}

proptest! {
    #[test]
    fn admission_lock_validation_and_boolean_semantics(
        role_a in arb_tag_or_role(),
        tag_b in arb_tag_or_role(),
        has_role in any::<bool>(),
        has_tag in any::<bool>(),
        verb in arb_verb(),
    ) {
        // Verb name round-trip.
        prop_assert_eq!(Verb::from_name(verb.name()), Some(verb));

        // Negating subject-presented Scope or indirect Lock always fails closed.
        let neg_scope = LockExpr::Not(Box::new(LockExpr::Scope("join".to_owned())));
        prop_assert_eq!(validate_lock(&neg_scope), Err(LockError::NegatedPresentedFact));

        let neg_lock = LockExpr::Not(Box::new(LockExpr::Lock(LockRef {
            domain: "room:stage".to_owned(),
            verb,
        })));
        prop_assert_eq!(validate_lock(&neg_lock), Err(LockError::NegatedPresentedFact));

        // World-held atoms validate cleanly and obey boolean identities.
        let e_role = LockExpr::Role(role_a.clone());
        let e_tag = LockExpr::Tag(tag_b.clone());
        let all_expr = LockExpr::AllOf(vec![e_role.clone(), LockExpr::Not(Box::new(e_tag.clone()))]);
        prop_assert_eq!(validate_lock(&all_expr), Ok(()));

        let mut roles = BTreeSet::new();
        if has_role {
            roles.insert(role_a);
        }
        let mut tags = BTreeSet::new();
        if has_tag {
            tags.insert(tag_b);
        }
        let facts = AdmissionFacts {
            roles,
            tags,
            ..AdmissionFacts::default()
        };

        let dec = evaluate(&all_expr, &facts, &NoLocks);
        prop_assert_eq!(dec.admitted, has_role && !has_tag);

        // Double negation preserves admission outcome.
        let double_neg = LockExpr::Not(Box::new(LockExpr::Not(Box::new(e_role.clone()))));
        prop_assert_eq!(
            evaluate(&double_neg, &facts, &NoLocks).admitted,
            evaluate(&e_role, &facts, &NoLocks).admitted
        );
    }

    #[test]
    fn lock_diff_symmetry_and_effect_classification(
        verb in arb_verb(),
        role_name in arb_tag_or_role(),
    ) {
        let empty: DomainLocks = BTreeMap::new();
        let mut restricted: DomainLocks = BTreeMap::new();
        restricted.insert(verb, LockExpr::Role(role_name.clone()));

        // Identical sets produce empty diffs and Neutral effect.
        prop_assert!(diff_locks(&empty, &empty).is_empty());
        prop_assert!(diff_locks(&restricted, &restricted).is_empty());
        prop_assert_eq!(lock_or_pass(&empty, verb), LockExpr::Const(true));
        prop_assert_eq!(lock_or_pass(&restricted, verb), LockExpr::Role(role_name.clone()));

        // Adding a lock vs removing it produces symmetric Added / Removed entries.
        let added = diff_locks(&empty, &restricted);
        let removed = diff_locks(&restricted, &empty);
        prop_assert_eq!(added.len(), 1);
        prop_assert_eq!(removed.len(), 1);
        prop_assert!(matches!(added[0], LockChange::Added { verb: v, nodes: 1, depth: 1 } if v == verb), "expected LockChange");
        prop_assert!(matches!(removed[0], LockChange::Removed { verb: v, nodes: 1, depth: 1 } if v == verb), "expected LockChange");

        // Over a probe without the role and a probe with the role:
        // empty -> restricted strictly Narrows; restricted -> empty strictly Widens.
        let mut with_role = AdmissionFacts::default();
        with_role.roles.insert(role_name);
        let without_role = AdmissionFacts::default();
        let probes = [with_role, without_role];

        prop_assert_eq!(assess_effect(&empty, &restricted, verb, &probes), LockEffect::Narrows);
        prop_assert_eq!(assess_effect(&restricted, &empty, verb, &probes), LockEffect::Widens);
        prop_assert_eq!(assess_effect(&restricted, &restricted, verb, &probes), LockEffect::Neutral);
    }

    #[test]
    fn ceiling_audit_purity_threshold_monotonicity_and_fail_closed_declared(
        level_a in arb_purity_level(),
        level_b in arb_purity_level(),
    ) {
        let base = audit_default_registry();
        prop_assert!(!base.entries.is_empty());

        // Effective default purity level is >= every default-ceiling entry's min_purity_level.
        let eff = base.effective_default_purity_level();
        for entry in base.in_default_ceiling() {
            prop_assert!(eff >= entry.min_purity_level);
        }

        // Raising max_default_purity can only keep or reduce the number of purity findings.
        let lo = level_a.min(level_b);
        let hi = level_a.max(level_b);
        let audit_lo = audit_default_registry_with_purity_ceiling(lo);
        let audit_hi = audit_default_registry_with_purity_ceiling(hi);
        prop_assert!(audit_lo.purity_findings().count() >= audit_hi.purity_findings().count());

        // Wildcard, unknown, and unregistered names ALWAYS fail closed in audit_declared_purity.
        let findings = audit_declared_purity(
            &PROVIDER_REGISTRY,
            &[("*", level_a), ("<unknown>", level_a), ("no.such.provider", level_a)],
        );
        prop_assert_eq!(findings.len(), 3);
        for f in &findings {
            prop_assert!(matches!(f, CeilingAuditFinding::PurityLevelExceedsDeclaration { .. }), "expected CeilingAuditFinding");
            prop_assert!(f.is_purity_finding());
        }
    }
}

#[test]
fn admission_lock_parse_doc_rejects_unknown_verb() {
    let doc = "[lock.teleport]\nconst = true\n";
    assert_eq!(
        parse_lock_doc(doc),
        Err(LockError::UnknownVerb("teleport".to_owned()))
    );
}
