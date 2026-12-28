//! Contract tests for `WANTS_PROTOCOL.md` Section 5 (`Admission locks`):
//! save-time reference replacement and hop-budget checks in `validate_references`,
//! missing-reference and hop-limit branch fallbacks in `evaluate`, left-to-right
//! short-circuit `deciding` witnesses, and presented `scopes: None` vs. `Some`.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::admission_lock::{
    AdmissionFacts, LockError, LockExpr, LockRef, MAX_INDIRECT_HOPS, NoLocks, Verb, evaluate,
    validate_references,
};

fn lock_ref(domain: &str, verb: Verb) -> LockRef {
    LockRef {
        domain: String::from(domain),
        verb,
    }
}

#[test]
fn validate_references_replaces_existing_entry_and_enforces_cycle_and_hop_limits() {
    assert_eq!(MAX_INDIRECT_HOPS, 4);

    let r0 = lock_ref("d0", Verb::Enter);
    let r1 = lock_ref("d1", Verb::Enter);
    let r2 = lock_ref("d2", Verb::Enter);
    let r3 = lock_ref("d3", Verb::Enter);
    let r4 = lock_ref("d4", Verb::Enter);
    let r5 = lock_ref("d5", Verb::Enter);

    let mut resolver: BTreeMap<LockRef, LockExpr> = BTreeMap::new();
    // Existing stale cycle at r0 -> r1 -> r0; saving a new non-cyclic lock at r0 must succeed.
    resolver.insert(r0.clone(), LockExpr::Lock(r1.clone()));
    resolver.insert(r1.clone(), LockExpr::Lock(r0.clone()));
    assert!(validate_references(&r0, &LockExpr::Const(true), &resolver).is_ok());

    // Direct self-cycle at r0 must fail with lock.cycle.
    let self_cycle = validate_references(&r0, &LockExpr::Lock(r0.clone()), &NoLocks);
    assert_eq!(self_cycle, Err(LockError::Cycle(r0.clone())));
    if let Err(err) = self_cycle {
        assert_eq!(err.code(), "lock.cycle");
    }

    // Two-hop cycle r0 -> r1 -> r0 must fail with lock.cycle.
    let two_hop_cycle = validate_references(&r0, &LockExpr::Lock(r1.clone()), &resolver);
    assert_eq!(two_hop_cycle, Err(LockError::Cycle(r0.clone())));

    // Build a 4-hop chain (r0 -> r1 -> r2 -> r3 -> r4 -> Const(true)): legal at MAX_INDIRECT_HOPS.
    let mut chain: BTreeMap<LockRef, LockExpr> = BTreeMap::new();
    chain.insert(r1.clone(), LockExpr::Lock(r2.clone()));
    chain.insert(r2.clone(), LockExpr::Lock(r3.clone()));
    chain.insert(r3.clone(), LockExpr::Lock(r4.clone()));
    chain.insert(r4.clone(), LockExpr::Const(true));
    assert!(validate_references(&r0, &LockExpr::Lock(r1.clone()), &chain).is_ok());

    // Extending r4 -> r5 makes r0 -> r1 -> r2 -> r3 -> r4 -> r5 (5 hops): refused with lock.too_many_hops.
    chain.insert(r4, LockExpr::Lock(r5));
    let too_many = validate_references(&r0, &LockExpr::Lock(r1), &chain);
    assert_eq!(too_many, Err(LockError::TooManyHops));
    if let Err(err) = too_many {
        assert_eq!(err.code(), "lock.too_many_hops");
    }
}

#[test]
fn missing_reference_and_hop_limit_fall_back_as_false_branches_in_any_of() {
    let missing = lock_ref("uncreated-room", Verb::Speak);
    let at = lock_ref("lobby", Verb::Speak);

    // Missing target is legal to save, evaluates false, and reports the Lock atom as deciding.
    assert!(validate_references(&at, &LockExpr::Lock(missing.clone()), &NoLocks).is_ok());
    let facts = AdmissionFacts {
        roles: [String::from("member")]
            .into_iter()
            .collect::<BTreeSet<_>>(),
        ..AdmissionFacts::default()
    };
    let missing_dec = evaluate(&LockExpr::Lock(missing.clone()), &facts, &NoLocks);
    assert!(!missing_dec.admitted);
    assert_eq!(missing_dec.deciding, Some(LockExpr::Lock(missing.clone())));

    // Inside any-of, a missing branch falls through to a passing sibling branch.
    let fallback_expr = LockExpr::AnyOf(vec![
        LockExpr::Lock(missing),
        LockExpr::Role(String::from("member")),
    ]);
    let fallback_dec = evaluate(&fallback_expr, &facts, &NoLocks);
    assert!(fallback_dec.admitted);
    assert_eq!(
        fallback_dec.deciding,
        Some(LockExpr::Role(String::from("member")))
    );

    // A 5-hop indirect branch exceeds MAX_INDIRECT_HOPS at eval time and evaluates false,
    // allowing a sibling branch in any-of to admit.
    let r1 = lock_ref("h1", Verb::Enter);
    let r2 = lock_ref("h2", Verb::Enter);
    let r3 = lock_ref("h3", Verb::Enter);
    let r4 = lock_ref("h4", Verb::Enter);
    let r5 = lock_ref("h5", Verb::Enter);
    let mut deep: BTreeMap<LockRef, LockExpr> = BTreeMap::new();
    deep.insert(r1.clone(), LockExpr::Lock(r2.clone()));
    deep.insert(r2, LockExpr::Lock(r3.clone()));
    deep.insert(r3, LockExpr::Lock(r4.clone()));
    deep.insert(r4, LockExpr::Lock(r5.clone()));
    deep.insert(r5, LockExpr::Const(true));

    let over_budget = evaluate(&LockExpr::Lock(r1.clone()), &facts, &deep);
    assert!(!over_budget.admitted);

    let rescued = evaluate(
        &LockExpr::AnyOf(vec![
            LockExpr::Lock(r1),
            LockExpr::Role(String::from("member")),
        ]),
        &facts,
        &deep,
    );
    assert!(rescued.admitted);
    assert_eq!(
        rescued.deciding,
        Some(LockExpr::Role(String::from("member")))
    );
}

#[test]
fn short_circuit_deciding_witnesses_and_empty_combinator_indirect_fallback() {
    let facts = AdmissionFacts {
        roles: [String::from("member")]
            .into_iter()
            .collect::<BTreeSet<_>>(),
        tags: [String::from("verified")]
            .into_iter()
            .collect::<BTreeSet<_>>(),
        ..AdmissionFacts::default()
    };

    // all-of short-circuits left to right on the first failing atom.
    let all_fail = LockExpr::AllOf(vec![
        LockExpr::Role(String::from("member")),
        LockExpr::Role(String::from("missing-first")),
        LockExpr::Role(String::from("missing-second")),
    ]);
    let d_all = evaluate(&all_fail, &facts, &NoLocks);
    assert!(!d_all.admitted);
    assert_eq!(
        d_all.deciding,
        Some(LockExpr::Role(String::from("missing-first")))
    );

    // any-of short-circuits on the first passing atom; when all fail, reports the last failing atom.
    let any_pass = LockExpr::AnyOf(vec![
        LockExpr::Role(String::from("absent")),
        LockExpr::Tag(String::from("verified")),
        LockExpr::Role(String::from("member")),
    ]);
    let d_any_pass = evaluate(&any_pass, &facts, &NoLocks);
    assert!(d_any_pass.admitted);
    assert_eq!(
        d_any_pass.deciding,
        Some(LockExpr::Tag(String::from("verified")))
    );

    let any_fail = LockExpr::AnyOf(vec![
        LockExpr::Role(String::from("nope-1")),
        LockExpr::Tag(String::from("nope-2")),
    ]);
    let d_any_fail = evaluate(&any_fail, &facts, &NoLocks);
    assert!(!d_any_fail.admitted);
    assert_eq!(
        d_any_fail.deciding,
        Some(LockExpr::Tag(String::from("nope-2")))
    );

    // Negated empty combinators yield deciding == None.
    let not_empty_all = evaluate(
        &LockExpr::Not(Box::new(LockExpr::AllOf(vec![]))),
        &facts,
        &NoLocks,
    );
    assert!(!not_empty_all.admitted);
    assert_eq!(not_empty_all.deciding, None);

    let not_empty_any = evaluate(
        &LockExpr::Not(Box::new(LockExpr::AnyOf(vec![]))),
        &facts,
        &NoLocks,
    );
    assert!(not_empty_any.admitted);
    assert_eq!(not_empty_any.deciding, None);

    // Indirect target whose own deciding is None falls back to the Lock atom itself.
    let empty_target = lock_ref("open-room", Verb::Enter);
    let mut resolver: BTreeMap<LockRef, LockExpr> = BTreeMap::new();
    resolver.insert(empty_target.clone(), LockExpr::AllOf(vec![]));
    let via_ref = evaluate(&LockExpr::Lock(empty_target.clone()), &facts, &resolver);
    assert!(via_ref.admitted);
    assert_eq!(via_ref.deciding, Some(LockExpr::Lock(empty_target)));
}

#[test]
fn scope_atom_requires_present_and_matching_world_scope() {
    let speak_scope = LockExpr::Scope(String::from("chat"));

    let no_scopes = AdmissionFacts::default();
    let d_none = evaluate(&speak_scope, &no_scopes, &NoLocks);
    assert!(!d_none.admitted);
    assert_eq!(d_none.deciding, Some(speak_scope.clone()));

    let wrong_scope = AdmissionFacts {
        scopes: Some(Verb::Enter.scope()),
        ..AdmissionFacts::default()
    };
    let d_wrong = evaluate(&speak_scope, &wrong_scope, &NoLocks);
    assert!(!d_wrong.admitted);
    assert_eq!(d_wrong.deciding, Some(speak_scope.clone()));

    let right_scope = AdmissionFacts {
        scopes: Some(Verb::Speak.scope()),
        ..AdmissionFacts::default()
    };
    let d_right = evaluate(&speak_scope, &right_scope, &NoLocks);
    assert!(d_right.admitted);
    assert_eq!(d_right.deciding, Some(speak_scope));
}
