//! Contract tests for `WANTS_PROTOCOL.md` Section 5 (Admission locks):
//! verb-to-scope table, all 7 presented scope names, Section 5 structural limits,
//! all 11 stable `LockError::code()` refusal strings, `parse_lock_doc` schema and
//! size checks, exact depth/node boundaries, and `validate_lock` vs `validate_stored_lock`
//! name compatibility and `not` presented-fact ban.
//!
//! Refs #31813

use id_caps::admission_lock::{
    LockError, LockExpr, LockRef, MAX_INDIRECT_HOPS, MAX_LOCK_DEPTH, MAX_LOCK_DOC_BYTES,
    MAX_LOCK_NODES, MAX_NAME_BYTES, Verb, parse_lock_doc, scope_by_name, validate_lock,
    validate_stored_lock,
};
use id_caps::world_scopes::WorldScopes;

#[test]
fn verb_all_table_names_scopes_and_from_name_roundtrip() {
    let expected: [(Verb, &str, WorldScopes); 5] = [
        (Verb::Enter, "enter", WorldScopes::JOIN),
        (Verb::Use, "use", WorldScopes::INPUT),
        (Verb::Speak, "speak", WorldScopes::CHAT),
        (Verb::Build, "build", WorldScopes::BUILDER),
        (Verb::Delegate, "delegate", WorldScopes::DELEGATE),
    ];

    assert_eq!(Verb::ALL.len(), expected.len());
    for (idx, (verb, name, scope)) in expected.into_iter().enumerate() {
        assert_eq!(Verb::ALL[idx], verb);
        assert_eq!(verb.name(), name);
        assert_eq!(verb.scope(), scope);
        assert_eq!(Verb::from_name(name), Some(verb));
    }

    for invalid in ["", "ENTER", "Speak", "fly", "admin", " enter", "enter "] {
        assert_eq!(Verb::from_name(invalid), None);
    }
}

#[test]
fn scope_by_name_matches_all_seven_presented_scopes_and_rejects_unknown() {
    let expected: [(&str, WorldScopes); 7] = [
        ("join", WorldScopes::JOIN),
        ("chat", WorldScopes::CHAT),
        ("input", WorldScopes::INPUT),
        ("delegate", WorldScopes::DELEGATE),
        ("history", WorldScopes::HISTORY),
        ("builder", WorldScopes::BUILDER),
        ("moderator", WorldScopes::MODERATOR),
    ];

    for (name, scope) in expected {
        assert_eq!(scope_by_name(name), Some(scope));
    }

    for invalid in ["", "JOIN", "Chat", "admin", "owner", " join"] {
        assert_eq!(scope_by_name(invalid), None);
    }
}

#[test]
fn section5_limit_constants_and_all_eleven_lock_error_codes_match_spec() {
    assert_eq!(MAX_LOCK_DEPTH, 12);
    assert_eq!(MAX_LOCK_NODES, 128);
    assert_eq!(MAX_INDIRECT_HOPS, 4);
    assert_eq!(MAX_NAME_BYTES, 64);
    assert_eq!(MAX_LOCK_DOC_BYTES, 16_384);

    let errors: [(LockError, &str); 11] = [
        (LockError::Parse(String::from("bad")), "lock.parse"),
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
            LockError::UnknownScope(String::from("x")),
            "lock.unknown_scope",
        ),
        (
            LockError::NegatedPresentedFact,
            "lock.negated_presented_fact",
        ),
        (
            LockError::Cycle(LockRef {
                domain: String::from("world"),
                verb: Verb::Enter,
            }),
            "lock.cycle",
        ),
        (LockError::TooManyHops, "lock.too_many_hops"),
    ];

    for (err, expected_code) in errors {
        assert_eq!(err.code(), expected_code);
    }
}

#[test]
fn parse_lock_doc_canonical_example_json_shape_and_refusals() -> Result<(), String> {
    let canonical_toml =
        "[lock.speak]\nall-of = [{ role = \"member\" }, { not = { tag = \"muted\" } }]\n";
    let parsed = parse_lock_doc(canonical_toml)
        .map_err(|err| format!("canonical TOML should parse, got: {}", err.code()))?;
    let speak = parsed
        .get(&Verb::Speak)
        .ok_or_else(|| String::from("missing [lock.speak] entry"))?;
    let serialized =
        serde_json::to_string(speak).map_err(|err| format!("JSON serialization failed: {err}"))?;
    assert_eq!(
        serialized,
        r#"{"all-of":[{"role":"member"},{"not":{"tag":"muted"}}]}"#
    );

    let unknown_top = "[extra]\nx = 1\n[lock.speak]\nconst = true\n";
    assert_eq!(
        parse_lock_doc(unknown_top).err().map(|e| e.code()),
        Some("lock.parse")
    );

    let unknown_verb = "[lock.fly]\nconst = true\n";
    assert_eq!(
        parse_lock_doc(unknown_verb).err().map(|e| e.code()),
        Some("lock.unknown_verb")
    );

    let oversized = " ".repeat(MAX_LOCK_DOC_BYTES + 1);
    assert_eq!(
        parse_lock_doc(&oversized).err().map(|e| e.code()),
        Some("lock.too_large")
    );
    Ok(())
}

#[test]
fn validate_lock_enforces_exact_depth_and_node_count_boundaries() {
    let mut exact_depth = LockExpr::Const(true);
    for _ in 1..MAX_LOCK_DEPTH {
        exact_depth = LockExpr::Not(Box::new(exact_depth));
    }
    assert_eq!(exact_depth.depth(), MAX_LOCK_DEPTH);
    assert!(validate_lock(&exact_depth).is_ok());

    let too_deep = LockExpr::Not(Box::new(exact_depth));
    assert_eq!(too_deep.depth(), MAX_LOCK_DEPTH + 1);
    assert_eq!(
        validate_lock(&too_deep).err().map(|e| e.code()),
        Some("lock.too_deep")
    );

    let exact_nodes = LockExpr::AllOf(vec![LockExpr::Const(true); MAX_LOCK_NODES - 1]);
    assert_eq!(exact_nodes.node_count(), MAX_LOCK_NODES);
    assert!(validate_lock(&exact_nodes).is_ok());

    let too_many_nodes = LockExpr::AllOf(vec![LockExpr::Const(true); MAX_LOCK_NODES]);
    assert_eq!(too_many_nodes.node_count(), MAX_LOCK_NODES + 1);
    assert_eq!(
        validate_lock(&too_many_nodes).err().map(|e| e.code()),
        Some("lock.too_many_nodes")
    );
}

#[test]
fn validate_lock_vs_stored_name_compat_and_not_presented_fact_ban() {
    let legacy_role = LockExpr::Role(String::from(" legacy "));
    assert_eq!(
        validate_lock(&legacy_role).err().map(|e| e.code()),
        Some("lock.bad_name")
    );
    assert!(validate_stored_lock(&legacy_role).is_ok());

    let overlong_role = LockExpr::Role("r".repeat(MAX_NAME_BYTES + 1));
    assert_eq!(
        validate_lock(&overlong_role).err().map(|e| e.code()),
        Some("lock.bad_name")
    );
    assert_eq!(
        validate_stored_lock(&overlong_role).err().map(|e| e.code()),
        Some("lock.bad_name")
    );

    let negated_scope = LockExpr::Not(Box::new(LockExpr::Scope(String::from("chat"))));
    assert_eq!(
        validate_lock(&negated_scope).err().map(|e| e.code()),
        Some("lock.negated_presented_fact")
    );

    let negated_lock = LockExpr::Not(Box::new(LockExpr::Lock(LockRef {
        domain: String::from("room-a"),
        verb: Verb::Enter,
    })));
    assert_eq!(
        validate_lock(&negated_lock).err().map(|e| e.code()),
        Some("lock.negated_presented_fact")
    );
}
