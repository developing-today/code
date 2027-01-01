//! Property-based tests for `admission_lock` and `ceiling_audit` invariants.
//!
//! Telemetry:
//! - Active Model: Gemini (generic runtime name)
//! - Run Timestamp: 2026-12-27T20:34:00Z / 2026-12-27T14:34:00-06:00
//! - Seed: Gemini|2026-12-27T20:34:00Z|2026-12-27T14:34:00-06:00
//! - Refs #4403, Refs #25105

use std::collections::BTreeMap;
use std::fmt::Write as _;

use id_caps::admission_lock::{
    AdmissionFacts, LockError, LockExpr, LockRef, MAX_LOCK_DEPTH, MAX_LOCK_DOC_BYTES, NoLocks,
    Verb, decode_key_hex, evaluate, parse_lock_doc, validate_lock, validate_references,
};
use id_caps::ceiling_audit::{
    CeilingAuditFinding, audit_declared_purity, audit_default_registry,
    audit_default_registry_with_purity_ceiling, audit_registry,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn to_hex_lower(bytes: [u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn to_hex_upper(bytes: [u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for b in bytes {
        let _ = write!(out, "{b:02X}");
    }
    out
}

fn verb_strategy() -> impl Strategy<Value = Verb> {
    prop_oneof![
        Just(Verb::Enter),
        Just(Verb::Use),
        Just(Verb::Speak),
        Just(Verb::Build),
        Just(Verb::Delegate),
    ]
}

fn purity_level_strategy() -> impl Strategy<Value = PurityLevel> {
    prop_oneof![
        Just(PurityLevel::L1Pure),
        Just(PurityLevel::L2ReproducibleWithDeps),
        Just(PurityLevel::L3JournalPure),
        Just(PurityLevel::L4GraphContained),
        Just(PurityLevel::L5FetchImpure),
        Just(PurityLevel::UnscopedImpure),
    ]
}

fn leaf_lock_expr() -> impl Strategy<Value = LockExpr> {
    prop_oneof![
        any::<bool>().prop_map(LockExpr::Const),
        prop_oneof![
            Just("mod".to_owned()),
            Just("guest".to_owned()),
            Just("vip".to_owned())
        ]
        .prop_map(LockExpr::Role),
        prop_oneof![Just("muted".to_owned()), Just("verified".to_owned())].prop_map(LockExpr::Tag),
    ]
}

proptest! {
    #[test]
    fn admission_lock_key_hex_and_verbs_round_trip(key in any::<[u8; 32]>()) {
        let lower = to_hex_lower(key);
        let upper = to_hex_upper(key);
        prop_assert_eq!(decode_key_hex(&lower), Some(key));
        prop_assert_eq!(decode_key_hex(&upper), Some(key));
        prop_assert_eq!(decode_key_hex(&lower[..62]), None);

        for v in Verb::ALL {
            prop_assert_eq!(Verb::from_name(v.name()), Some(v));
            let s = v.scope();
            prop_assert!(!s.is_empty());
            prop_assert_eq!(WorldScopes::from_bits(s.bits()), Some(s));
        }
    }

    #[test]
    fn admission_lock_boolean_algebra_and_de_morgan(
        a in leaf_lock_expr(),
        b in leaf_lock_expr(),
        has_mod in any::<bool>(),
        has_muted in any::<bool>(),
    ) {
        let mut facts = AdmissionFacts::default();
        if has_mod {
            facts.roles.insert("mod".to_owned());
        }
        if has_muted {
            facts.tags.insert("muted".to_owned());
        }

        let eval_a = evaluate(&a, &facts, &NoLocks).admitted;
        let eval_not_a = evaluate(&LockExpr::Not(Box::new(a.clone())), &facts, &NoLocks).admitted;
        prop_assert_eq!(eval_not_a, !eval_a);

        prop_assert!(evaluate(&LockExpr::AllOf(Vec::new()), &facts, &NoLocks).admitted);
        prop_assert!(!evaluate(&LockExpr::AnyOf(Vec::new()), &facts, &NoLocks).admitted);

        let lhs1 = evaluate(
            &LockExpr::Not(Box::new(LockExpr::AllOf(vec![a.clone(), b.clone()]))),
            &facts,
            &NoLocks,
        ).admitted;
        let rhs1 = evaluate(
            &LockExpr::AnyOf(vec![
                LockExpr::Not(Box::new(a.clone())),
                LockExpr::Not(Box::new(b.clone())),
            ]),
            &facts,
            &NoLocks,
        ).admitted;
        prop_assert_eq!(lhs1, rhs1);

        let lhs2 = evaluate(
            &LockExpr::Not(Box::new(LockExpr::AnyOf(vec![a.clone(), b.clone()]))),
            &facts,
            &NoLocks,
        ).admitted;
        let rhs2 = evaluate(
            &LockExpr::AllOf(vec![
                LockExpr::Not(Box::new(a)),
                LockExpr::Not(Box::new(b)),
            ]),
            &facts,
            &NoLocks,
        ).admitted;
        prop_assert_eq!(lhs2, rhs2);
    }

    #[test]
    fn admission_lock_validation_rejects_negated_presented_facts_depth_and_cycles(
        key in any::<[u8; 32]>(),
        extra_depth in 1usize..=4usize,
        verb in verb_strategy(),
    ) {
        let key_hex = to_hex_lower(key);
        let neg_key = LockExpr::Not(Box::new(LockExpr::Key(key_hex)));
        // Current contract (admission_lock.rs): `not` may wrap world-held
        // atoms such as Key/Member/Role/Tag; only subject-presented Scope
        // and indirect Lock atoms are unnegatable.
        prop_assert_eq!(validate_lock(&neg_key), Ok(()));

        let neg_scope = LockExpr::Not(Box::new(LockExpr::Scope("join".to_owned())));
        prop_assert_eq!(validate_lock(&neg_scope), Err(LockError::NegatedPresentedFact));

        let mut deep = LockExpr::Const(true);
        for _ in 0..(MAX_LOCK_DEPTH + extra_depth) {
            deep = LockExpr::AllOf(vec![deep]);
        }
        prop_assert_eq!(validate_lock(&deep), Err(LockError::TooDeep));

        let self_ref = LockRef {
            domain: "world-a".to_owned(),
            verb,
        };
        let mut table: BTreeMap<LockRef, LockExpr> = BTreeMap::new();
        table.insert(self_ref.clone(), LockExpr::Lock(self_ref.clone()));
        prop_assert!(matches!(
            validate_references(&self_ref, &LockExpr::Lock(self_ref.clone()), &table),
            Err(LockError::Cycle(_))
        ), "expected Err(LockError::Cycle)");

        let oversized = " ".repeat(MAX_LOCK_DOC_BYTES + 1);
        prop_assert_eq!(parse_lock_doc(&oversized), Err(LockError::TooLarge));
    }

    #[test]
    fn ceiling_audit_purity_ceiling_monotonicity_and_entry_coverage(
        p1 in purity_level_strategy(),
        p2 in purity_level_strategy(),
    ) {
        let base = audit_default_registry();
        prop_assert_eq!(base.clone(), audit_registry(&PROVIDER_REGISTRY));
        prop_assert!(!base.entries.is_empty());

        let (lo, hi) = if p1 <= p2 { (p1, p2) } else { (p2, p1) };
        let a_lo = audit_default_registry_with_purity_ceiling(lo);
        let a_hi = audit_default_registry_with_purity_ceiling(hi);

        let breaks_lo = a_lo
            .findings
            .iter()
            .filter(|f| matches!(f, CeilingAuditFinding::DefaultCeilingBreaksPureBaseline { .. }))
            .count();
        let breaks_hi = a_hi
            .findings
            .iter()
            .filter(|f| matches!(f, CeilingAuditFinding::DefaultCeilingBreaksPureBaseline { .. }))
            .count();
        prop_assert!(breaks_lo >= breaks_hi);

        for f in &a_lo.findings {
            let pname = f.provider_name();
            prop_assert!(!pname.is_empty());
            prop_assert!(a_lo.entries.iter().any(|e| e.name == pname));
            let filtered_count = a_lo.findings_for(pname).count();
            let manual_count = a_lo.findings.iter().filter(|x| x.provider_name() == pname).count();
            prop_assert_eq!(filtered_count, manual_count);
        }
    }

    #[test]
    fn ceiling_audit_declared_purity_matches_derived_and_composes_with_verbs(
        declared in purity_level_strategy(),
        verb in verb_strategy(),
    ) {
        let audit = audit_default_registry();
        let max_default = audit
            .in_default_ceiling()
            .map(|e| e.min_purity_level)
            .max()
            .unwrap_or(PurityLevel::L1Pure);
        prop_assert_eq!(audit.effective_default_purity_level(), max_default);

        if let Some(first) = audit.entries.first() {
            let findings = audit_declared_purity(&PROVIDER_REGISTRY, &[(first.name, declared)]);
            let exceeds = first.min_purity_level > declared
                || first.min_purity_level == PurityLevel::UnscopedImpure;
            let has_exceeds = findings
                .iter()
                .any(|f| matches!(f, CeilingAuditFinding::PurityLevelExceedsDeclaration { .. }));
            prop_assert_eq!(has_exceeds, exceeds);
        }

        let facts = AdmissionFacts {
            scopes: Some(verb.scope()),
            ..AdmissionFacts::default()
        };
        let scope_name = verb.scope().names().next().unwrap_or("join").to_owned();
        let dec = evaluate(&LockExpr::Scope(scope_name), &facts, &NoLocks);
        prop_assert!(dec.admitted);
    }
}
