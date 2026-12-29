//! Contract tests for `WANTS_PROTOCOL.md` Section 5 (Admission locks):
//! - Section 5 verb-to-world-scope table (`Verb::ALL`, `Verb::name`,
//!   `Verb::from_name`, `Verb::scope`).
//! - Section 5.1 presented `scope` names (`scope_by_name`) and
//!   `lock.unknown_scope` rejection.
//! - Section 5.1 & 5.2 exact `MAX_LOCK_DEPTH` (12, `lock.too_deep`) and
//!   `MAX_LOCK_NODES` (128, `lock.too_many_nodes`) boundaries.

use id_caps::admission_lock::{
    LockError, LockExpr, MAX_LOCK_DEPTH, MAX_LOCK_NODES, Verb, scope_by_name, validate_lock,
};
use id_caps::world_scopes::WorldScopes;

#[test]
fn section5_verb_table_and_required_world_scopes_match_spec() {
    let expected = [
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
        assert_eq!(Verb::from_name(name), Some(verb));
        assert_eq!(verb.scope(), scope);
    }

    assert_eq!(Verb::from_name(""), None);
    assert_eq!(Verb::from_name("ENTER"), None);
    assert_eq!(Verb::from_name("moderate"), None);
}

#[test]
fn presented_scope_names_match_spec_and_unknown_scopes_refuse() {
    let valid_scopes = [
        ("join", WorldScopes::JOIN),
        ("chat", WorldScopes::CHAT),
        ("input", WorldScopes::INPUT),
        ("delegate", WorldScopes::DELEGATE),
        ("history", WorldScopes::HISTORY),
        ("builder", WorldScopes::BUILDER),
        ("moderator", WorldScopes::MODERATOR),
    ];

    for (name, expected_scope) in valid_scopes {
        assert_eq!(scope_by_name(name), Some(expected_scope));
        assert_eq!(
            validate_lock(&LockExpr::Scope(String::from(name))),
            Ok(())
        );
    }

    for invalid in ["", "JOIN", "admin", "root", "owner"] {
        assert_eq!(scope_by_name(invalid), None);
        let res = validate_lock(&LockExpr::Scope(String::from(invalid)));
        assert_eq!(res, Err(LockError::UnknownScope(String::from(invalid))));
        if let Err(err) = res {
            assert_eq!(err.code(), "lock.unknown_scope");
        }
    }
}

#[test]
fn max_lock_depth_and_max_lock_nodes_boundaries_enforce_refusal_codes() {
    assert_eq!(MAX_LOCK_DEPTH, 12);
    assert_eq!(MAX_LOCK_NODES, 128);

    // Atom has depth 1; wrapping MAX_LOCK_DEPTH - 1 times reaches exact depth 12.
    let mut at_max_depth = LockExpr::Const(true);
    for _ in 1..MAX_LOCK_DEPTH {
        at_max_depth = LockExpr::AllOf(vec![at_max_depth]);
    }
    assert_eq!(validate_lock(&at_max_depth), Ok(()));

    let too_deep = LockExpr::AllOf(vec![at_max_depth]);
    let deep_res = validate_lock(&too_deep);
    assert_eq!(deep_res, Err(LockError::TooDeep));
    if let Err(err) = deep_res {
        assert_eq!(err.code(), "lock.too_deep");
    }

    // 1 root AllOf + (MAX_LOCK_NODES - 1) leaves = exact 128 nodes.
    let at_max_nodes = LockExpr::AllOf(vec![LockExpr::Const(true); MAX_LOCK_NODES - 1]);
    assert_eq!(validate_lock(&at_max_nodes), Ok(()));

    let too_many = LockExpr::AllOf(vec![LockExpr::Const(true); MAX_LOCK_NODES]);
    let nodes_res = validate_lock(&too_many);
    assert_eq!(nodes_res, Err(LockError::TooManyNodes));
    if let Err(err) = nodes_res {
        assert_eq!(err.code(), "lock.too_many_nodes");
    }
}
