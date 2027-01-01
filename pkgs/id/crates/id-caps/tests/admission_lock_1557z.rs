//! Integration tests for declarative admission locks (#21488):
//! fail-closed validation bounds, negation safety, indirect reference
//! cycle/hop enforcement, and deterministic short-circuit evaluation.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::admission_lock::{
    AdmissionFacts, LockError, LockExpr, LockRef, MAX_INDIRECT_HOPS, MAX_LOCK_DEPTH,
    MAX_LOCK_NODES, NoLocks, Verb, evaluate, scope_by_name, validate_lock, validate_references,
};
use id_caps::world_scopes::WorldScopes;

#[test]
fn verb_round_trips_and_scope_mapping_are_stable() {
    for verb in Verb::ALL {
        assert_eq!(Verb::from_name(verb.name()), Some(verb));
    }
    assert_eq!(Verb::from_name("unknown"), None);
    assert_eq!(Verb::Enter.scope(), WorldScopes::JOIN);
    assert_eq!(Verb::Speak.scope(), WorldScopes::CHAT);
    assert_eq!(scope_by_name("moderator"), Some(WorldScopes::MODERATOR));
    assert_eq!(scope_by_name("nonexistent"), None);
}

#[test]
fn validate_lock_enforces_negation_safety_and_structural_bounds() {
    // Negating subject-presented Scope or indirect Lock is forbidden.
    let neg_scope = LockExpr::Not(Box::new(LockExpr::Scope("chat".to_owned())));
    assert_eq!(
        validate_lock(&neg_scope),
        Err(LockError::NegatedPresentedFact)
    );

    let neg_lock = LockExpr::Not(Box::new(LockExpr::Lock(LockRef {
        domain: "room:stage".to_owned(),
        verb: Verb::Speak,
    })));
    assert_eq!(
        validate_lock(&neg_lock),
        Err(LockError::NegatedPresentedFact)
    );

    // Negating world-held Tag is allowed.
    let neg_tag = LockExpr::Not(Box::new(LockExpr::Tag("muted".to_owned())));
    assert_eq!(validate_lock(&neg_tag), Ok(()));

    // Bad names, keys, and scopes fail closed.
    assert_eq!(
        validate_lock(&LockExpr::Role(" admin ".to_owned())),
        Err(LockError::BadName)
    );
    assert_eq!(
        validate_lock(&LockExpr::Key("not-64-hex".to_owned())),
        Err(LockError::BadKey("not-64-hex".to_owned()))
    );
    assert_eq!(
        validate_lock(&LockExpr::Scope("fly".to_owned())),
        Err(LockError::UnknownScope("fly".to_owned()))
    );

    // Depth bound: MAX_LOCK_DEPTH + 1 fails with TooDeep.
    let mut deep = LockExpr::Const(true);
    for _ in 0..MAX_LOCK_DEPTH {
        deep = LockExpr::Not(Box::new(deep));
    }
    assert_eq!(deep.depth(), MAX_LOCK_DEPTH + 1);
    assert_eq!(validate_lock(&deep), Err(LockError::TooDeep));

    // Node count bound: MAX_LOCK_NODES + 1 fails with TooManyNodes.
    let wide = LockExpr::AllOf(vec![LockExpr::Const(true); MAX_LOCK_NODES]);
    assert_eq!(wide.node_count(), MAX_LOCK_NODES + 1);
    assert_eq!(validate_lock(&wide), Err(LockError::TooManyNodes));
}

#[test]
fn validate_references_detects_cycles_and_hop_limit() {
    let a = LockRef {
        domain: "room:a".to_owned(),
        verb: Verb::Enter,
    };
    let b = LockRef {
        domain: "room:b".to_owned(),
        verb: Verb::Enter,
    };

    let mut resolver: BTreeMap<LockRef, LockExpr> = BTreeMap::new();
    resolver.insert(b.clone(), LockExpr::Lock(a.clone()));
    let saving_a = LockExpr::Lock(b.clone());
    assert_eq!(
        validate_references(&a, &saving_a, &resolver),
        Err(LockError::Cycle(a.clone()))
    );

    // Build a chain exceeding MAX_INDIRECT_HOPS.
    let mut chain: BTreeMap<LockRef, LockExpr> = BTreeMap::new();
    for idx in 1..=(MAX_INDIRECT_HOPS + 1) {
        let cur = LockRef {
            domain: format!("room:{idx}"),
            verb: Verb::Use,
        };
        let next = LockRef {
            domain: format!("room:{}", idx + 1),
            verb: Verb::Use,
        };
        chain.insert(cur, LockExpr::Lock(next));
    }
    let root_ref = LockRef {
        domain: "room:0".to_owned(),
        verb: Verb::Use,
    };
    let root_expr = LockExpr::Lock(LockRef {
        domain: "room:1".to_owned(),
        verb: Verb::Use,
    });
    assert_eq!(
        validate_references(&root_ref, &root_expr, &chain),
        Err(LockError::TooManyHops)
    );
}

#[test]
fn evaluate_short_circuits_and_traces_deciding_atom() {
    let mut roles = BTreeSet::new();
    roles.insert("member".to_owned());
    let mut tags = BTreeSet::new();
    tags.insert("muted".to_owned());

    let facts = AdmissionFacts {
        agent: [0x11; 32],
        keys: BTreeSet::new(),
        roles,
        tags,
        members: BTreeSet::new(),
        scopes: Some(WorldScopes::JOIN.union(WorldScopes::CHAT)),
    };

    // Member role passes, but not(tag("muted")) fails and is reported as deciding atom.
    let lock = LockExpr::AllOf(vec![
        LockExpr::Role("member".to_owned()),
        LockExpr::Not(Box::new(LockExpr::Tag("muted".to_owned()))),
        LockExpr::Scope("chat".to_owned()),
    ]);
    let decision = evaluate(&lock, &facts, &NoLocks);
    assert!(!decision.admitted);
    assert_eq!(decision.deciding, Some(LockExpr::Tag("muted".to_owned())));

    // AnyOf passes as soon as Role("member") matches.
    let any_lock = LockExpr::AnyOf(vec![
        LockExpr::Role("admin".to_owned()),
        LockExpr::Role("member".to_owned()),
    ]);
    let ok_decision = evaluate(&any_lock, &facts, &NoLocks);
    assert!(ok_decision.admitted);
    assert_eq!(
        ok_decision.deciding,
        Some(LockExpr::Role("member".to_owned()))
    );
}
