//! Contract tests locking `WANTS_PROTOCOL.md` `## 5. Admission locks`
//! against `id_caps::admission_lock` (`pkgs/id/crates/id-caps/src/admission_lock.rs`):
//!
//! - All 5 verbs (`enter`, `use`, `speak`, `build`, `delegate`) and required `WorldScopes`.
//! - All 5 enforced limits (`MAX_LOCK_DEPTH`, `MAX_LOCK_NODES`, `MAX_INDIRECT_HOPS`,
//!   `MAX_NAME_BYTES`, `MAX_LOCK_DOC_BYTES`).
//! - All 7 scope names (`join`, `chat`, `input`, `delegate`, `history`, `builder`, `moderator`).
//! - The spec's TOML authoring example and equivalent JSON expression encoding.
//! - All 11 stable `lock.*` refusal codes.
//! - New-name vs previously-persisted-name validation (`validate_lock` vs `validate_stored_lock`).
//! - Evaluation semantics (empty `all-of`/`any-of`, missing ref -> false, cycle/hop refusal).
//!
//! Refs #29449.

use std::fmt::Debug;

use id_caps::admission_lock::{
    AdmissionFacts, LockError, LockExpr, LockRef, MAX_INDIRECT_HOPS, MAX_LOCK_DEPTH,
    MAX_LOCK_DOC_BYTES, MAX_LOCK_NODES, MAX_NAME_BYTES, NoLocks, Verb, decode_key_hex, evaluate,
    parse_lock_doc, scope_by_name, validate_lock, validate_references, validate_stored_lock,
};
use id_caps::world_scopes::WorldScopes;

fn check_eq<T: PartialEq + Debug>(actual: &T, expected: &T, context: &str) -> Result<(), String> {
    if actual == expected {
        Ok(())
    } else {
        Err(format!("{context}: expected {expected:?}, got {actual:?}"))
    }
}

fn check_true(condition: bool, message: &str) -> Result<(), String> {
    if condition {
        Ok(())
    } else {
        Err(message.to_owned())
    }
}

#[test]
fn verbs_scopes_and_limits_match_section_5() -> Result<(), String> {
    let verb_specs = [
        (Verb::Enter, "enter", WorldScopes::JOIN),
        (Verb::Use, "use", WorldScopes::INPUT),
        (Verb::Speak, "speak", WorldScopes::CHAT),
        (Verb::Build, "build", WorldScopes::BUILDER),
        (Verb::Delegate, "delegate", WorldScopes::DELEGATE),
    ];
    check_eq(&Verb::ALL.len(), &verb_specs.len(), "Verb::ALL length")?;
    for (verb, expected_name, expected_scope) in verb_specs {
        check_eq(&verb.name(), &expected_name, "Verb::name")?;
        check_eq(
            &Verb::from_name(expected_name),
            &Some(verb),
            "Verb::from_name",
        )?;
        check_eq(&verb.scope(), &expected_scope, "Verb::scope")?;
    }

    let scope_specs = [
        ("join", WorldScopes::JOIN),
        ("chat", WorldScopes::CHAT),
        ("input", WorldScopes::INPUT),
        ("delegate", WorldScopes::DELEGATE),
        ("history", WorldScopes::HISTORY),
        ("builder", WorldScopes::BUILDER),
        ("moderator", WorldScopes::MODERATOR),
    ];
    for (name, expected_scope) in scope_specs {
        check_eq(&scope_by_name(name), &Some(expected_scope), "scope_by_name")?;
    }
    check_eq(
        &scope_by_name("unknown_scope"),
        &None,
        "unknown scope returns None",
    )?;

    check_eq(&MAX_LOCK_DEPTH, &12usize, "MAX_LOCK_DEPTH")?;
    check_eq(&MAX_LOCK_NODES, &128usize, "MAX_LOCK_NODES")?;
    check_eq(&MAX_INDIRECT_HOPS, &4usize, "MAX_INDIRECT_HOPS")?;
    check_eq(&MAX_NAME_BYTES, &64usize, "MAX_NAME_BYTES")?;
    check_eq(&MAX_LOCK_DOC_BYTES, &16_384usize, "MAX_LOCK_DOC_BYTES")?;
    Ok(())
}

#[test]
fn toml_example_json_encoding_and_hex_keys_match_section_5_1() -> Result<(), String> {
    let toml = "[lock.speak]\nall-of = [{ role = \"member\" }, { not = { tag = \"muted\" } }]\n";
    let parsed = parse_lock_doc(toml).map_err(|err| format!("parse_lock_doc failed: {err}"))?;
    let speak_expr = parsed
        .get(&Verb::Speak)
        .ok_or_else(|| "missing Verb::Speak in parsed doc".to_owned())?;

    let expected_expr = LockExpr::AllOf(vec![
        LockExpr::Role("member".to_owned()),
        LockExpr::Not(Box::new(LockExpr::Tag("muted".to_owned()))),
    ]);
    check_eq(speak_expr, &expected_expr, "parsed TOML expression")?;

    let encoded_json =
        serde_json::to_string(speak_expr).map_err(|err| format!("JSON encode failed: {err}"))?;
    check_eq(
        &encoded_json.as_str(),
        &r#"{"all-of":[{"role":"member"},{"not":{"tag":"muted"}}]}"#,
        "equivalent JSON encoding",
    )?;

    let upper_hex = "A".repeat(64);
    let lower_hex = "a".repeat(64);
    check_eq(
        &decode_key_hex(&upper_hex),
        &decode_key_hex(&lower_hex),
        "decode_key_hex must be case-insensitive for 64 hex chars",
    )?;
    check_true(
        decode_key_hex(&lower_hex).is_some(),
        "64-char hex key must decode",
    )?;
    check_eq(
        &decode_key_hex("abcd"),
        &None,
        "short hex key must be rejected",
    )?;
    Ok(())
}

#[test]
fn all_eleven_refusal_codes_and_name_validation_match_section_5_2() -> Result<(), String> {
    let cycle_ref = LockRef {
        domain: "room:a".to_owned(),
        verb: Verb::Enter,
    };
    let error_codes = [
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
            LockError::UnknownScope("bogus".to_owned()),
            "lock.unknown_scope",
        ),
        (
            LockError::NegatedPresentedFact,
            "lock.negated_presented_fact",
        ),
        (LockError::Cycle(cycle_ref.clone()), "lock.cycle"),
        (LockError::TooManyHops, "lock.too_many_hops"),
    ];
    for (err, expected_code) in error_codes {
        check_eq(&err.code(), &expected_code, "LockError::code()")?;
    }

    // New names reject surrounding whitespace; stored locks retain length-only compatibility
    let padded_role = LockExpr::Role(" member ".to_owned());
    check_eq(
        &validate_lock(&padded_role),
        &Err(LockError::BadName),
        "validate_lock rejects surrounding whitespace in role name",
    )?;
    check_eq(
        &validate_stored_lock(&padded_role),
        &Ok(()),
        "validate_stored_lock accepts previously persisted length-valid name",
    )?;

    // Negated presented facts (`scope` and `lock`) are refused
    let neg_scope = LockExpr::Not(Box::new(LockExpr::Scope("join".to_owned())));
    check_eq(
        &validate_lock(&neg_scope),
        &Err(LockError::NegatedPresentedFact),
        "not(scope) must be refused",
    )?;
    let neg_lock = LockExpr::Not(Box::new(LockExpr::Lock(cycle_ref.clone())));
    check_eq(
        &validate_lock(&neg_lock),
        &Err(LockError::NegatedPresentedFact),
        "not(lock) must be refused",
    )?;

    // Self-reference cycle refused at save time; missing target allowed at save time
    check_eq(
        &validate_references(&cycle_ref, &LockExpr::Lock(cycle_ref.clone()), &NoLocks),
        &Err(LockError::Cycle(cycle_ref.clone())),
        "self-reference cycle refused",
    )?;
    let missing_ref = LockRef {
        domain: "room:missing".to_owned(),
        verb: Verb::Enter,
    };
    check_eq(
        &validate_references(&cycle_ref, &LockExpr::Lock(missing_ref.clone()), &NoLocks),
        &Ok(()),
        "missing reference is legal to save",
    )?;

    // Evaluation semantics: empty all-of passes, empty any-of fails, missing ref -> false
    let facts = AdmissionFacts::default();
    check_true(
        evaluate(&LockExpr::AllOf(Vec::new()), &facts, &NoLocks).admitted,
        "empty all-of must pass",
    )?;
    check_true(
        !evaluate(&LockExpr::AnyOf(Vec::new()), &facts, &NoLocks).admitted,
        "empty any-of must fail",
    )?;
    check_true(
        !evaluate(&LockExpr::Lock(missing_ref.clone()), &facts, &NoLocks).admitted,
        "missing lock reference must evaluate false",
    )?;
    check_true(
        evaluate(
            &LockExpr::AnyOf(vec![LockExpr::Lock(missing_ref), LockExpr::Const(true)]),
            &facts,
            &NoLocks,
        )
        .admitted,
        "another any-of branch can still pass when a lock reference is missing",
    )?;
    Ok(())
}
