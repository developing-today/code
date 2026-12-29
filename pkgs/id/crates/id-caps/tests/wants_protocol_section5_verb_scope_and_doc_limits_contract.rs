//! Contract tests for `WANTS_PROTOCOL.md` Section 5 (`## 5. Admission locks`,
//! `### 5.1 Authoring and expression forms`, `### 5.2 Save refusals and evaluation`):
//! - Verb-to-`WorldScopes` table and all 7 `scope_by_name` values.
//! - Exact Section 5.1 TOML example and its JSON encoding, limit constants,
//!   `MAX_LOCK_DOC_BYTES` / unknown-verb / invalid-TOML refusal codes, and
//!   case-insensitive 64-hex `decode_key_hex`.
//! - Section 5.2 `lock.negated_presented_fact` refusal for negated `scope`/`lock`
//!   subtrees and empty `all-of` (pass) vs empty `any-of` (fail) evaluation semantics.

use std::error::Error;

use id_caps::admission_lock::{
    AdmissionFacts, LockExpr, MAX_INDIRECT_HOPS, MAX_LOCK_DEPTH, MAX_LOCK_DOC_BYTES,
    MAX_LOCK_NODES, MAX_NAME_BYTES, NoLocks, Verb, decode_key_hex, evaluate, parse_lock_doc,
    scope_by_name,
};
use id_caps::world_scopes::WorldScopes;

#[test]
fn section_5_verb_table_and_scope_by_name_match_protocol() {
    assert_eq!(
        Verb::ALL,
        [
            Verb::Enter,
            Verb::Use,
            Verb::Speak,
            Verb::Build,
            Verb::Delegate,
        ]
    );

    let verb_rows = [
        (Verb::Enter, "enter", WorldScopes::JOIN),
        (Verb::Use, "use", WorldScopes::INPUT),
        (Verb::Speak, "speak", WorldScopes::CHAT),
        (Verb::Build, "build", WorldScopes::BUILDER),
        (Verb::Delegate, "delegate", WorldScopes::DELEGATE),
    ];
    for (verb, name, scope) in verb_rows {
        assert_eq!(verb.name(), name);
        assert_eq!(Verb::from_name(name), Some(verb));
        assert_eq!(verb.scope(), scope);
    }
    assert_eq!(Verb::from_name("fly"), None);

    let scopes = [
        ("join", WorldScopes::JOIN),
        ("chat", WorldScopes::CHAT),
        ("input", WorldScopes::INPUT),
        ("delegate", WorldScopes::DELEGATE),
        ("history", WorldScopes::HISTORY),
        ("builder", WorldScopes::BUILDER),
        ("moderator", WorldScopes::MODERATOR),
    ];
    for (name, expected) in scopes {
        assert_eq!(scope_by_name(name), Some(expected));
    }
    assert_eq!(scope_by_name("admin"), None);
}

#[test]
fn section_5_1_parse_lock_doc_example_limits_and_key_hex_decoding() -> Result<(), Box<dyn Error>> {
    assert_eq!(MAX_LOCK_DEPTH, 12);
    assert_eq!(MAX_LOCK_NODES, 128);
    assert_eq!(MAX_INDIRECT_HOPS, 4);
    assert_eq!(MAX_NAME_BYTES, 64);
    assert_eq!(MAX_LOCK_DOC_BYTES, 16_384);

    // Exact Section 5.1 TOML example and JSON encoding parity.
    let example_toml =
        "[lock.speak]\nall-of = [{ role = \"member\" }, { not = { tag = \"muted\" } }]\n";
    let locks = parse_lock_doc(example_toml)?;
    let Some(speak_expr) = locks.get(&Verb::Speak) else {
        return Err("expected Verb::Speak entry in parsed DomainLocks".into());
    };
    let encoded = serde_json::to_string(speak_expr)?;
    assert_eq!(
        encoded,
        r#"{"all-of":[{"role":"member"},{"not":{"tag":"muted"}}]}"#
    );

    // Document exceeding MAX_LOCK_DOC_BYTES fails with lock.too_large before parsing.
    let oversized = " ".repeat(MAX_LOCK_DOC_BYTES + 1);
    let Err(too_large_err) = parse_lock_doc(&oversized) else {
        return Err("expected oversized lock doc to fail".into());
    };
    assert_eq!(too_large_err.code(), "lock.too_large");

    // Unknown verb fails with lock.unknown_verb.
    let Err(unknown_verb_err) = parse_lock_doc("[lock.fly]\nconst = true\n") else {
        return Err("expected unknown verb to fail".into());
    };
    assert_eq!(unknown_verb_err.code(), "lock.unknown_verb");

    // Malformed TOML fails with lock.parse.
    let Err(parse_err) = parse_lock_doc("[lock.enter\nconst = true\n") else {
        return Err("expected invalid TOML to fail".into());
    };
    assert_eq!(parse_err.code(), "lock.parse");

    // Case-insensitive 64-hex key decoding.
    let lower_hex = "0123456789abcdef".repeat(4);
    let upper_hex = lower_hex.to_uppercase();
    assert_eq!(decode_key_hex(&lower_hex), decode_key_hex(&upper_hex));
    assert!(decode_key_hex(&lower_hex).is_some());
    assert!(decode_key_hex(&lower_hex[..63]).is_none());
    assert!(decode_key_hex(&format!("{lower_hex}0")).is_none());
    assert!(decode_key_hex(&format!("{}g", &lower_hex[..63])).is_none());
    Ok(())
}

#[test]
fn section_5_2_negated_presented_fact_and_empty_combinator_semantics() -> Result<(), Box<dyn Error>>
{
    // Negating a scope or lock atom is refused with lock.negated_presented_fact.
    let neg_scope_toml = "[lock.enter]\nnot = { scope = \"join\" }\n";
    let Err(scope_err) = parse_lock_doc(neg_scope_toml) else {
        return Err("expected negated scope to fail".into());
    };
    assert_eq!(scope_err.code(), "lock.negated_presented_fact");

    let neg_lock_toml = "[lock.enter]\nnot = { lock = { domain = \"plaza\", verb = \"enter\" } }\n";
    let Err(lock_err) = parse_lock_doc(neg_lock_toml) else {
        return Err("expected negated lock ref to fail".into());
    };
    assert_eq!(lock_err.code(), "lock.negated_presented_fact");

    // Empty all-of passes; empty any-of fails; deciding is None for both.
    let facts = AdmissionFacts::default();
    let empty_all = evaluate(&LockExpr::AllOf(Vec::new()), &facts, &NoLocks);
    assert!(empty_all.admitted);
    assert!(empty_all.deciding.is_none());

    let empty_any = evaluate(&LockExpr::AnyOf(Vec::new()), &facts, &NoLocks);
    assert!(!empty_any.admitted);
    assert!(empty_any.deciding.is_none());
    Ok(())
}
