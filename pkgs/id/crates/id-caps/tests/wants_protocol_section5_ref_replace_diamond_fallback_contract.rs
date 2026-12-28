//! Contract tests pinning `WANTS_PROTOCOL.md` Section 5 (`## 5. Admission locks`):
//! indirect `LockExpr::Lock` fallback deciding witness when targeting empty
//! combinators, double-negation validation/evaluation, `parse_lock_doc` empty
//! table / exact `MAX_LOCK_DOC_BYTES` boundary / error-precedence rules, and
//! save-time replacement + `any-of` recovery across `MAX_INDIRECT_HOPS`.

use std::collections::BTreeMap;

use id_caps::admission_lock::{
    AdmissionFacts, DomainLocks, LockError, LockExpr, LockRef, MAX_INDIRECT_HOPS,
    MAX_LOCK_DOC_BYTES, NoLocks, Verb, evaluate, parse_lock_doc, validate_lock,
    validate_references,
};

fn lock_ref(domain: &str, verb: Verb) -> LockRef {
    LockRef {
        domain: domain.to_owned(),
        verb,
    }
}

#[test]
fn section_5_2_indirect_lock_empty_combinator_fallback_and_double_negation() {
    let facts = AdmissionFacts::default();
    let empty_all_ref = lock_ref("room:open", Verb::Enter);
    let empty_any_ref = lock_ref("room:closed", Verb::Enter);
    let not_empty_all_ref = lock_ref("room:not-open", Verb::Enter);
    let not_empty_any_ref = lock_ref("room:not-closed", Verb::Enter);

    let mut resolver: BTreeMap<LockRef, LockExpr> = BTreeMap::new();
    resolver.insert(empty_all_ref.clone(), LockExpr::AllOf(Vec::new()));
    resolver.insert(empty_any_ref.clone(), LockExpr::AnyOf(Vec::new()));
    resolver.insert(
        not_empty_all_ref.clone(),
        LockExpr::Not(Box::new(LockExpr::AllOf(Vec::new()))),
    );
    resolver.insert(
        not_empty_any_ref.clone(),
        LockExpr::Not(Box::new(LockExpr::AnyOf(Vec::new()))),
    );

    let call_open = LockExpr::Lock(empty_all_ref);
    let d_open = evaluate(&call_open, &facts, &resolver);
    assert!(d_open.admitted);
    assert_eq!(d_open.deciding, Some(call_open));

    let call_closed = LockExpr::Lock(empty_any_ref);
    let d_closed = evaluate(&call_closed, &facts, &resolver);
    assert!(!d_closed.admitted);
    assert_eq!(d_closed.deciding, Some(call_closed));

    let call_not_open = LockExpr::Lock(not_empty_all_ref);
    let d_not_open = evaluate(&call_not_open, &facts, &resolver);
    assert!(!d_not_open.admitted);
    assert_eq!(d_not_open.deciding, Some(call_not_open));

    let call_not_closed = LockExpr::Lock(not_empty_any_ref);
    let d_not_closed = evaluate(&call_not_closed, &facts, &resolver);
    assert!(d_not_closed.admitted);
    assert_eq!(d_not_closed.deciding, Some(call_not_closed));

    let member_atom = LockExpr::Role("member".to_owned());
    let double_not = LockExpr::Not(Box::new(LockExpr::Not(Box::new(member_atom.clone()))));
    assert_eq!(validate_lock(&double_not), Ok(()));

    let d_absent = evaluate(&double_not, &facts, &NoLocks);
    assert!(!d_absent.admitted);
    assert_eq!(d_absent.deciding, Some(member_atom.clone()));

    let mut member_facts = AdmissionFacts::default();
    member_facts.roles.insert("member".to_owned());
    let d_present = evaluate(&double_not, &member_facts, &NoLocks);
    assert!(d_present.admitted);
    assert_eq!(d_present.deciding, Some(member_atom));

    let nested_neg_scope = LockExpr::Not(Box::new(LockExpr::Not(Box::new(LockExpr::Scope(
        "chat".to_owned(),
    )))));
    let err_scope = validate_lock(&nested_neg_scope);
    assert_eq!(err_scope, Err(LockError::NegatedPresentedFact));
    if let Err(err) = err_scope {
        assert_eq!(err.code(), "lock.negated_presented_fact");
    }

    let nested_neg_lock = LockExpr::Not(Box::new(LockExpr::Not(Box::new(LockExpr::Lock(
        lock_ref("world", Verb::Speak),
    )))));
    assert_eq!(
        validate_lock(&nested_neg_lock),
        Err(LockError::NegatedPresentedFact)
    );
}

#[test]
fn section_5_1_parse_lock_doc_empty_table_exact_byte_cap_and_precedence() {
    assert_eq!(MAX_LOCK_DOC_BYTES, 16_384);

    let empty = parse_lock_doc("[lock]\n");
    assert_eq!(empty, Ok(DomainLocks::new()));

    let base_doc = "[lock.speak]\nrole = \"member\"\n";
    let pad_len = MAX_LOCK_DOC_BYTES - base_doc.len();
    let exact_doc = format!("{base_doc}#{}", "a".repeat(pad_len - 1));
    assert_eq!(exact_doc.len(), MAX_LOCK_DOC_BYTES);
    let mut expected = DomainLocks::new();
    expected.insert(Verb::Speak, LockExpr::Role("member".to_owned()));
    assert_eq!(parse_lock_doc(&exact_doc), Ok(expected));

    let over_cap_invalid_toml = format!("not = [valid toml {}", "x".repeat(MAX_LOCK_DOC_BYTES));
    assert!(over_cap_invalid_toml.len() > MAX_LOCK_DOC_BYTES);
    let too_large = parse_lock_doc(&over_cap_invalid_toml);
    assert_eq!(too_large, Err(LockError::TooLarge));
    if let Err(err) = too_large {
        assert_eq!(err.code(), "lock.too_large");
    }

    let json_input = r#"{"all-of":[{"role":"member"},{"not":{"tag":"muted"}}]}"#;
    let json_err = parse_lock_doc(json_input);
    assert!(matches!(json_err, Err(LockError::Parse(_))));
    if let Err(err) = json_err {
        assert_eq!(err.code(), "lock.parse");
    }

    let extra_lock_ref_field =
        "[lock.speak]\nlock = { domain = \"world\", verb = \"speak\", extra = true }\n";
    let extra_err = parse_lock_doc(extra_lock_ref_field);
    assert!(matches!(extra_err, Err(LockError::Parse(_))));
    if let Err(err) = extra_err {
        assert_eq!(err.code(), "lock.parse");
    }

    let unknown_verb_with_bad_scope = "[lock.teleport]\nscope = \"nonexistent\"\n";
    let verb_err = parse_lock_doc(unknown_verb_with_bad_scope);
    assert_eq!(verb_err, Err(LockError::UnknownVerb("teleport".to_owned())));
    if let Err(err) = verb_err {
        assert_eq!(err.code(), "lock.unknown_verb");
    }
}

#[test]
fn section_5_2_validate_references_replacement_and_any_of_hop_overflow_recovery() {
    assert_eq!(MAX_INDIRECT_HOPS, 4);

    let at = lock_ref("parcel:entry", Verb::Enter);
    let h1 = lock_ref("parcel:h1", Verb::Enter);
    let h2 = lock_ref("parcel:h2", Verb::Enter);
    let h3 = lock_ref("parcel:h3", Verb::Enter);
    let h4 = lock_ref("parcel:h4", Verb::Enter);
    let h5 = lock_ref("parcel:h5", Verb::Enter);

    let mut resolver: BTreeMap<LockRef, LockExpr> = BTreeMap::new();
    // Stale entry at `at` has a self-cycle; saving a clean replacement at `at`
    // must ignore the stale resolver entry for `at`.
    resolver.insert(at.clone(), LockExpr::Lock(at.clone()));
    resolver.insert(h1.clone(), LockExpr::Lock(h2.clone()));
    resolver.insert(h2.clone(), LockExpr::Lock(h3.clone()));
    resolver.insert(h3.clone(), LockExpr::Lock(h4.clone()));
    resolver.insert(h4.clone(), LockExpr::Lock(h5.clone()));
    resolver.insert(h5.clone(), LockExpr::Const(true));

    // Replacing `at` with a 1-hop diamond (both branches reach `h5`) succeeds.
    let diamond_leaf = LockExpr::AllOf(vec![
        LockExpr::Lock(h4.clone()),
        LockExpr::Lock(h5.clone()),
    ]);
    assert_eq!(validate_references(&at, &diamond_leaf, &resolver), Ok(()));
    assert_eq!(
        diamond_leaf.references().into_iter().collect::<Vec<_>>(),
        vec![h4, h5]
    );

    // Replacing `at` with a 5-hop chain (at -> h1 -> h2 -> h3 -> h4 -> h5) is refused.
    let five_hop_root = LockExpr::Lock(h1);
    let hop_err = validate_references(&at, &five_hop_root, &resolver);
    assert_eq!(hop_err, Err(LockError::TooManyHops));
    if let Err(err) = hop_err {
        assert_eq!(err.code(), "lock.too_many_hops");
    }

    // At evaluation time, the 5-hop branch fails closed without aborting an `any-of`,
    // so a passing fallback branch still admits.
    let fallback_role = LockExpr::Role("steward".to_owned());
    let any_with_fallback = LockExpr::AnyOf(vec![five_hop_root, fallback_role.clone()]);

    let mut steward_facts = AdmissionFacts::default();
    steward_facts.roles.insert("steward".to_owned());
    let d_recovered = evaluate(&any_with_fallback, &steward_facts, &resolver);
    assert!(d_recovered.admitted);
    assert_eq!(d_recovered.deciding, Some(fallback_role.clone()));

    let d_failed = evaluate(&any_with_fallback, &AdmissionFacts::default(), &resolver);
    assert!(!d_failed.admitted);
    assert_eq!(d_failed.deciding, Some(fallback_role));
}
