//! Contract tests for `WANTS_PROTOCOL.md` §5 (`Admission locks` — indirect reference cycle
//! detection and missing-lock evaluation):
//! - Direct self-reference (`a -> a`) fails `validate_references` with `LockError::Cycle(a)`
//! - Two-node indirect cycle (`a -> b -> a`) fails `validate_references` with
//!   `LockError::Cycle(a)`
//! - Reference to a missing lock is accepted by `validate_references` and evaluates to
//!   `admitted == false` under `NoLocks`
//!
//! Refs #2341, #31813.

use std::collections::BTreeMap;

use id_caps::admission_lock::{
    AdmissionFacts, LockError, LockExpr, LockRef, NoLocks, Verb, evaluate, validate_references,
};

fn lock_ref(domain: &str) -> LockRef {
    LockRef {
        domain: domain.into(),
        verb: Verb::Enter,
    }
}

#[test]
fn validate_references_rejects_self_and_two_node_cycles_and_allows_missing() {
    let a = lock_ref("a");
    let b = lock_ref("b");
    let missing = lock_ref("missing");

    assert_eq!(
        validate_references(&a, &LockExpr::Lock(a.clone()), &NoLocks),
        Err(LockError::Cycle(a.clone()))
    );

    let mut locks: BTreeMap<LockRef, LockExpr> = BTreeMap::new();
    locks.insert(b.clone(), LockExpr::Lock(a.clone()));
    assert_eq!(
        validate_references(&a, &LockExpr::Lock(b), &locks),
        Err(LockError::Cycle(a.clone()))
    );

    let to_missing = LockExpr::Lock(missing);
    assert!(validate_references(&a, &to_missing, &NoLocks).is_ok());
    assert!(!evaluate(&to_missing, &AdmissionFacts::default(), &NoLocks).admitted);
}
