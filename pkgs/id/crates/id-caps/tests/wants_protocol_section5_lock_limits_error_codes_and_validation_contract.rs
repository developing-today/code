//! Contract tests for `WANTS_PROTOCOL.md` Section 5.1 & 5.2 (structural lock
//! limits, all 11 stable `LockError::code()` refusal strings, and live
//! `validate_lock` / `parse_lock_doc` refusal enforcement).

use anyhow::{Result, anyhow};
use id_caps::admission_lock::{
    LockError, LockExpr, LockRef, MAX_INDIRECT_HOPS, MAX_LOCK_DEPTH, MAX_LOCK_DOC_BYTES,
    MAX_LOCK_NODES, MAX_NAME_BYTES, Verb, parse_lock_doc, validate_lock,
};

#[test]
fn section5_1_structural_limit_constants_match_specification() {
    assert_eq!(MAX_LOCK_DEPTH, 12);
    assert_eq!(MAX_LOCK_NODES, 128);
    assert_eq!(MAX_INDIRECT_HOPS, 4);
    assert_eq!(MAX_NAME_BYTES, 64);
    assert_eq!(MAX_LOCK_DOC_BYTES, 16_384);
}

#[test]
fn section5_2_all_eleven_stable_lock_error_codes_match_specification() {
    let sample_ref = LockRef {
        domain: "world".to_owned(),
        verb: Verb::Enter,
    };
    let cases = [
        (LockError::Parse("bad".to_owned()), "lock.parse"),
        (LockError::TooLarge, "lock.too_large"),
        (
            LockError::UnknownVerb("fly".to_owned()),
            "lock.unknown_verb",
        ),
        (LockError::TooDeep, "lock.too_deep"),
        (LockError::TooManyNodes, "lock.too_many_nodes"),
        (LockError::BadName, "lock.bad_name"),
        (LockError::BadKey("zz".to_owned()), "lock.bad_key"),
        (
            LockError::UnknownScope("owner".to_owned()),
            "lock.unknown_scope",
        ),
        (
            LockError::NegatedPresentedFact,
            "lock.negated_presented_fact",
        ),
        (LockError::Cycle(sample_ref), "lock.cycle"),
        (LockError::TooManyHops, "lock.too_many_hops"),
    ];
    for (err, expected_code) in cases {
        assert_eq!(err.code(), expected_code);
    }
}

#[test]
fn validate_lock_and_parse_lock_doc_enforce_section5_refusals() -> Result<()> {
    let negated_scope = LockExpr::Not(Box::new(LockExpr::Scope("join".to_owned())));
    let err = match validate_lock(&negated_scope) {
        Ok(()) => return Err(anyhow!("expected negated scope to be refused")),
        Err(e) => e,
    };
    assert_eq!(err.code(), "lock.negated_presented_fact");

    let bad_name = LockExpr::Role(" member ".to_owned());
    let err = match validate_lock(&bad_name) {
        Ok(()) => return Err(anyhow!("expected padded role name to be refused")),
        Err(e) => e,
    };
    assert_eq!(err.code(), "lock.bad_name");

    let bad_key = LockExpr::Key("not-64-hex".to_owned());
    let err = match validate_lock(&bad_key) {
        Ok(()) => return Err(anyhow!("expected invalid key hex to be refused")),
        Err(e) => e,
    };
    assert_eq!(err.code(), "lock.bad_key");

    let unknown_scope = LockExpr::Scope("superadmin".to_owned());
    let err = match validate_lock(&unknown_scope) {
        Ok(()) => return Err(anyhow!("expected unknown scope to be refused")),
        Err(e) => e,
    };
    assert_eq!(err.code(), "lock.unknown_scope");

    let oversized = " ".repeat(MAX_LOCK_DOC_BYTES + 1);
    let err = match parse_lock_doc(&oversized) {
        Ok(_) => return Err(anyhow!("expected oversized lock doc to be refused")),
        Err(e) => e,
    };
    assert_eq!(err.code(), "lock.too_large");

    Ok(())
}
