//! Contract tests pinning `WANTS_PROTOCOL.md` Section 5 fresh vs stored name
//! validation (`MAX_NAME_BYTES`), TOML-to-JSON expression round-trip, `not`
//! presented-fact bans, and `evaluate` `Decision::deciding` witness rules.
//!
//! Refs #31813

use anyhow::{Result, anyhow};
use id_caps::admission_lock::{
    AdmissionFacts, LockError, LockExpr, LockRef, MAX_NAME_BYTES, NoLocks, Verb, evaluate,
    parse_lock_doc, validate_lock, validate_stored_lock,
};

#[test]
fn validate_lock_vs_validate_stored_lock_name_and_max_name_bytes() {
    assert_eq!(MAX_NAME_BYTES, 64);

    let ok_64 = "a".repeat(MAX_NAME_BYTES);
    let too_long_65 = "a".repeat(MAX_NAME_BYTES + 1);

    // Exact 64-byte names pass both fresh and stored validation.
    assert!(validate_lock(&LockExpr::Role(ok_64.clone())).is_ok());
    assert!(validate_stored_lock(&LockExpr::Role(ok_64.clone())).is_ok());
    assert!(validate_lock(&LockExpr::Tag(ok_64.clone())).is_ok());
    assert!(
        validate_lock(&LockExpr::Lock(LockRef {
            domain: ok_64,
            verb: Verb::Enter,
        }))
        .is_ok()
    );

    // Empty and 65-byte names fail both fresh and stored validation with `lock.bad_name`.
    for bad in [String::new(), too_long_65] {
        let role = LockExpr::Role(bad.clone());
        assert!(matches!(validate_lock(&role), Err(LockError::BadName)));
        assert!(matches!(
            validate_stored_lock(&role),
            Err(LockError::BadName)
        ));
        assert_eq!(LockError::BadName.code(), "lock.bad_name");

        let domain_ref = LockExpr::Lock(LockRef {
            domain: bad,
            verb: Verb::Speak,
        });
        assert!(matches!(
            validate_lock(&domain_ref),
            Err(LockError::BadName)
        ));
        assert!(matches!(
            validate_stored_lock(&domain_ref),
            Err(LockError::BadName)
        ));
    }

    // Fresh validation rejects surrounding whitespace and control chars, while
    // stored validation uses length-only checks for journal reopen compatibility.
    for legacy_name in [" member", "member ", "mem\nber", "mem\0ber"] {
        let tag_expr = LockExpr::Tag(String::from(legacy_name));
        assert!(matches!(validate_lock(&tag_expr), Err(LockError::BadName)));
        assert!(validate_stored_lock(&tag_expr).is_ok());
    }
}

#[test]
fn parse_lock_doc_json_expression_roundtrip_and_negated_presented_fact() -> Result<()> {
    let toml_doc =
        "[lock.speak]\nall-of = [{ role = \"member\" }, { not = { tag = \"muted\" } }]\n";
    let parsed = parse_lock_doc(toml_doc).map_err(|err| anyhow!("parse_lock_doc failed: {err}"))?;
    let speak_expr = parsed
        .get(&Verb::Speak)
        .ok_or_else(|| anyhow!("missing speak lock"))?;

    let json_wire = serde_json::to_string(speak_expr)?;
    assert_eq!(
        json_wire,
        r#"{"all-of":[{"role":"member"},{"not":{"tag":"muted"}}]}"#
    );

    let roundtripped: LockExpr = serde_json::from_str(&json_wire)?;
    assert_eq!(&roundtripped, speak_expr);

    // `not` over a `scope` or `lock` atom (direct or nested) is forbidden.
    let negated_scope = LockExpr::Not(Box::new(LockExpr::Scope(String::from("chat"))));
    let negated_nested_lock = LockExpr::Not(Box::new(LockExpr::AnyOf(vec![
        LockExpr::Role(String::from("member")),
        LockExpr::Lock(LockRef {
            domain: String::from("world"),
            verb: Verb::Enter,
        }),
    ])));

    for forbidden in [negated_scope, negated_nested_lock] {
        let err = validate_lock(&forbidden);
        assert!(matches!(err, Err(LockError::NegatedPresentedFact)));
    }
    assert_eq!(
        LockError::NegatedPresentedFact.code(),
        "lock.negated_presented_fact"
    );

    Ok(())
}

#[test]
fn evaluate_deciding_witness_short_circuit_empty_combinators_and_missing_ref() {
    let facts = AdmissionFacts::default();

    // Empty combinators and their negations always yield `deciding == None`.
    let empty_all = evaluate(&LockExpr::AllOf(Vec::new()), &facts, &NoLocks);
    assert!(empty_all.admitted);
    assert!(empty_all.deciding.is_none());

    let empty_any = evaluate(&LockExpr::AnyOf(Vec::new()), &facts, &NoLocks);
    assert!(!empty_any.admitted);
    assert!(empty_any.deciding.is_none());

    let not_empty_all = evaluate(
        &LockExpr::Not(Box::new(LockExpr::AllOf(Vec::new()))),
        &facts,
        &NoLocks,
    );
    assert!(!not_empty_all.admitted);
    assert!(not_empty_all.deciding.is_none());

    let not_empty_any = evaluate(
        &LockExpr::Not(Box::new(LockExpr::AnyOf(Vec::new()))),
        &facts,
        &NoLocks,
    );
    assert!(not_empty_any.admitted);
    assert!(not_empty_any.deciding.is_none());

    // `all-of` refusal short-circuits left-to-right to the first failing atom.
    let first_fail = LockExpr::Role(String::from("missing_first"));
    let second_fail = LockExpr::Tag(String::from("missing_second"));
    let all_refusal = evaluate(
        &LockExpr::AllOf(vec![
            LockExpr::Const(true),
            first_fail.clone(),
            second_fail.clone(),
        ]),
        &facts,
        &NoLocks,
    );
    assert!(!all_refusal.admitted);
    assert_eq!(all_refusal.deciding, Some(first_fail.clone()));

    // `any-of` refusal records the last failing alternative.
    let any_refusal = evaluate(
        &LockExpr::AnyOf(vec![first_fail, second_fail.clone()]),
        &facts,
        &NoLocks,
    );
    assert!(!any_refusal.admitted);
    assert_eq!(any_refusal.deciding, Some(second_fail));

    // A missing indirect `lock` reference evaluates false as a branch result,
    // so another passing branch in `any-of` still admits.
    let fallback_pass = evaluate(
        &LockExpr::AnyOf(vec![
            LockExpr::Lock(LockRef {
                domain: String::from("room:missing"),
                verb: Verb::Enter,
            }),
            LockExpr::Const(true),
        ]),
        &facts,
        &NoLocks,
    );
    assert!(fallback_pass.admitted);
    assert_eq!(fallback_pass.deciding, Some(LockExpr::Const(true)));
}
