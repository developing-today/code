//! Contract tests for `WANTS_PROTOCOL.md` §5.1 & §5.2 (Expression depth, node-count, and
//! reference-collection bounds):
//! - Atom depth is `1`; nesting to `MAX_LOCK_DEPTH` (`12`) passes `validate_lock`, while depth
//!   `13` is refused with `lock.too_deep`
//! - `MAX_LOCK_NODES` (`128`) nodes passes `validate_lock`, while `129` nodes is refused with
//!   `lock.too_many_nodes`
//! - `LockExpr::references()` deduplicates and orders indirect `LockRef` targets deterministically
//!
//! Refs #2341, #31813.

use id_caps::admission_lock::{
    LockExpr, LockRef, MAX_LOCK_DEPTH, MAX_LOCK_NODES, Verb, validate_lock,
};

#[test]
fn depth_limit_passes_at_max_and_refuses_at_max_plus_one() {
    let mut expr = LockExpr::Const(true);
    assert_eq!(expr.depth(), 1);
    assert_eq!(expr.node_count(), 1);

    for _ in 1..MAX_LOCK_DEPTH {
        expr = LockExpr::Not(Box::new(expr));
    }
    assert_eq!(expr.depth(), MAX_LOCK_DEPTH);
    assert!(validate_lock(&expr).is_ok());

    let too_deep = LockExpr::Not(Box::new(expr));
    assert_eq!(too_deep.depth(), MAX_LOCK_DEPTH + 1);
    let err = validate_lock(&too_deep);
    assert!(err.is_err());
    if let Err(e) = err {
        assert_eq!(e.code(), "lock.too_deep");
    }
}

#[test]
fn node_count_limit_passes_at_max_and_refuses_at_max_plus_one() {
    let at_limit = LockExpr::AllOf(vec![LockExpr::Const(true); MAX_LOCK_NODES - 1]);
    assert_eq!(at_limit.node_count(), MAX_LOCK_NODES);
    assert!(validate_lock(&at_limit).is_ok());

    let over_limit = LockExpr::AllOf(vec![LockExpr::Const(true); MAX_LOCK_NODES]);
    assert_eq!(over_limit.node_count(), MAX_LOCK_NODES + 1);
    let err = validate_lock(&over_limit);
    assert!(err.is_err());
    if let Err(e) = err {
        assert_eq!(e.code(), "lock.too_many_nodes");
    }
}

#[test]
fn references_collects_and_deduplicates_nested_lock_refs() {
    let a = LockRef {
        domain: "alpha".to_owned(),
        verb: Verb::Enter,
    };
    let b = LockRef {
        domain: "beta".to_owned(),
        verb: Verb::Speak,
    };
    let expr = LockExpr::AnyOf(vec![
        LockExpr::Lock(b.clone()),
        LockExpr::AllOf(vec![LockExpr::Lock(a.clone()), LockExpr::Lock(b.clone())]),
    ]);
    let refs = expr.references();
    assert_eq!(refs.len(), 2);
    assert!(refs.contains(&a));
    assert!(refs.contains(&b));
}
