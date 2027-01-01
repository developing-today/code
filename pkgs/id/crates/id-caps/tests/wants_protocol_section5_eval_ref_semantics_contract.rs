//! Contract tests pinning `WANTS_PROTOCOL.md` §5 (`Admission locks`) evaluation,
//! deciding-trace, multi-key account matching, validation precedence, and
//! save-time indirect-reference semantics against `id_caps::admission_lock`.
//!
//! Covers behavioral details in `admission_lock.rs` that are omitted from or
//! underspecified in `WANTS_PROTOCOL.md` §5.1–§5.2:
//! - `Decision.deciding` short-circuit trace rules across `AllOf`, `AnyOf`,
//!   `Not`, empty combinators, and indirect `Lock` fallback.
//! - `AdmissionFacts.keys` multi-key account matching and `scopes: None`
//!   fail-closed evaluation.
//! - `validate_lock` precedence (`TooDeep` > `TooManyNodes` > node-level errors)
//!   and `validate_stored_lock` vs `validate_lock` name-rule divergence.
//! - `validate_references` exact 4-hop vs 5-hop boundary, self-cycle rejection,
//!   and self-replacement when updating an existing lock entry.
//! - `parse_lock_doc` strict unknown-field rejection on top-level and `LockRef`
//!   tables plus empty `[lock]` acceptance.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::admission_lock::{
    AdmissionFacts, Decision, LockError, LockExpr, LockRef, MAX_INDIRECT_HOPS, MAX_LOCK_DEPTH,
    MAX_LOCK_DOC_BYTES, MAX_LOCK_NODES, MAX_NAME_BYTES, NoLocks, Verb, decode_key_hex, evaluate,
    parse_lock_doc, scope_by_name, validate_lock, validate_references, validate_stored_lock,
};
use id_caps::world_scopes::WorldScopes;

const AGENT_A: [u8; 32] = [0xaa; 32];
const AGENT_B: [u8; 32] = [0xbb; 32];
const AGENT_A_HEX: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const AGENT_B_HEX_UPPER: &str = "BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB";

fn lock_ref(domain: &str, verb: Verb) -> LockRef {
    LockRef {
        domain: domain.to_owned(),
        verb,
    }
}

fn role_expr(name: &str) -> LockExpr {
    LockExpr::Role(name.to_owned())
}

fn tag_expr(name: &str) -> LockExpr {
    LockExpr::Tag(name.to_owned())
}

#[test]
fn decision_deciding_tracks_short_circuit_and_empty_combinators() {
    let mut facts = AdmissionFacts {
        agent: AGENT_A,
        scopes: Some(WorldScopes::JOIN.union(WorldScopes::CHAT)),
        ..AdmissionFacts::default()
    };
    facts.roles.insert("member".to_owned());

    // Empty all-of admits with deciding = None; empty any-of refuses with deciding = None.
    assert_eq!(
        evaluate(&LockExpr::AllOf(vec![]), &facts, &NoLocks),
        Decision {
            admitted: true,
            deciding: None,
        }
    );
    assert_eq!(
        evaluate(&LockExpr::AnyOf(vec![]), &facts, &NoLocks),
        Decision {
            admitted: false,
            deciding: None,
        }
    );

    // Negating empty combinators preserves deciding = None.
    assert_eq!(
        evaluate(
            &LockExpr::Not(Box::new(LockExpr::AllOf(vec![]))),
            &facts,
            &NoLocks
        ),
        Decision {
            admitted: false,
            deciding: None,
        }
    );
    assert_eq!(
        evaluate(
            &LockExpr::Not(Box::new(LockExpr::AnyOf(vec![]))),
            &facts,
            &NoLocks
        ),
        Decision {
            admitted: true,
            deciding: None,
        }
    );

    // AllOf short-circuits on the first failing child.
    let all_refusal = LockExpr::AllOf(vec![
        role_expr("member"),
        role_expr("missing_first"),
        role_expr("missing_second"),
    ]);
    assert_eq!(
        evaluate(&all_refusal, &facts, &NoLocks),
        Decision {
            admitted: false,
            deciding: Some(role_expr("missing_first")),
        }
    );

    // AllOf admission reports the last passing child's deciding atom.
    let all_admit = LockExpr::AllOf(vec![role_expr("member"), LockExpr::Const(true)]);
    assert_eq!(
        evaluate(&all_admit, &facts, &NoLocks),
        Decision {
            admitted: true,
            deciding: Some(LockExpr::Const(true)),
        }
    );

    // AnyOf short-circuits on the first passing child.
    let any_admit = LockExpr::AnyOf(vec![
        role_expr("nope"),
        role_expr("member"),
        LockExpr::Const(true),
    ]);
    assert_eq!(
        evaluate(&any_admit, &facts, &NoLocks),
        Decision {
            admitted: true,
            deciding: Some(role_expr("member")),
        }
    );

    // AnyOf refusal reports the last failing child's deciding atom.
    let any_refusal = LockExpr::AnyOf(vec![role_expr("nope_a"), role_expr("nope_b")]);
    assert_eq!(
        evaluate(&any_refusal, &facts, &NoLocks),
        Decision {
            admitted: false,
            deciding: Some(role_expr("nope_b")),
        }
    );
}

#[test]
fn indirect_lock_deciding_falls_back_to_lock_ref_when_target_has_no_deciding_atom() {
    let facts = AdmissionFacts {
        agent: AGENT_A,
        ..AdmissionFacts::default()
    };
    let target_ref = lock_ref("room:open", Verb::Enter);
    let mut resolver = BTreeMap::new();
    resolver.insert(target_ref.clone(), LockExpr::AllOf(vec![]));

    let expr = LockExpr::Lock(target_ref);
    assert_eq!(
        evaluate(&expr, &facts, &resolver),
        Decision {
            admitted: true,
            deciding: Some(expr),
        }
    );

    // Missing target fails closed and blames the Lock reference atom.
    let missing_expr = LockExpr::Lock(lock_ref("room:missing", Verb::Speak));
    assert_eq!(
        evaluate(&missing_expr, &facts, &resolver),
        Decision {
            admitted: false,
            deciding: Some(missing_expr),
        }
    );
}

#[test]
fn key_atom_matches_secondary_account_keys_and_scope_none_fails_closed() {
    let mut keys = BTreeSet::new();
    keys.insert(AGENT_B);
    let facts = AdmissionFacts {
        agent: AGENT_A,
        keys,
        scopes: None,
        ..AdmissionFacts::default()
    };

    assert_eq!(decode_key_hex(AGENT_A_HEX), Some(AGENT_A));
    assert_eq!(decode_key_hex(AGENT_B_HEX_UPPER), Some(AGENT_B));

    // Primary agent key passes.
    assert!(evaluate(&LockExpr::Key(AGENT_A_HEX.to_owned()), &facts, &NoLocks).admitted);
    // Secondary account key (case-insensitive uppercase hex) also passes.
    assert!(
        evaluate(
            &LockExpr::Key(AGENT_B_HEX_UPPER.to_owned()),
            &facts,
            &NoLocks
        )
        .admitted
    );

    // Scope atom fails closed when AdmissionFacts.scopes is None.
    assert_eq!(scope_by_name("join"), Some(WorldScopes::JOIN));
    let scope_expr = LockExpr::Scope("join".to_owned());
    assert_eq!(
        evaluate(&scope_expr, &facts, &NoLocks),
        Decision {
            admitted: false,
            deciding: Some(scope_expr),
        }
    );
}

#[test]
fn validation_precedence_and_stored_vs_new_name_rules() {
    assert_eq!(MAX_LOCK_DEPTH, 12);
    assert_eq!(MAX_LOCK_NODES, 128);
    assert_eq!(MAX_NAME_BYTES, 64);
    assert_eq!(MAX_LOCK_DOC_BYTES, 16_384);

    // Depth violation takes precedence over node-level errors (e.g., BadName / NegatedPresentedFact).
    let mut over_deep = LockExpr::Not(Box::new(LockExpr::Scope("join".to_owned())));
    for _ in 0..MAX_LOCK_DEPTH {
        over_deep = LockExpr::AllOf(vec![over_deep]);
    }
    assert_eq!(validate_lock(&over_deep), Err(LockError::TooDeep));

    // Node-count violation takes precedence over node-level errors when within depth.
    let mut too_many = vec![LockExpr::Role(String::new())];
    too_many.resize(MAX_LOCK_NODES, LockExpr::Const(true));
    assert_eq!(
        validate_lock(&LockExpr::AnyOf(too_many)),
        Err(LockError::TooManyNodes)
    );

    // Stored lock validation permits surrounding whitespace and control chars within MAX_NAME_BYTES,
    // while new lock validation rejects both with lock.bad_name.
    let padded_role = role_expr(" legacy ");
    let ctrl_tag = tag_expr("tag\x07x");
    assert_eq!(validate_lock(&padded_role), Err(LockError::BadName));
    assert_eq!(validate_lock(&ctrl_tag), Err(LockError::BadName));
    assert!(validate_stored_lock(&padded_role).is_ok());
    assert!(validate_stored_lock(&ctrl_tag).is_ok());

    // Empty and over-length names are rejected by both validators.
    let too_long = role_expr(&"a".repeat(MAX_NAME_BYTES + 1));
    assert_eq!(
        validate_stored_lock(&role_expr("")),
        Err(LockError::BadName)
    );
    assert_eq!(validate_stored_lock(&too_long), Err(LockError::BadName));
}

#[test]
fn validate_references_and_evaluate_enforce_four_hop_limit_and_self_replacement() {
    assert_eq!(MAX_INDIRECT_HOPS, 4);

    let r0 = lock_ref("d0", Verb::Enter);
    let r1 = lock_ref("d1", Verb::Enter);
    let r2 = lock_ref("d2", Verb::Enter);
    let r3 = lock_ref("d3", Verb::Enter);
    let r4 = lock_ref("d4", Verb::Enter);
    let r5 = lock_ref("d5", Verb::Enter);

    // Self-reference is immediately rejected as a cycle.
    assert_eq!(
        validate_references(&r0, &LockExpr::Lock(r0.clone()), &NoLocks),
        Err(LockError::Cycle(r0.clone()))
    );

    // 4-hop chain (r0 -> r1 -> r2 -> r3 -> r4=Const(true)) is valid and evaluates true.
    let mut resolver = BTreeMap::new();
    resolver.insert(r1.clone(), LockExpr::Lock(r2.clone()));
    resolver.insert(r2.clone(), LockExpr::Lock(r3.clone()));
    resolver.insert(r3.clone(), LockExpr::Lock(r4.clone()));
    resolver.insert(r4.clone(), LockExpr::Const(true));

    let root = LockExpr::Lock(r1.clone());
    assert!(validate_references(&r0, &root, &resolver).is_ok());
    let facts = AdmissionFacts::default();
    assert_eq!(
        evaluate(&root, &facts, &resolver),
        Decision {
            admitted: true,
            deciding: Some(LockExpr::Const(true)),
        }
    );

    // Adding a 5th hop (r4 -> r5) fails both save-time validation and evaluation.
    resolver.insert(r4.clone(), LockExpr::Lock(r5.clone()));
    assert_eq!(
        validate_references(&r0, &root, &resolver),
        Err(LockError::TooManyHops)
    );
    assert_eq!(
        evaluate(&root, &facts, &resolver),
        Decision {
            admitted: false,
            deciding: Some(LockExpr::Lock(r5)),
        }
    );

    // Replacing r1 with a leaf succeeds even if resolver still holds r1 -> r2 -> r1.
    let mut cyclic = BTreeMap::new();
    cyclic.insert(r1.clone(), LockExpr::Lock(r2.clone()));
    cyclic.insert(r2.clone(), LockExpr::Lock(r1.clone()));
    assert!(validate_references(&r1, &LockExpr::Const(true), &cyclic).is_ok());
}

#[test]
fn parse_lock_doc_accepts_empty_lock_table_and_rejects_unknown_fields() {
    let parsed_empty = parse_lock_doc("[lock]\n");
    assert_eq!(parsed_empty, Ok(BTreeMap::new()));

    // Unknown top-level table rejected with lock.parse.
    let err_top = parse_lock_doc("[lock.enter]\nconst = true\n[extra]\na = 1\n");
    assert!(matches!(err_top, Err(LockError::Parse(_))));
    if let Err(err) = err_top {
        assert_eq!(err.code(), "lock.parse");
    }

    // Unknown field inside LockRef rejected with lock.parse.
    let err_ref = parse_lock_doc(
        "[lock.enter]\nlock = { domain = \"world\", verb = \"enter\", bogus = 1 }\n",
    );
    assert!(matches!(err_ref, Err(LockError::Parse(_))));
    if let Err(err) = err_ref {
        assert_eq!(err.code(), "lock.parse");
    }
}
