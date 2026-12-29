//! Contract tests for `WANTS_PROTOCOL.md` §5 ("Admission locks"):
//! - Empty `all-of` / `any-of` and negated empty combinator evaluation (`admitted` & `deciding: None`)
//! - `parse_lock_doc` rejection of unknown top-level TOML tables (`lock.parse`) and unknown verbs (`lock.unknown_verb`)
//! - Canonical §5.1 TOML-to-JSON expression shape (`all-of`, `role`, `not`, `tag`)
//! - `Verb::ALL` ↔ `WorldScopes` mapping and nested `not` ban over `scope` / `lock` atoms
//!
//! Refs #2341, #31813.

use id_caps::admission_lock::{
    AdmissionFacts, LockError, LockExpr, LockRef, NoLocks, Verb, evaluate, parse_lock_doc,
    validate_lock,
};
use id_caps::world_scopes::WorldScopes;

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn empty_combinators_and_negated_empty_combinators_have_none_deciding() {
    let facts = AdmissionFacts::default();

    let all_empty = LockExpr::AllOf(Vec::new());
    let d_all = evaluate(&all_empty, &facts, &NoLocks);
    assert!(d_all.admitted);
    assert_eq!(d_all.deciding, None);

    let any_empty = LockExpr::AnyOf(Vec::new());
    let d_any = evaluate(&any_empty, &facts, &NoLocks);
    assert!(!d_any.admitted);
    assert_eq!(d_any.deciding, None);

    let not_all = LockExpr::Not(Box::new(all_empty));
    let d_not_all = evaluate(&not_all, &facts, &NoLocks);
    assert!(!d_not_all.admitted);
    assert_eq!(d_not_all.deciding, None);

    let not_any = LockExpr::Not(Box::new(any_empty));
    let d_not_any = evaluate(&not_any, &facts, &NoLocks);
    assert!(d_not_any.admitted);
    assert_eq!(d_not_any.deciding, None);
}

#[test]
fn parse_lock_doc_rejects_unknown_top_level_tables_and_unknown_verbs() -> TestResult {
    let unknown_top = r#"
[lock.speak]
role = "member"

[extra]
foo = "bar"
"#;
    let Err(err) = parse_lock_doc(unknown_top) else {
        return Err("expected unknown top-level TOML table to fail".into());
    };
    assert_eq!(err.code(), "lock.parse");

    let unknown_verb = r#"
[lock.fly]
role = "member"
"#;
    let Err(err) = parse_lock_doc(unknown_verb) else {
        return Err("expected unknown verb table to fail".into());
    };
    assert_eq!(err, LockError::UnknownVerb("fly".to_owned()));
    assert_eq!(err.code(), "lock.unknown_verb");

    // Canonical §5.1 example parses cleanly and serializes to the documented JSON shape.
    let canonical = r#"
[lock.speak]
all-of = [{ role = "member" }, { not = { tag = "muted" } }]
"#;
    let locks = parse_lock_doc(canonical)?;
    let Some(speak_lock) = locks.get(&Verb::Speak) else {
        return Err("expected speak lock in parsed DomainLocks".into());
    };
    let json = serde_json::to_string(speak_lock)?;
    assert_eq!(
        json,
        r#"{"all-of":[{"role":"member"},{"not":{"tag":"muted"}}]}"#
    );
    Ok(())
}

#[test]
fn verb_scope_table_and_nested_not_presented_fact_ban_match_section_5() -> TestResult {
    let expected = [
        (Verb::Enter, "enter", WorldScopes::JOIN),
        (Verb::Use, "use", WorldScopes::INPUT),
        (Verb::Speak, "speak", WorldScopes::CHAT),
        (Verb::Build, "build", WorldScopes::BUILDER),
        (Verb::Delegate, "delegate", WorldScopes::DELEGATE),
    ];
    assert_eq!(Verb::ALL.len(), expected.len());
    for (verb, name, scope) in expected {
        assert_eq!(verb.name(), name);
        assert_eq!(Verb::from_name(name), Some(verb));
        assert_eq!(verb.scope(), scope);
    }
    assert_eq!(Verb::from_name("fly"), None);

    // Valid world-held negation passes.
    validate_lock(&LockExpr::Not(Box::new(LockExpr::Role(
        "member".to_owned(),
    ))))?;
    validate_lock(&LockExpr::Not(Box::new(LockExpr::Tag("muted".to_owned()))))?;

    // Nested `scope` or `lock` under `not` is refused with `lock.negated_presented_fact`.
    let nested_scope = LockExpr::Not(Box::new(LockExpr::AllOf(vec![LockExpr::Scope(
        "join".to_owned(),
    )])));
    assert_eq!(
        validate_lock(&nested_scope),
        Err(LockError::NegatedPresentedFact)
    );
    assert_eq!(
        LockError::NegatedPresentedFact.code(),
        "lock.negated_presented_fact"
    );

    let nested_lock = LockExpr::Not(Box::new(LockExpr::AnyOf(vec![LockExpr::Lock(LockRef {
        domain: "room:lobby".to_owned(),
        verb: Verb::Enter,
    })])));
    assert_eq!(
        validate_lock(&nested_lock),
        Err(LockError::NegatedPresentedFact)
    );
    Ok(())
}
