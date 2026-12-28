//! Contract tests locking `WANTS_PROTOCOL.md` Section 5 (`## 5. Admission locks`)
//! against `id_caps::admission_lock`: `validate_lock` vs `validate_stored_lock`,
//! exact depth/node precedence, deep `Not` descendant bans, `AdmissionFacts`
//! multi-key and `scopes: None` fail-closed evaluation, `NoLocks` / hop-limit
//! `AnyOf` fallback behavior, `LockExpr::references()`, and `parse_lock_doc`
//! TOML schema strictness.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::admission_lock::{
    AdmissionFacts, LockError, LockExpr, LockRef, MAX_INDIRECT_HOPS, MAX_LOCK_DEPTH,
    MAX_LOCK_NODES, MAX_NAME_BYTES, NoLocks, Verb, evaluate, parse_lock_doc, validate_lock,
    validate_stored_lock,
};
use id_caps::world_scopes::WorldScopes;

fn empty_facts(agent: [u8; 32]) -> AdmissionFacts {
    AdmissionFacts {
        agent,
        keys: BTreeSet::new(),
        roles: BTreeSet::new(),
        tags: BTreeSet::new(),
        members: BTreeSet::new(),
        scopes: None,
    }
}

fn lock_ref(domain: &str, verb: Verb) -> LockRef {
    LockRef {
        domain: domain.to_owned(),
        verb,
    }
}

#[test]
fn section_5_1_validate_lock_vs_validate_stored_lock_name_asymmetry() {
    let legacy_spaced = LockExpr::Role(" member ".to_owned());
    let legacy_control = LockExpr::Tag("bad\nname".to_owned());
    let legacy_domain = LockExpr::Lock(lock_ref(" room:lobby ", Verb::Enter));

    assert_eq!(validate_lock(&legacy_spaced), Err(LockError::BadName));
    assert_eq!(validate_lock(&legacy_control), Err(LockError::BadName));
    assert_eq!(validate_lock(&legacy_domain), Err(LockError::BadName));

    assert_eq!(validate_stored_lock(&legacy_spaced), Ok(()));
    assert_eq!(validate_stored_lock(&legacy_control), Ok(()));
    assert_eq!(validate_stored_lock(&legacy_domain), Ok(()));

    let empty_name = LockExpr::Role(String::new());
    let too_long_name = LockExpr::Tag("a".repeat(MAX_NAME_BYTES + 1));
    let exact_max_name = LockExpr::Tag("a".repeat(MAX_NAME_BYTES));

    assert_eq!(validate_stored_lock(&empty_name), Err(LockError::BadName));
    assert_eq!(
        validate_stored_lock(&too_long_name),
        Err(LockError::BadName)
    );
    assert_eq!(validate_lock(&exact_max_name), Ok(()));
    assert_eq!(validate_stored_lock(&exact_max_name), Ok(()));
}

#[test]
fn section_5_1_depth_node_precedence_and_deep_not_descendant_bans() {
    // Build a chain of exact depth MAX_LOCK_DEPTH (atom depth is 1).
    let mut at_max = LockExpr::Const(true);
    for _ in 1..MAX_LOCK_DEPTH {
        at_max = LockExpr::AllOf(vec![at_max]);
    }
    assert_eq!(at_max.depth(), MAX_LOCK_DEPTH);
    assert_eq!(validate_lock(&at_max), Ok(()));
    assert_eq!(validate_stored_lock(&at_max), Ok(()));

    // Depth MAX_LOCK_DEPTH + 1 fails with TooDeep even if the leaf has BadName.
    let mut over_max = LockExpr::Role(String::new());
    for _ in 0..MAX_LOCK_DEPTH {
        over_max = LockExpr::AllOf(vec![over_max]);
    }
    assert_eq!(over_max.depth(), MAX_LOCK_DEPTH + 1);
    assert_eq!(validate_lock(&over_max), Err(LockError::TooDeep));
    assert_eq!(validate_stored_lock(&over_max), Err(LockError::TooDeep));

    // Exact MAX_LOCK_NODES passes; MAX_LOCK_NODES + 1 fails with TooManyNodes.
    let at_nodes = LockExpr::AllOf(vec![LockExpr::Const(true); MAX_LOCK_NODES - 1]);
    assert_eq!(at_nodes.node_count(), MAX_LOCK_NODES);
    assert_eq!(validate_lock(&at_nodes), Ok(()));

    let over_nodes = LockExpr::AllOf(vec![LockExpr::Const(true); MAX_LOCK_NODES]);
    assert_eq!(over_nodes.node_count(), MAX_LOCK_NODES + 1);
    assert_eq!(validate_lock(&over_nodes), Err(LockError::TooManyNodes));

    // Deep `not` descendants containing `scope` or `lock` are banned in both validators.
    let deep_not_scope = LockExpr::Not(Box::new(LockExpr::AllOf(vec![LockExpr::Scope(
        "chat".to_owned(),
    )])));
    let deep_not_lock = LockExpr::Not(Box::new(LockExpr::AnyOf(vec![LockExpr::Lock(lock_ref(
        "room:stage",
        Verb::Speak,
    ))])));
    assert_eq!(
        validate_lock(&deep_not_scope),
        Err(LockError::NegatedPresentedFact)
    );
    assert_eq!(
        validate_stored_lock(&deep_not_scope),
        Err(LockError::NegatedPresentedFact)
    );
    assert_eq!(
        validate_lock(&deep_not_lock),
        Err(LockError::NegatedPresentedFact)
    );
    assert_eq!(
        validate_stored_lock(&deep_not_lock),
        Err(LockError::NegatedPresentedFact)
    );
}

#[test]
fn section_5_2_multi_key_none_scope_and_missing_or_hop_limited_any_of_evaluation() {
    let agent = [0xaa; 32];
    let alt_key = [0xbb; 32];
    let mut facts = empty_facts(agent);
    facts.keys.insert(alt_key);

    // `key` matches either `facts.agent` or any entry in `facts.keys`, case-insensitively.
    let alt_hex_upper = "BB".repeat(32);
    let key_lock = LockExpr::Key(alt_hex_upper);
    assert!(evaluate(&key_lock, &facts, &NoLocks).admitted);

    // `scope` fails closed when `facts.scopes` is None, and passes when present.
    let scope_lock = LockExpr::Scope("chat".to_owned());
    assert!(!evaluate(&scope_lock, &facts, &NoLocks).admitted);
    facts.scopes = Some(WorldScopes::CHAT);
    assert!(evaluate(&scope_lock, &facts, &NoLocks).admitted);

    // Missing reference evaluates false as a branch result; an AnyOf sibling still passes.
    let missing_ref = lock_ref("room:missing", Verb::Speak);
    let missing_only = LockExpr::Lock(missing_ref.clone());
    let missing_decision = evaluate(&missing_only, &facts, &NoLocks);
    assert!(!missing_decision.admitted);
    assert_eq!(missing_decision.deciding, Some(missing_only.clone()));

    let any_with_fallback = LockExpr::AnyOf(vec![missing_only, LockExpr::Const(true)]);
    assert!(evaluate(&any_with_fallback, &facts, &NoLocks).admitted);

    // Exact MAX_INDIRECT_HOPS (4) passes; hop 5 fails closed as a branch result.
    let mut map: BTreeMap<LockRef, LockExpr> = BTreeMap::new();
    for hop in 0..MAX_INDIRECT_HOPS {
        let from = lock_ref(&format!("d{hop}"), Verb::Enter);
        let to = lock_ref(&format!("d{}", hop + 1), Verb::Enter);
        map.insert(from, LockExpr::Lock(to));
    }
    map.insert(
        lock_ref(&format!("d{MAX_INDIRECT_HOPS}"), Verb::Enter),
        LockExpr::Const(true),
    );

    let four_hops = LockExpr::Lock(lock_ref("d1", Verb::Enter));
    assert!(evaluate(&four_hops, &facts, &map).admitted);

    let five_hops = LockExpr::Lock(lock_ref("d0", Verb::Enter));
    assert!(!evaluate(&five_hops, &facts, &map).admitted);

    // `references()` deduplicates nested LockRef targets in deterministic BTreeSet order.
    let nested = LockExpr::AllOf(vec![
        LockExpr::Lock(missing_ref.clone()),
        LockExpr::AnyOf(vec![
            LockExpr::Lock(missing_ref.clone()),
            LockExpr::Lock(lock_ref("d0", Verb::Enter)),
        ]),
    ]);
    let refs = nested.references();
    assert_eq!(refs.len(), 2);
    assert!(refs.contains(&missing_ref));
    assert!(refs.contains(&lock_ref("d0", Verb::Enter)));
}

#[test]
fn section_5_1_parse_lock_doc_rejects_unknown_fields_and_verbs_accepts_empty_lock_table() {
    let empty_doc = parse_lock_doc("[lock]\n");
    assert_eq!(empty_doc, Ok(BTreeMap::new()));

    let unknown_top = parse_lock_doc("[lock]\n[extra]\nfoo = 1\n");
    assert!(matches!(unknown_top, Err(LockError::Parse(_))));

    let unknown_verb = parse_lock_doc("[lock.fly]\nconst = true\n");
    assert_eq!(unknown_verb, Err(LockError::UnknownVerb("fly".to_owned())));
}
