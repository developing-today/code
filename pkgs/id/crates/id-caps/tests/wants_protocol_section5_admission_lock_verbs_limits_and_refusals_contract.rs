//! Contract tests for `WANTS_PROTOCOL.md` §5 (Admission locks — §5.1 & §5.2):
//! - All 5 `Verb` variants and their required `WorldScopes` plus all 7 `scope_by_name` mappings
//! - Exact §5.1 limit constants (`MAX_LOCK_DEPTH`, `MAX_LOCK_NODES`, `MAX_INDIRECT_HOPS`,
//!   `MAX_NAME_BYTES`, `MAX_LOCK_DOC_BYTES`) and `decode_key_hex` case-insensitivity
//! - `parse_lock_doc` TOML authoring, JSON serialization shape, and stable `LockError::code()`
//!   refusals (`lock.parse`, `lock.too_large`, `lock.unknown_verb`, `lock.bad_name`,
//!   `lock.bad_key`, `lock.unknown_scope`, `lock.negated_presented_fact`)
//! - `validate_lock` vs `validate_stored_lock` name-compatibility boundary
//!
//! Refs #2341, #31813.

use id_caps::admission_lock::{
    LockExpr, MAX_INDIRECT_HOPS, MAX_LOCK_DEPTH, MAX_LOCK_DOC_BYTES, MAX_LOCK_NODES,
    MAX_NAME_BYTES, Verb, decode_key_hex, parse_lock_doc, scope_by_name, validate_lock,
    validate_stored_lock,
};
use id_caps::world_scopes::WorldScopes;

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn verbs_scopes_and_section5_limits_match_spec() {
    assert_eq!(MAX_LOCK_DEPTH, 12);
    assert_eq!(MAX_LOCK_NODES, 128);
    assert_eq!(MAX_INDIRECT_HOPS, 4);
    assert_eq!(MAX_NAME_BYTES, 64);
    assert_eq!(MAX_LOCK_DOC_BYTES, 16_384);

    let verb_cases = [
        (Verb::Enter, "enter", WorldScopes::JOIN),
        (Verb::Use, "use", WorldScopes::INPUT),
        (Verb::Speak, "speak", WorldScopes::CHAT),
        (Verb::Build, "build", WorldScopes::BUILDER),
        (Verb::Delegate, "delegate", WorldScopes::DELEGATE),
    ];
    assert_eq!(Verb::ALL.len(), 5);
    for (verb, name, scope) in verb_cases {
        assert_eq!(verb.name(), name);
        assert_eq!(verb.scope(), scope);
        assert_eq!(Verb::from_name(name), Some(verb));
    }
    assert_eq!(Verb::from_name("admin"), None);

    let scope_cases = [
        ("join", WorldScopes::JOIN),
        ("chat", WorldScopes::CHAT),
        ("input", WorldScopes::INPUT),
        ("delegate", WorldScopes::DELEGATE),
        ("history", WorldScopes::HISTORY),
        ("builder", WorldScopes::BUILDER),
        ("moderator", WorldScopes::MODERATOR),
    ];
    for (name, scope) in scope_cases {
        assert_eq!(scope_by_name(name), Some(scope));
    }
    assert_eq!(scope_by_name("owner"), None);

    let upper_hex = "AB".repeat(32);
    let lower_hex = "ab".repeat(32);
    assert_eq!(decode_key_hex(&upper_hex), decode_key_hex(&lower_hex));
    assert!(decode_key_hex(&upper_hex).is_some());
    assert!(decode_key_hex("abcd").is_none());
}

#[test]
fn parse_lock_doc_and_refusal_codes_match_section5_tables() -> TestResult {
    let example = r#"
[lock.speak]
all-of = [{ role = "member" }, { not = { tag = "muted" } }]
"#;
    let parsed = parse_lock_doc(example)?;
    let Some(speak_expr) = parsed.get(&Verb::Speak) else {
        return Err("expected [lock.speak] to parse".into());
    };
    let json = serde_json::to_string(speak_expr)?;
    assert_eq!(
        json,
        r#"{"all-of":[{"role":"member"},{"not":{"tag":"muted"}}]}"#
    );

    let refusal_cases = [
        ("[extra]\nfoo = 1\n", "lock.parse"),
        ("[lock.fly]\nconst = true\n", "lock.unknown_verb"),
        ("[lock.speak]\nrole = \" padded \"\n", "lock.bad_name"),
        ("[lock.speak]\nkey = \"not-hex\"\n", "lock.bad_key"),
        ("[lock.speak]\nscope = \"root\"\n", "lock.unknown_scope"),
        (
            "[lock.speak]\nnot = { scope = \"chat\" }\n",
            "lock.negated_presented_fact",
        ),
        (
            "[lock.speak]\nnot = { lock = { domain = \"world\", verb = \"enter\" } }\n",
            "lock.negated_presented_fact",
        ),
    ];
    for (doc, expected_code) in refusal_cases {
        let Err(err) = parse_lock_doc(doc) else {
            return Err(format!("expected {expected_code} refusal for {doc:?}").into());
        };
        assert_eq!(err.code(), expected_code);
    }

    let oversized = format!(
        "[lock.speak]\nconst = true\n# {}",
        "x".repeat(MAX_LOCK_DOC_BYTES)
    );
    assert!(oversized.len() > MAX_LOCK_DOC_BYTES);
    let Err(too_large) = parse_lock_doc(&oversized) else {
        return Err("expected lock.too_large for oversized TOML document".into());
    };
    assert_eq!(too_large.code(), "lock.too_large");

    // Previously persisted names with surrounding whitespace pass validate_stored_lock
    // (length-only check) while failing validate_lock (new-name check).
    let legacy_role = LockExpr::Role(" legacy ".to_owned());
    assert!(validate_stored_lock(&legacy_role).is_ok());
    let Err(bad_new) = validate_lock(&legacy_role) else {
        return Err("expected validate_lock to reject padded role name".into());
    };
    assert_eq!(bad_new.code(), "lock.bad_name");
    Ok(())
}
