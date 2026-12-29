//! Contract tests pinning `WANTS_PROTOCOL.md` §5 (`Admission locks`):
//! - Indirect hop-limit boundary (`MAX_INDIRECT_HOPS = 4`), missing-target `any-of` fallback,
//!   and empty-target witness propagation in `evaluate`.
//! - `validate_references` cycle detection, exact 4-hop vs 5-hop boundary, and missing-target
//!   save legality.
//! - `AdmissionFacts` evaluation across `agent`, `keys`, `members` (case-insensitive hex), and
//!   `scopes: None` vs `Some(WorldScopes)`.
//! - `parse_lock_doc` exact `MAX_LOCK_DOC_BYTES` (16,384-byte) boundary, unknown top-level table
//!   rejection (`lock.parse`), and unknown verb rejection (`lock.unknown_verb`).

use std::collections::{BTreeMap, BTreeSet};

use id_caps::admission_lock::{
    AdmissionFacts, LockError, LockExpr, LockRef, MAX_INDIRECT_HOPS, MAX_LOCK_DOC_BYTES, NoLocks,
    Verb, evaluate, parse_lock_doc, validate_references,
};
use id_caps::world_scopes::WorldScopes;

fn lock_ref(domain: &str, verb: Verb) -> LockRef {
    LockRef {
        domain: String::from(domain),
        verb,
    }
}

#[test]
fn evaluate_indirect_hop_limit_missing_target_and_empty_target_witness_fallback() {
    assert_eq!(MAX_INDIRECT_HOPS, 4);

    let mut store: BTreeMap<LockRef, LockExpr> = BTreeMap::new();
    store.insert(
        lock_ref("d1", Verb::Enter),
        LockExpr::Lock(lock_ref("d2", Verb::Enter)),
    );
    store.insert(
        lock_ref("d2", Verb::Enter),
        LockExpr::Lock(lock_ref("d3", Verb::Enter)),
    );
    store.insert(
        lock_ref("d3", Verb::Enter),
        LockExpr::Lock(lock_ref("d4", Verb::Enter)),
    );
    store.insert(
        lock_ref("d4", Verb::Enter),
        LockExpr::Lock(lock_ref("d5", Verb::Enter)),
    );
    store.insert(lock_ref("d5", Verb::Enter), LockExpr::Const(true));

    let facts = AdmissionFacts::default();

    // 4 hops (d1 -> d2 -> d3 -> d4 -> d5 -> const(true)) succeeds.
    let four_hop_root = LockExpr::Lock(lock_ref("d2", Verb::Enter));
    let four_hop_res = evaluate(&four_hop_root, &facts, &store);
    assert!(four_hop_res.admitted);
    assert_eq!(four_hop_res.deciding, Some(LockExpr::Const(true)));

    // 5 hops (d0 -> d1 -> d2 -> d3 -> d4 -> d5) stops at hops >= MAX_INDIRECT_HOPS.
    let five_hop_root = LockExpr::Lock(lock_ref("d1", Verb::Enter));
    let five_hop_res = evaluate(&five_hop_root, &facts, &store);
    assert!(!five_hop_res.admitted);
    assert_eq!(
        five_hop_res.deciding,
        Some(LockExpr::Lock(lock_ref("d5", Verb::Enter)))
    );

    // Missing target evaluates false, but another any-of branch can still pass.
    let missing = LockExpr::Lock(lock_ref("absent", Verb::Speak));
    let missing_res = evaluate(&missing, &facts, &store);
    assert!(!missing_res.admitted);
    assert_eq!(missing_res.deciding, Some(missing.clone()));

    let fallback = LockExpr::AnyOf(vec![missing, LockExpr::Const(true)]);
    let fallback_res = evaluate(&fallback, &facts, &store);
    assert!(fallback_res.admitted);
    assert_eq!(fallback_res.deciding, Some(LockExpr::Const(true)));

    // Empty all-of / any-of indirect targets fall back to the Lock node as deciding witness.
    let empty_all_ref = lock_ref("empty_all", Verb::Use);
    let empty_any_ref = lock_ref("empty_any", Verb::Use);
    store.insert(empty_all_ref.clone(), LockExpr::AllOf(Vec::new()));
    store.insert(empty_any_ref.clone(), LockExpr::AnyOf(Vec::new()));

    let empty_all_res = evaluate(&LockExpr::Lock(empty_all_ref.clone()), &facts, &store);
    assert!(empty_all_res.admitted);
    assert_eq!(empty_all_res.deciding, Some(LockExpr::Lock(empty_all_ref)));

    let empty_any_res = evaluate(&LockExpr::Lock(empty_any_ref.clone()), &facts, &store);
    assert!(!empty_any_res.admitted);
    assert_eq!(empty_any_res.deciding, Some(LockExpr::Lock(empty_any_ref)));
}

#[test]
fn validate_references_cycle_and_exact_four_hop_boundary() {
    let mut store: BTreeMap<LockRef, LockExpr> = BTreeMap::new();
    store.insert(
        lock_ref("d1", Verb::Enter),
        LockExpr::Lock(lock_ref("d2", Verb::Enter)),
    );
    store.insert(
        lock_ref("d2", Verb::Enter),
        LockExpr::Lock(lock_ref("d3", Verb::Enter)),
    );
    store.insert(
        lock_ref("d3", Verb::Enter),
        LockExpr::Lock(lock_ref("d4", Verb::Enter)),
    );
    store.insert(lock_ref("d4", Verb::Enter), LockExpr::Const(true));

    // Self-cycle fails with lock.cycle.
    let self_ref = lock_ref("self_dom", Verb::Enter);
    let self_err = validate_references(&self_ref, &LockExpr::Lock(self_ref.clone()), &NoLocks);
    assert_eq!(self_err, Err(LockError::Cycle(self_ref)));
    if let Err(err) = self_err {
        assert_eq!(err.code(), "lock.cycle");
    }

    // 2-node cycle fails with lock.cycle.
    let mut cycle_store: BTreeMap<LockRef, LockExpr> = BTreeMap::new();
    cycle_store.insert(
        lock_ref("b", Verb::Speak),
        LockExpr::Lock(lock_ref("a", Verb::Speak)),
    );
    let cycle_err = validate_references(
        &lock_ref("a", Verb::Speak),
        &LockExpr::Lock(lock_ref("b", Verb::Speak)),
        &cycle_store,
    );
    assert_eq!(cycle_err, Err(LockError::Cycle(lock_ref("a", Verb::Speak))));

    // Exact 4-hop chain (d0 -> d1 -> d2 -> d3 -> d4 -> const(true)) is valid.
    assert!(
        validate_references(
            &lock_ref("d0", Verb::Enter),
            &LockExpr::Lock(lock_ref("d1", Verb::Enter)),
            &store,
        )
        .is_ok()
    );

    // Extending d4 -> d5 creates a 5-hop chain, exceeding MAX_INDIRECT_HOPS.
    store.insert(
        lock_ref("d4", Verb::Enter),
        LockExpr::Lock(lock_ref("d5", Verb::Enter)),
    );
    store.insert(lock_ref("d5", Verb::Enter), LockExpr::Const(true));
    let hop_err = validate_references(
        &lock_ref("d0", Verb::Enter),
        &LockExpr::Lock(lock_ref("d1", Verb::Enter)),
        &store,
    );
    assert_eq!(hop_err, Err(LockError::TooManyHops));
    if let Err(err) = hop_err {
        assert_eq!(err.code(), "lock.too_many_hops");
    }

    // Missing target is legal to save.
    assert!(
        validate_references(
            &lock_ref("d0", Verb::Build),
            &LockExpr::Lock(lock_ref("missing", Verb::Build)),
            &NoLocks,
        )
        .is_ok()
    );
}

#[test]
fn evaluate_key_account_keys_member_and_none_scopes_facts() {
    let agent_key = [0xab_u8; 32];
    let account_key = [0xcd_u8; 32];
    let writer_set = [0xef_u8; 32];

    let agent_hex_mixed = "aB".repeat(32);
    let account_hex_mixed = "Cd".repeat(32);
    let member_hex_mixed = "eF".repeat(32);
    let other_hex = "00".repeat(32);

    let mut facts = AdmissionFacts {
        agent: agent_key,
        keys: BTreeSet::from([account_key]),
        roles: BTreeSet::new(),
        tags: BTreeSet::new(),
        members: BTreeSet::from([writer_set]),
        scopes: None,
    };

    assert!(evaluate(&LockExpr::Key(agent_hex_mixed), &facts, &NoLocks).admitted);
    assert!(evaluate(&LockExpr::Key(account_hex_mixed), &facts, &NoLocks).admitted);
    assert!(!evaluate(&LockExpr::Key(other_hex.clone()), &facts, &NoLocks).admitted);
    assert!(!evaluate(&LockExpr::Key(String::from("not-hex")), &facts, &NoLocks).admitted);

    assert!(evaluate(&LockExpr::Member(member_hex_mixed), &facts, &NoLocks).admitted);
    assert!(!evaluate(&LockExpr::Member(other_hex), &facts, &NoLocks).admitted);

    // Scope atom fails when facts.scopes is None.
    assert!(!evaluate(&LockExpr::Scope(String::from("join")), &facts, &NoLocks).admitted);

    // Scope atom passes only when facts.scopes contains the requested scope.
    facts.scopes = Some(WorldScopes::JOIN);
    assert!(evaluate(&LockExpr::Scope(String::from("join")), &facts, &NoLocks).admitted);
    assert!(!evaluate(&LockExpr::Scope(String::from("builder")), &facts, &NoLocks).admitted);
}

#[test]
fn parse_lock_doc_exact_byte_boundary_and_unknown_top_level_table() {
    assert_eq!(MAX_LOCK_DOC_BYTES, 16_384);

    let base_toml = "[lock.speak]\nconst = true\n# ";
    let pad_len = MAX_LOCK_DOC_BYTES.saturating_sub(base_toml.len());
    let exact_doc = format!("{base_toml}{}", "a".repeat(pad_len));
    assert_eq!(exact_doc.len(), MAX_LOCK_DOC_BYTES);

    let parsed = parse_lock_doc(&exact_doc);
    assert!(parsed.is_ok());
    if let Ok(locks) = parsed {
        assert_eq!(locks.get(&Verb::Speak), Some(&LockExpr::Const(true)));
    }

    let over_doc = format!("{exact_doc}a");
    assert_eq!(over_doc.len(), MAX_LOCK_DOC_BYTES.saturating_add(1));
    let over_err = parse_lock_doc(&over_doc);
    assert_eq!(over_err, Err(LockError::TooLarge));
    if let Err(err) = over_err {
        assert_eq!(err.code(), "lock.too_large");
    }

    let unknown_table_err = parse_lock_doc("[extra]\nfoo = 1\n[lock.enter]\nconst = true\n");
    assert!(matches!(unknown_table_err, Err(LockError::Parse(_))));
    if let Err(err) = unknown_table_err {
        assert_eq!(err.code(), "lock.parse");
    }

    let unknown_verb_err = parse_lock_doc("[lock.teleport]\nconst = true\n");
    assert_eq!(
        unknown_verb_err,
        Err(LockError::UnknownVerb(String::from("teleport")))
    );
    if let Err(err) = unknown_verb_err {
        assert_eq!(err.code(), "lock.unknown_verb");
    }
}
