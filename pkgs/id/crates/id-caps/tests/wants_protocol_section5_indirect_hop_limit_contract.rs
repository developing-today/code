//! Contract tests for `WANTS_PROTOCOL.md` §5 (`Admission locks` — `MAX_INDIRECT_HOPS = 4`
//! enforcement at save time and evaluation time):
//! - A 4-hop indirect chain (`d0 -> d1 -> d2 -> d3 -> d4`) passes `validate_references` and
//!   evaluates to `admitted == true` when `d4` is `Const(true)`
//! - A 5-hop indirect chain (`d0 -> d1 -> d2 -> d3 -> d4 -> d5`) fails `validate_references`
//!   with `LockError::TooManyHops` and evaluates to `admitted == false`
//!
//! Refs #2341, #31813.

use std::collections::BTreeMap;

use id_caps::admission_lock::{
    AdmissionFacts, LockError, LockExpr, LockRef, MAX_INDIRECT_HOPS, Verb, evaluate,
    validate_references,
};

fn lock_ref(domain: &str) -> LockRef {
    LockRef {
        domain: domain.into(),
        verb: Verb::Enter,
    }
}

#[test]
fn indirect_chain_enforces_max_indirect_hops_at_save_and_eval() {
    assert_eq!(MAX_INDIRECT_HOPS, 4);

    let mut locks: BTreeMap<LockRef, LockExpr> = BTreeMap::new();
    locks.insert(lock_ref("d4"), LockExpr::Const(true));
    for i in (1..4).rev() {
        locks.insert(
            lock_ref(&format!("d{i}")),
            LockExpr::Lock(lock_ref(&format!("d{}", i + 1))),
        );
    }

    let root_at = lock_ref("d0");
    let root_expr = LockExpr::Lock(lock_ref("d1"));
    assert!(validate_references(&root_at, &root_expr, &locks).is_ok());
    assert!(evaluate(&root_expr, &AdmissionFacts::default(), &locks).admitted);

    locks.insert(lock_ref("d4"), LockExpr::Lock(lock_ref("d5")));
    locks.insert(lock_ref("d5"), LockExpr::Const(true));

    assert_eq!(
        validate_references(&root_at, &root_expr, &locks),
        Err(LockError::TooManyHops)
    );
    assert!(!evaluate(&root_expr, &AdmissionFacts::default(), &locks).admitted);
}
