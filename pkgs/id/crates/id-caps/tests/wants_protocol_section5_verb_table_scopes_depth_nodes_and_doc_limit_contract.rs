//! Contract tests pinning `WANTS_PROTOCOL.md` Section 5 verb-to-scope table,
//! presented scope names, `MAX_LOCK_DEPTH` (12) / `MAX_LOCK_NODES` (128), and
//! `parse_lock_doc` `MAX_LOCK_DOC_BYTES` (16384), unknown-verb, and unknown-table
//! refusal codes.
//!
//! Refs #31813

use id_caps::admission_lock::{
    LockError, LockExpr, MAX_LOCK_DEPTH, MAX_LOCK_DOC_BYTES, MAX_LOCK_NODES, Verb, parse_lock_doc,
    scope_by_name, validate_lock,
};
use id_caps::world_scopes::WorldScopes;

#[test]
fn verb_table_and_presented_scope_names_match_section5() {
    assert_eq!(Verb::ALL.len(), 5);
    let expected_verbs: [(Verb, &str, WorldScopes); 5] = [
        (Verb::Enter, "enter", WorldScopes::JOIN),
        (Verb::Use, "use", WorldScopes::INPUT),
        (Verb::Speak, "speak", WorldScopes::CHAT),
        (Verb::Build, "build", WorldScopes::BUILDER),
        (Verb::Delegate, "delegate", WorldScopes::DELEGATE),
    ];

    for (idx, (verb, name, scope)) in expected_verbs.iter().enumerate() {
        assert_eq!(Verb::ALL[idx], *verb);
        assert_eq!(verb.name(), *name);
        assert_eq!(Verb::from_name(name), Some(*verb));
        assert_eq!(verb.scope(), *scope);
    }
    assert_eq!(Verb::from_name("admin"), None);
    assert_eq!(Verb::from_name("ENTER"), None);

    let expected_scopes: [(&str, WorldScopes); 7] = [
        ("join", WorldScopes::JOIN),
        ("chat", WorldScopes::CHAT),
        ("input", WorldScopes::INPUT),
        ("delegate", WorldScopes::DELEGATE),
        ("history", WorldScopes::HISTORY),
        ("builder", WorldScopes::BUILDER),
        ("moderator", WorldScopes::MODERATOR),
    ];
    for (scope_name, scope_val) in expected_scopes {
        assert_eq!(scope_by_name(scope_name), Some(scope_val));
        assert!(validate_lock(&LockExpr::Scope(String::from(scope_name))).is_ok());
    }
    assert_eq!(scope_by_name("admin"), None);
    assert_eq!(scope_by_name("JOIN"), None);
    assert!(matches!(
        validate_lock(&LockExpr::Scope(String::from("admin"))),
        Err(LockError::UnknownScope(_))
    ));
    assert_eq!(
        LockError::UnknownScope(String::new()).code(),
        "lock.unknown_scope"
    );
}

#[test]
fn max_lock_depth_and_max_lock_nodes_exact_boundaries() {
    assert_eq!(MAX_LOCK_DEPTH, 12);
    assert_eq!(MAX_LOCK_NODES, 128);

    // Atom depth is 1; wrap in 11 `AllOf` layers to hit exact depth 12.
    let mut expr = LockExpr::Const(true);
    assert_eq!(expr.depth(), 1);
    for _ in 1..MAX_LOCK_DEPTH {
        expr = LockExpr::AllOf(vec![expr]);
    }
    assert_eq!(expr.depth(), MAX_LOCK_DEPTH);
    assert!(validate_lock(&expr).is_ok());

    let too_deep = LockExpr::AllOf(vec![expr]);
    assert_eq!(too_deep.depth(), MAX_LOCK_DEPTH + 1);
    assert!(matches!(validate_lock(&too_deep), Err(LockError::TooDeep)));
    assert_eq!(LockError::TooDeep.code(), "lock.too_deep");

    // 1 root `AllOf` + 127 children = 128 nodes (exact boundary).
    let max_nodes_expr = LockExpr::AllOf(vec![LockExpr::Const(true); MAX_LOCK_NODES - 1]);
    assert_eq!(max_nodes_expr.node_count(), MAX_LOCK_NODES);
    assert!(validate_lock(&max_nodes_expr).is_ok());

    // 1 root `AllOf` + 128 children = 129 nodes (exceeds limit).
    let too_many_nodes = LockExpr::AllOf(vec![LockExpr::Const(true); MAX_LOCK_NODES]);
    assert_eq!(too_many_nodes.node_count(), MAX_LOCK_NODES + 1);
    assert!(matches!(
        validate_lock(&too_many_nodes),
        Err(LockError::TooManyNodes)
    ));
    assert_eq!(LockError::TooManyNodes.code(), "lock.too_many_nodes");
}

#[test]
fn parse_lock_doc_size_limit_unknown_verb_and_unknown_table_refusals() {
    assert_eq!(MAX_LOCK_DOC_BYTES, 16_384);

    let base = "[lock.enter]\nconst = true\n";
    let exact_pad = MAX_LOCK_DOC_BYTES - base.len();
    let exact_doc = format!("{base}{}", " ".repeat(exact_pad));
    assert_eq!(exact_doc.len(), MAX_LOCK_DOC_BYTES);
    assert!(parse_lock_doc(&exact_doc).is_ok());

    let oversized_doc = format!("{exact_doc} ");
    assert_eq!(oversized_doc.len(), MAX_LOCK_DOC_BYTES + 1);
    assert!(matches!(
        parse_lock_doc(&oversized_doc),
        Err(LockError::TooLarge)
    ));
    assert_eq!(LockError::TooLarge.code(), "lock.too_large");

    assert!(matches!(
        parse_lock_doc("[lock.admin]\nconst = true\n"),
        Err(LockError::UnknownVerb(_))
    ));
    assert_eq!(
        LockError::UnknownVerb(String::new()).code(),
        "lock.unknown_verb"
    );

    assert!(matches!(
        parse_lock_doc("[extra]\nfoo = 1\n"),
        Err(LockError::Parse(_))
    ));
    assert_eq!(LockError::Parse(String::new()).code(), "lock.parse");
}
