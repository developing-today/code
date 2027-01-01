//! Contract tests for `WANTS_PROTOCOL.md` §5.2 (`validate_references` write-time graph checks):
//! - Direct self-cycle and mutual two-domain cycle are refused with `lock.cycle`
//! - Reference to a missing target lock is allowed at save time (`Ok(())`)
//! - Chain of length `MAX_INDIRECT_HOPS` (`4`) passes `validate_references`, while a `5`-hop
//!   chain is refused with `lock.too_many_hops`
//!
//! Refs #2341, #31813.

use std::collections::BTreeMap;

use id_caps::admission_lock::{LockExpr, LockRef, NoLocks, Verb, validate_references};

fn lref(domain: &str, verb: Verb) -> LockRef {
    LockRef {
        domain: domain.to_owned(),
        verb,
    }
}

#[test]
fn validate_references_rejects_self_and_mutual_cycles_and_allows_missing_targets() {
    let a = lref("alpha", Verb::Enter);
    let b = lref("beta", Verb::Enter);

    // Reference to a missing lock is allowed at save time.
    assert!(validate_references(&a, &LockExpr::Lock(b.clone()), &NoLocks).is_ok());

    // Self-reference is refused with `lock.cycle`.
    let self_err = validate_references(&a, &LockExpr::Lock(a.clone()), &NoLocks);
    assert!(self_err.is_err());
    if let Err(err) = self_err {
        assert_eq!(err.code(), "lock.cycle");
    }

    // Mutual cycle: beta -> alpha already stored, now saving alpha -> beta.
    let mut store: BTreeMap<LockRef, LockExpr> = BTreeMap::new();
    store.insert(b.clone(), LockExpr::Lock(a.clone()));
    let mutual_err = validate_references(&a, &LockExpr::Lock(b), &store);
    assert!(mutual_err.is_err());
    if let Err(err) = mutual_err {
        assert_eq!(err.code(), "lock.cycle");
    }
}

#[test]
fn validate_references_passes_at_four_hops_and_refuses_five_with_too_many_hops() {
    let mut store: BTreeMap<LockRef, LockExpr> = BTreeMap::new();
    for i in 1..=4 {
        store.insert(
            lref(&format!("d{i}"), Verb::Enter),
            LockExpr::Lock(lref(&format!("d{}", i + 1), Verb::Enter)),
        );
    }
    store.insert(lref("d5", Verb::Enter), LockExpr::Const(true));

    // root -> d2 -> d3 -> d4 -> d5 is 4 hops (MAX_INDIRECT_HOPS = 4): allowed.
    let root = lref("root", Verb::Enter);
    assert!(validate_references(&root, &LockExpr::Lock(lref("d2", Verb::Enter)), &store).is_ok());

    // root -> d1 -> d2 -> d3 -> d4 -> d5 is 5 hops: refused with `lock.too_many_hops`.
    let over = validate_references(&root, &LockExpr::Lock(lref("d1", Verb::Enter)), &store);
    assert!(over.is_err());
    if let Err(err) = over {
        assert_eq!(err.code(), "lock.too_many_hops");
    }
}
