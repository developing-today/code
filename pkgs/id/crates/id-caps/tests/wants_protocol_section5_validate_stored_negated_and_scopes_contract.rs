//! Contract tests pinning `WANTS_PROTOCOL.md` §5 (`Admission locks`):
//! - `validate_lock` vs `validate_stored_lock` whitespace, control-char, and `MAX_NAME_BYTES`
//!   length rules across `Role`, `Tag`, and `Lock.domain`.
//! - `NegatedPresentedFact` rejection for `Scope` and `Lock` anywhere inside a `Not` subtree,
//!   contrasted with allowed negations (`Role`, `Tag`, `Key`, `Member`, `Const`).
//! - Exact `MAX_LOCK_DEPTH` (12) and `MAX_LOCK_NODES` (128) boundaries.
//! - All 7 `scope_by_name` mappings, `Verb::ALL` (5 verbs) round-trips, and `UnknownScope` refusal.

use id_caps::admission_lock::{
    LockError, LockExpr, LockRef, MAX_LOCK_DEPTH, MAX_LOCK_NODES, MAX_NAME_BYTES, Verb,
    scope_by_name, validate_lock, validate_stored_lock,
};
use id_caps::world_scopes::WorldScopes;

fn lock_ref(domain: &str, verb: Verb) -> LockRef {
    LockRef {
        domain: String::from(domain),
        verb,
    }
}

#[test]
fn validate_lock_vs_validate_stored_lock_whitespace_control_and_length_edges() {
    assert_eq!(MAX_NAME_BYTES, 64);

    let legacy_bad_names = [" member", "member ", "a\nb", "a\x00b"];
    for name in legacy_bad_names {
        let cases = [
            LockExpr::Role(String::from(name)),
            LockExpr::Tag(String::from(name)),
            LockExpr::Lock(lock_ref(name, Verb::Enter)),
        ];
        for expr in cases {
            let new_err = validate_lock(&expr);
            assert_eq!(new_err, Err(LockError::BadName));
            if let Err(err) = new_err {
                assert_eq!(err.code(), "lock.bad_name");
            }
            // Previously persisted names use length-only validation so older journals still open.
            assert!(validate_stored_lock(&expr).is_ok());
        }
    }

    let exact_max = "n".repeat(MAX_NAME_BYTES);
    assert!(validate_lock(&LockExpr::Role(exact_max.clone())).is_ok());
    assert!(validate_stored_lock(&LockExpr::Role(exact_max)).is_ok());

    let too_long = "n".repeat(MAX_NAME_BYTES.saturating_add(1));
    for bad in [String::new(), too_long] {
        for expr in [
            LockExpr::Role(bad.clone()),
            LockExpr::Tag(bad.clone()),
            LockExpr::Lock(lock_ref(&bad, Verb::Speak)),
        ] {
            assert_eq!(validate_lock(&expr), Err(LockError::BadName));
            assert_eq!(validate_stored_lock(&expr), Err(LockError::BadName));
        }
    }
}

#[test]
fn validate_lock_negated_presented_fact_deep_subtree_and_allowed_negations() {
    let target = lock_ref("room-1", Verb::Use);
    let forbidden = [
        LockExpr::Not(Box::new(LockExpr::Scope(String::from("join")))),
        LockExpr::Not(Box::new(LockExpr::AllOf(vec![
            LockExpr::Role(String::from("ok")),
            LockExpr::Scope(String::from("chat")),
        ]))),
        LockExpr::Not(Box::new(LockExpr::Lock(target.clone()))),
        LockExpr::Not(Box::new(LockExpr::AnyOf(vec![
            LockExpr::Const(false),
            LockExpr::Lock(target),
        ]))),
    ];

    for expr in forbidden {
        let new_err = validate_lock(&expr);
        assert_eq!(new_err, Err(LockError::NegatedPresentedFact));
        if let Err(err) = new_err {
            assert_eq!(err.code(), "lock.negated_presented_fact");
        }
        assert_eq!(
            validate_stored_lock(&expr),
            Err(LockError::NegatedPresentedFact)
        );
    }

    let valid_hex = "aB".repeat(32);
    let allowed = [
        LockExpr::Not(Box::new(LockExpr::Role(String::from("ok")))),
        LockExpr::Not(Box::new(LockExpr::Tag(String::from("muted")))),
        LockExpr::Not(Box::new(LockExpr::Key(valid_hex.clone()))),
        LockExpr::Not(Box::new(LockExpr::Member(valid_hex))),
        LockExpr::Not(Box::new(LockExpr::Const(true))),
    ];
    for expr in allowed {
        assert!(validate_lock(&expr).is_ok());
    }
}

#[test]
fn validate_lock_exact_depth_12_and_node_count_128_boundaries() {
    assert_eq!(MAX_LOCK_DEPTH, 12);
    assert_eq!(MAX_LOCK_NODES, 128);

    // Atom depth is 1; wrapping in 11 Not layers yields exact depth 12.
    let mut depth_12 = LockExpr::Const(true);
    for _ in 1..MAX_LOCK_DEPTH {
        depth_12 = LockExpr::Not(Box::new(depth_12));
    }
    assert_eq!(depth_12.depth(), MAX_LOCK_DEPTH);
    assert!(validate_lock(&depth_12).is_ok());

    let depth_13 = LockExpr::Not(Box::new(depth_12));
    assert_eq!(depth_13.depth(), MAX_LOCK_DEPTH.saturating_add(1));
    let deep_err = validate_lock(&depth_13);
    assert_eq!(deep_err, Err(LockError::TooDeep));
    if let Err(err) = deep_err {
        assert_eq!(err.code(), "lock.too_deep");
    }

    // AllOf root (1 node) + 127 Const children = exact 128 nodes.
    let nodes_128 = LockExpr::AllOf(vec![
        LockExpr::Const(true);
        MAX_LOCK_NODES.saturating_sub(1)
    ]);
    assert_eq!(nodes_128.node_count(), MAX_LOCK_NODES);
    assert!(validate_lock(&nodes_128).is_ok());

    let nodes_129 = LockExpr::AllOf(vec![LockExpr::Const(true); MAX_LOCK_NODES]);
    assert_eq!(nodes_129.node_count(), MAX_LOCK_NODES.saturating_add(1));
    let nodes_err = validate_lock(&nodes_129);
    assert_eq!(nodes_err, Err(LockError::TooManyNodes));
    if let Err(err) = nodes_err {
        assert_eq!(err.code(), "lock.too_many_nodes");
    }
}

#[test]
fn scope_by_name_all_seven_scopes_and_verb_scope_roundtrip() {
    let scope_cases = [
        ("join", WorldScopes::JOIN),
        ("chat", WorldScopes::CHAT),
        ("input", WorldScopes::INPUT),
        ("delegate", WorldScopes::DELEGATE),
        ("history", WorldScopes::HISTORY),
        ("builder", WorldScopes::BUILDER),
        ("moderator", WorldScopes::MODERATOR),
    ];
    for (name, expected) in scope_cases {
        assert_eq!(scope_by_name(name), Some(expected));
        assert!(validate_lock(&LockExpr::Scope(String::from(name))).is_ok());
    }

    assert_eq!(scope_by_name("JOIN"), None);
    assert_eq!(scope_by_name("admin"), None);
    let scope_err = validate_lock(&LockExpr::Scope(String::from("JOIN")));
    assert_eq!(
        scope_err,
        Err(LockError::UnknownScope(String::from("JOIN")))
    );
    if let Err(err) = scope_err {
        assert_eq!(err.code(), "lock.unknown_scope");
    }

    assert_eq!(Verb::ALL.len(), 5);
    let verb_cases = [
        (Verb::Enter, "enter", WorldScopes::JOIN),
        (Verb::Use, "use", WorldScopes::INPUT),
        (Verb::Speak, "speak", WorldScopes::CHAT),
        (Verb::Build, "build", WorldScopes::BUILDER),
        (Verb::Delegate, "delegate", WorldScopes::DELEGATE),
    ];
    for (verb, name, expected_scope) in verb_cases {
        assert_eq!(verb.name(), name);
        assert_eq!(Verb::from_name(name), Some(verb));
        assert_eq!(verb.scope(), expected_scope);
    }
    assert_eq!(Verb::from_name("ENTER"), None);
}
