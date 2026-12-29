//! Contract tests for `WANTS_PROTOCOL.md` §5.2 (Save refusals and evaluation):
//! - `validate_references` permits saving a missing reference, rejects direct/indirect cycles
//!   with `lock.cycle`, and rejects chains exceeding `MAX_INDIRECT_HOPS` (4) with
//!   `lock.too_many_hops`
//! - `evaluate` semantics: empty `all-of` passes, empty `any-of` fails, missing indirect
//!   reference evaluates false, unknown role/tag/member evaluates false, and another `any-of`
//!   branch can still admit
//!
//! Refs #2341, #31813.

use std::collections::BTreeMap;

use id_caps::admission_lock::{
    AdmissionFacts, LockExpr, LockRef, LockResolver, NoLocks, Verb, evaluate, validate_references,
};

struct MapResolver(BTreeMap<(String, Verb), LockExpr>);

impl LockResolver for MapResolver {
    fn lock(&self, domain: &str, verb: Verb) -> Option<&LockExpr> {
        self.0.get(&(domain.to_owned(), verb))
    }
}

#[test]
fn validate_references_allows_missing_and_rejects_cycles_and_hop_overflow() {
    let at = LockRef {
        domain: "room-a".to_owned(),
        verb: Verb::Enter,
    };

    // Missing reference is legal to save.
    let missing_ref = LockExpr::Lock(LockRef {
        domain: "ghost".to_owned(),
        verb: Verb::Enter,
    });
    assert!(validate_references(&at, &missing_ref, &NoLocks).is_ok());

    // Self-cycle is refused with lock.cycle.
    let self_cycle = LockExpr::Lock(at.clone());
    let cycle_err = validate_references(&at, &self_cycle, &NoLocks);
    assert!(cycle_err.is_err());
    if let Err(err) = cycle_err {
        assert_eq!(err.code(), "lock.cycle");
    }

    // 5-hop chain (room-a -> h1 -> h2 -> h3 -> h4 -> h5) exceeds MAX_INDIRECT_HOPS (4).
    let mut map = BTreeMap::new();
    for i in 1..=4 {
        map.insert(
            (format!("h{i}"), Verb::Enter),
            LockExpr::Lock(LockRef {
                domain: format!("h{}", i + 1),
                verb: Verb::Enter,
            }),
        );
    }
    map.insert(("h5".to_owned(), Verb::Enter), LockExpr::Const(true));
    let resolver = MapResolver(map);
    let chain = LockExpr::Lock(LockRef {
        domain: "h1".to_owned(),
        verb: Verb::Enter,
    });
    let hop_err = validate_references(&at, &chain, &resolver);
    assert!(hop_err.is_err());
    if let Err(err) = hop_err {
        assert_eq!(err.code(), "lock.too_many_hops");
    }
}

#[test]
fn evaluate_empty_combinators_missing_ref_unknown_facts_and_any_of_fallback() {
    let facts = AdmissionFacts::default();

    let empty_all = evaluate(&LockExpr::AllOf(vec![]), &facts, &NoLocks);
    assert!(empty_all.admitted);
    assert_eq!(empty_all.deciding, None);

    let empty_any = evaluate(&LockExpr::AnyOf(vec![]), &facts, &NoLocks);
    assert!(!empty_any.admitted);
    assert_eq!(empty_any.deciding, None);

    // Missing reference, unknown role, unknown tag, and unknown member all evaluate false.
    let missing = LockExpr::Lock(LockRef {
        domain: "missing".to_owned(),
        verb: Verb::Enter,
    });
    assert!(!evaluate(&missing, &facts, &NoLocks).admitted);
    assert!(!evaluate(&LockExpr::Role("unknown-role".to_owned()), &facts, &NoLocks).admitted);
    assert!(!evaluate(&LockExpr::Tag("unknown-tag".to_owned()), &facts, &NoLocks).admitted);
    assert!(!evaluate(&LockExpr::Member("11".repeat(32)), &facts, &NoLocks).admitted);

    // Those are branch results; another branch of `any-of` can still admit.
    let fallback = LockExpr::AnyOf(vec![
        missing,
        LockExpr::Role("unknown-role".to_owned()),
        LockExpr::Const(true),
    ]);
    assert!(evaluate(&fallback, &facts, &NoLocks).admitted);
}
