//! Contract tests for `WANTS_PROTOCOL.md` Section 5 (`Admission locks`):
//! verb-to-scope table, exact `MAX_LOCK_DEPTH` / `MAX_LOCK_NODES` /
//! `MAX_LOCK_DOC_BYTES` boundaries, `parse_lock_doc` schema refusals, and
//! canonical JSON expression encoding.

use anyhow::{Result, bail};
use id_caps::admission_lock::{
    LockError, LockExpr, MAX_LOCK_DEPTH, MAX_LOCK_DOC_BYTES, MAX_LOCK_NODES, Verb, parse_lock_doc,
    validate_lock,
};
use id_caps::world_scopes::WorldScopes;

#[test]
fn verb_table_matches_section5_names_and_required_world_scopes() {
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
        assert_eq!(verb.scope(), scope);
        assert_eq!(Verb::from_name(name), Some(verb));
        assert_eq!(format!("{verb}"), name);
    }
    assert_eq!(Verb::from_name("ENTER"), None);
    assert_eq!(Verb::from_name("fly"), None);
    assert_eq!(Verb::from_name(""), None);
}

#[test]
fn lock_depth_and_node_count_enforce_exact_maximums() {
    assert_eq!(MAX_LOCK_DEPTH, 12);
    assert_eq!(MAX_LOCK_NODES, 128);

    // Atom has depth 1 and node_count 1.
    let atom = LockExpr::Const(true);
    assert_eq!(atom.depth(), 1);
    assert_eq!(atom.node_count(), 1);
    assert!(validate_lock(&atom).is_ok());

    // 11 Not wrappers around an atom -> depth 12 (legal).
    let mut expr = LockExpr::Const(true);
    for _ in 0..(MAX_LOCK_DEPTH - 1) {
        expr = LockExpr::Not(Box::new(expr));
    }
    assert_eq!(expr.depth(), MAX_LOCK_DEPTH);
    assert_eq!(expr.node_count(), MAX_LOCK_DEPTH);
    assert!(validate_lock(&expr).is_ok());

    // One more Not wrapper -> depth 13 (refused with lock.too_deep).
    let too_deep = LockExpr::Not(Box::new(expr));
    assert_eq!(too_deep.depth(), MAX_LOCK_DEPTH + 1);
    let deep_res = validate_lock(&too_deep);
    assert_eq!(deep_res, Err(LockError::TooDeep));
    if let Err(err) = deep_res {
        assert_eq!(err.code(), "lock.too_deep");
    }

    // AllOf with 127 atom children -> 128 total nodes (legal).
    let max_nodes_expr = LockExpr::AllOf(vec![LockExpr::Const(true); MAX_LOCK_NODES - 1]);
    assert_eq!(max_nodes_expr.node_count(), MAX_LOCK_NODES);
    assert!(validate_lock(&max_nodes_expr).is_ok());

    // AllOf with 128 atom children -> 129 total nodes (refused with lock.too_many_nodes).
    let over_nodes_expr = LockExpr::AllOf(vec![LockExpr::Const(true); MAX_LOCK_NODES]);
    assert_eq!(over_nodes_expr.node_count(), MAX_LOCK_NODES + 1);
    let nodes_res = validate_lock(&over_nodes_expr);
    assert_eq!(nodes_res, Err(LockError::TooManyNodes));
    if let Err(err) = nodes_res {
        assert_eq!(err.code(), "lock.too_many_nodes");
    }
}

#[test]
fn parse_lock_doc_enforces_byte_limit_schema_and_canonical_json_encoding() -> Result<()> {
    assert_eq!(MAX_LOCK_DOC_BYTES, 16_384);

    let base_doc =
        "[lock.speak]\nall-of = [{ role = \"member\" }, { not = { tag = \"muted\" } }]\n";
    let pad_len = MAX_LOCK_DOC_BYTES - base_doc.len();
    let exact_doc = format!("{base_doc}{}", " ".repeat(pad_len));
    assert_eq!(exact_doc.len(), MAX_LOCK_DOC_BYTES);

    let parsed = match parse_lock_doc(&exact_doc) {
        Ok(locks) => locks,
        Err(err) => bail!("expected exact-limit doc to parse, got {err}"),
    };
    let speak_lock = match parsed.get(&Verb::Speak) {
        Some(expr) => expr,
        None => bail!("expected Verb::Speak lock in parsed DomainLocks"),
    };
    let encoded_json = serde_json::to_string(speak_lock)?;
    assert_eq!(
        encoded_json,
        r#"{"all-of":[{"role":"member"},{"not":{"tag":"muted"}}]}"#
    );

    // 1 byte over MAX_LOCK_DOC_BYTES fails with lock.too_large before TOML parsing.
    let over_doc = format!("{exact_doc} ");
    assert_eq!(over_doc.len(), MAX_LOCK_DOC_BYTES + 1);
    let too_large = parse_lock_doc(&over_doc);
    assert_eq!(too_large, Err(LockError::TooLarge));
    if let Err(err) = too_large {
        assert_eq!(err.code(), "lock.too_large");
    }

    // Unknown top-level TOML table is rejected with lock.parse.
    let unknown_table = "[extra]\nfoo = 1\n[lock.speak]\nconst = true\n";
    match parse_lock_doc(unknown_table) {
        Err(err @ LockError::Parse(_)) => assert_eq!(err.code(), "lock.parse"),
        other => bail!("expected LockError::Parse for unknown top-level table, got {other:?}"),
    }

    // Unknown verb under [lock.<verb>] is rejected with lock.unknown_verb.
    let unknown_verb = "[lock.fly]\nconst = true\n";
    let verb_res = parse_lock_doc(unknown_verb);
    assert_eq!(verb_res, Err(LockError::UnknownVerb(String::from("fly"))));
    if let Err(err) = verb_res {
        assert_eq!(err.code(), "lock.unknown_verb");
    }
    Ok(())
}
