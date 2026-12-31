//! Contract tests for `WANTS_PROTOCOL.md` Section 5 ("Admission locks")
//! covering all 11 `LockError::code()` refusal strings, `BTreeMap<LockRef, LockExpr>`
//! `LockResolver` evaluation at exact `MAX_INDIRECT_HOPS = 4` vs `5`,
//! `validate_references` cycle/hop/missing-target semantics, and `validate_stored_lock`
//! vs `validate_lock` name compatibility.

use std::collections::BTreeMap;

use id_caps::admission_lock::{
    AdmissionFacts, LockError, LockExpr, LockRef, MAX_INDIRECT_HOPS, MAX_NAME_BYTES, Verb,
    evaluate, validate_lock, validate_references, validate_stored_lock,
};

#[test]
fn all_eleven_section5_lock_error_codes_match_wire_contract() {
    let dummy_ref = LockRef {
        domain: String::from("d0"),
        verb: Verb::Enter,
    };
    let cases = [
        (LockError::Parse(String::from("bad toml")), "lock.parse"),
        (LockError::TooLarge, "lock.too_large"),
        (
            LockError::UnknownVerb(String::from("fly")),
            "lock.unknown_verb",
        ),
        (LockError::TooDeep, "lock.too_deep"),
        (LockError::TooManyNodes, "lock.too_many_nodes"),
        (LockError::BadName, "lock.bad_name"),
        (LockError::BadKey(String::from("zz")), "lock.bad_key"),
        (
            LockError::UnknownScope(String::from("root")),
            "lock.unknown_scope",
        ),
        (
            LockError::NegatedPresentedFact,
            "lock.negated_presented_fact",
        ),
        (LockError::Cycle(dummy_ref), "lock.cycle"),
        (LockError::TooManyHops, "lock.too_many_hops"),
    ];

    assert_eq!(cases.len(), 11);
    for (err, expected) in cases {
        assert_eq!(err.code(), expected);
    }
}

#[test]
fn btreemap_resolver_enforces_exact_max_indirect_hops_for_evaluate_and_validate_references() {
    assert_eq!(MAX_INDIRECT_HOPS, 4);

    let r0 = LockRef {
        domain: String::from("d0"),
        verb: Verb::Enter,
    };
    let r1 = LockRef {
        domain: String::from("d1"),
        verb: Verb::Enter,
    };
    let r2 = LockRef {
        domain: String::from("d2"),
        verb: Verb::Enter,
    };
    let r3 = LockRef {
        domain: String::from("d3"),
        verb: Verb::Enter,
    };
    let r4 = LockRef {
        domain: String::from("d4"),
        verb: Verb::Enter,
    };
    let r5 = LockRef {
        domain: String::from("d5"),
        verb: Verb::Enter,
    };

    let mut resolver = BTreeMap::new();
    resolver.insert(r1.clone(), LockExpr::Lock(r2.clone()));
    resolver.insert(r2.clone(), LockExpr::Lock(r3.clone()));
    resolver.insert(r3.clone(), LockExpr::Lock(r4.clone()));
    resolver.insert(r4.clone(), LockExpr::Const(true));

    let root = LockExpr::Lock(r1.clone());
    assert!(validate_references(&r0, &root, &resolver).is_ok());

    let facts = AdmissionFacts::default();
    let ok_decision = evaluate(&root, &facts, &resolver);
    assert!(ok_decision.admitted);
    assert_eq!(ok_decision.deciding, Some(LockExpr::Const(true)));

    // Extend to 5 hops: save-time validation returns TooManyHops, and evaluation
    // treats the 5th hop as a false branch that an any-of sibling can override.
    resolver.insert(r4.clone(), LockExpr::Lock(r5.clone()));
    resolver.insert(r5.clone(), LockExpr::Const(true));

    assert_eq!(
        validate_references(&r0, &root, &resolver),
        Err(LockError::TooManyHops)
    );
    let over_decision = evaluate(&root, &facts, &resolver);
    assert!(!over_decision.admitted);
    assert_eq!(over_decision.deciding, Some(LockExpr::Lock(r5.clone())));

    let fallback = LockExpr::AnyOf(vec![root.clone(), LockExpr::Const(true)]);
    let fallback_decision = evaluate(&fallback, &facts, &resolver);
    assert!(fallback_decision.admitted);
    assert_eq!(fallback_decision.deciding, Some(LockExpr::Const(true)));

    // Direct self-cycle is rejected with LockError::Cycle.
    let self_ref = LockExpr::Lock(r0.clone());
    assert_eq!(
        validate_references(&r0, &self_ref, &resolver),
        Err(LockError::Cycle(r0))
    );
}

#[test]
fn validate_stored_lock_allows_legacy_whitespace_and_control_chars_within_max_name_bytes() {
    assert_eq!(MAX_NAME_BYTES, 64);

    let legacy_ws = LockExpr::Role(String::from(" padded "));
    let legacy_ctrl = LockExpr::Tag(String::from("old\ttag"));
    let empty_name = LockExpr::Role(String::new());
    let over_max = LockExpr::Role("r".repeat(MAX_NAME_BYTES + 1));

    assert_eq!(validate_lock(&legacy_ws), Err(LockError::BadName));
    assert_eq!(validate_lock(&legacy_ctrl), Err(LockError::BadName));
    assert_eq!(validate_lock(&empty_name), Err(LockError::BadName));
    assert_eq!(validate_lock(&over_max), Err(LockError::BadName));

    assert!(validate_stored_lock(&legacy_ws).is_ok());
    assert!(validate_stored_lock(&legacy_ctrl).is_ok());
    assert_eq!(validate_stored_lock(&empty_name), Err(LockError::BadName));
    assert_eq!(validate_stored_lock(&over_max), Err(LockError::BadName));
}
