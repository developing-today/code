//! Cross-module property-based tests for `admission_lock`, `lock_diff`, and
//! `ceiling_audit` capability and authorization invariants.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::admission_lock::{
    AdmissionFacts, DomainLocks, LockError, LockExpr, LockRef, MAX_LOCK_DOC_BYTES, NoLocks, Verb,
    decode_key_hex, evaluate, parse_lock_doc, validate_lock, validate_references,
};
use id_caps::ceiling_audit::{
    CeilingAuditFinding, audit_declared_purity, audit_default_registry_with_purity_ceiling,
};
use id_caps::lock_diff::{LockChange, LockEffect, assess_effect, diff_locks, lock_or_pass};
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn arb_verb() -> impl Strategy<Value = Verb> {
    prop::sample::select(Verb::ALL.to_vec())
}

fn arb_role_name() -> impl Strategy<Value = String> {
    prop::sample::select(vec![
        "admin".to_owned(),
        "builder".to_owned(),
        "guest".to_owned(),
        "moderator".to_owned(),
        "resident".to_owned(),
    ])
}

fn arb_tag_name() -> impl Strategy<Value = String> {
    prop::sample::select(vec![
        "verified".to_owned(),
        "muted".to_owned(),
        "trusted".to_owned(),
        "staff".to_owned(),
    ])
}

fn arb_scope_name() -> impl Strategy<Value = String> {
    prop::sample::select(vec![
        "join".to_owned(),
        "chat".to_owned(),
        "input".to_owned(),
        "delegate".to_owned(),
        "history".to_owned(),
        "builder".to_owned(),
        "moderator".to_owned(),
    ])
}

fn arb_simple_lock() -> impl Strategy<Value = LockExpr> {
    prop_oneof![
        any::<bool>().prop_map(LockExpr::Const),
        arb_role_name().prop_map(LockExpr::Role),
        arb_tag_name().prop_map(LockExpr::Tag),
        arb_scope_name().prop_map(LockExpr::Scope),
        arb_role_name().prop_map(|r| LockExpr::Not(Box::new(LockExpr::Role(r)))),
        arb_tag_name().prop_map(|t| LockExpr::Not(Box::new(LockExpr::Tag(t)))),
    ]
}

fn arb_facts() -> impl Strategy<Value = AdmissionFacts> {
    (
        any::<[u8; 32]>(),
        prop::collection::btree_set(arb_role_name(), 0..=3),
        prop::collection::btree_set(arb_tag_name(), 0..=3),
        0u8..=0b111_1111u8,
    )
        .prop_map(|(agent, roles, tags, scope_bits)| {
            let mut keys = BTreeSet::new();
            keys.insert(agent);
            AdmissionFacts {
                agent,
                keys,
                roles,
                tags,
                members: BTreeSet::new(),
                scopes: WorldScopes::from_bits(scope_bits),
            }
        })
}

fn arb_purity_level() -> impl Strategy<Value = PurityLevel> {
    prop::sample::select(vec![
        PurityLevel::L1Pure,
        PurityLevel::L2ReproducibleWithDeps,
        PurityLevel::L3JournalPure,
        PurityLevel::L4GraphContained,
        PurityLevel::L5FetchImpure,
        PurityLevel::L6GathererPipeline,
        PurityLevel::UnscopedImpure,
    ])
}

proptest! {
    #[test]
    fn prop_lock_conjunction_narrows_and_disjunction_widens(
        verb in arb_verb(),
        a in arb_simple_lock(),
        b in arb_simple_lock(),
        probes in prop::collection::vec(arb_facts(), 1..=8),
    ) {
        let mut base_locks = DomainLocks::new();
        base_locks.insert(verb, a.clone());

        let mut conj_locks = DomainLocks::new();
        conj_locks.insert(verb, LockExpr::AllOf(vec![a.clone(), b.clone()]));
        let conj_eff = assess_effect(&base_locks, &conj_locks, verb, &probes);
        prop_assert!(
            matches!(conj_eff, LockEffect::Narrows | LockEffect::Neutral),
            "AllOf([a, b]) must never widen relative to a: got {conj_eff:?}"
        );

        let mut disj_locks = DomainLocks::new();
        disj_locks.insert(verb, LockExpr::AnyOf(vec![a, b]));
        let disj_eff = assess_effect(&base_locks, &disj_locks, verb, &probes);
        prop_assert!(
            matches!(disj_eff, LockEffect::Widens | LockEffect::Neutral),
            "AnyOf([a, b]) must never narrow relative to a: got {disj_eff:?}"
        );

        let fwd = diff_locks(&base_locks, &conj_locks);
        let rev = diff_locks(&conj_locks, &base_locks);
        prop_assert_eq!(fwd.len(), rev.len());
        if let (Some(LockChange::Changed { before_nodes: bn, after_nodes: an, .. }),
                Some(LockChange::Changed { before_nodes: rbn, after_nodes: ran, .. })) = (fwd.first(), rev.first()) {
            prop_assert_eq!(bn, ran);
            prop_assert_eq!(an, rbn);
        }
    }

    #[test]
    fn prop_negated_presented_fact_rejected_and_indirect_cycle_detected(
        scope in arb_scope_name(),
        verb in arb_verb(),
        domain in "[a-z][a-z0-9_-]{1,12}",
        peer_domain in "[a-z][a-z0-9_-]{1,12}",
    ) {
        let neg_scope = LockExpr::Not(Box::new(LockExpr::Scope(scope)));
        prop_assert_eq!(validate_lock(&neg_scope), Err(LockError::NegatedPresentedFact));

        let target = LockRef { domain: domain.clone(), verb };
        let neg_lock = LockExpr::Not(Box::new(LockExpr::Lock(target.clone())));
        prop_assert_eq!(validate_lock(&neg_lock), Err(LockError::NegatedPresentedFact));

        let peer = LockRef { domain: format!("peer-{peer_domain}"), verb };
        let mut resolver: BTreeMap<LockRef, LockExpr> = BTreeMap::new();
        resolver.insert(target.clone(), LockExpr::Lock(peer.clone()));
        resolver.insert(peer, LockExpr::Lock(target.clone()));
        let res = validate_references(&target, &LockExpr::Lock(target.clone()), &resolver);
        prop_assert!(matches!(res, Err(LockError::Cycle(_))));
    }

    #[test]
    fn prop_lock_doc_oversized_and_hex_roundtrip(
        key in any::<[u8; 32]>(),
        extra_bytes in 1usize..=128usize,
        bad_len in 0usize..=63usize,
    ) {
        let hex_lower: String = key.iter().map(|b| format!("{b:02x}")).collect();
        let hex_upper: String = key.iter().map(|b| format!("{b:02X}")).collect();
        prop_assert_eq!(decode_key_hex(&hex_lower), Some(key));
        prop_assert_eq!(decode_key_hex(&hex_upper), Some(key));

        let short_hex = "a".repeat(bad_len);
        prop_assert_eq!(decode_key_hex(&short_hex), None);

        let oversized = " ".repeat(MAX_LOCK_DOC_BYTES + extra_bytes);
        prop_assert_eq!(parse_lock_doc(&oversized), Err(LockError::TooLarge));
    }

    #[test]
    fn prop_ceiling_audit_purity_monotonicity_and_fail_closed(
        low in arb_purity_level(),
        high in arb_purity_level(),
        declared in arb_purity_level(),
    ) {
        let (lo, hi) = if low <= high { (low, high) } else { (high, low) };
        let audit_lo = audit_default_registry_with_purity_ceiling(lo);
        let audit_hi = audit_default_registry_with_purity_ceiling(hi);

        let breaks_lo = audit_lo
            .findings
            .iter()
            .filter(|f| matches!(f, CeilingAuditFinding::DefaultCeilingBreaksPureBaseline { .. }))
            .count();
        let breaks_hi = audit_hi
            .findings
            .iter()
            .filter(|f| matches!(f, CeilingAuditFinding::DefaultCeilingBreaksPureBaseline { .. }))
            .count();
        prop_assert!(
            breaks_hi <= breaks_lo,
            "raising max_default_purity from {lo:?} to {hi:?} must not increase baseline breaks"
        );

        let fail_closed = audit_declared_purity(
            &PROVIDER_REGISTRY,
            &[("*", declared), ("<unknown>", declared), ("unregistered.cap.probe", declared)],
        );
        prop_assert_eq!(fail_closed.len(), 3);
        for finding in fail_closed {
            prop_assert!(matches!(
                finding,
                CeilingAuditFinding::PurityLevelExceedsDeclaration {
                    derived: PurityLevel::UnscopedImpure,
                    ..
                }
            ), "expected CeilingAuditFinding::PurityLevelExceedsDeclaration");
        }
    }

    #[test]
    fn prop_verb_roundtrip_and_lock_or_pass_identity(
        verb in arb_verb(),
        facts in arb_facts(),
    ) {
        prop_assert_eq!(Verb::from_name(verb.name()), Some(verb));
        prop_assert!(!verb.scope().is_empty());

        let empty = DomainLocks::new();
        let default_expr = lock_or_pass(&empty, verb);
        prop_assert_eq!(&default_expr, &LockExpr::Const(true));
        prop_assert!(evaluate(&default_expr, &facts, &NoLocks).admitted);

        let mut explicit_pass = DomainLocks::new();
        explicit_pass.insert(verb, LockExpr::Const(true));
        prop_assert_eq!(
            assess_effect(&empty, &explicit_pass, verb, &[facts]),
            LockEffect::Neutral
        );
    }
}
