//! Contract tests locking `WANTS_PROTOCOL.md` Section 5 (Admission locks,
//! lines 355–430) against `id_caps::admission_lock`.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::admission_lock::{
    AdmissionFacts, LockError, LockExpr, LockRef, MAX_INDIRECT_HOPS, MAX_LOCK_DEPTH,
    MAX_LOCK_DOC_BYTES, MAX_LOCK_NODES, MAX_NAME_BYTES, NoLocks, Verb, decode_key_hex, evaluate,
    parse_lock_doc, scope_by_name, validate_lock, validate_references, validate_stored_lock,
};
use id_caps::world_scopes::WorldScopes;

#[test]
fn section5_verb_table_and_required_world_scopes() {
    let expected = [
        (Verb::Enter, "enter", WorldScopes::JOIN),
        (Verb::Use, "use", WorldScopes::INPUT),
        (Verb::Speak, "speak", WorldScopes::CHAT),
        (Verb::Build, "build", WorldScopes::BUILDER),
        (Verb::Delegate, "delegate", WorldScopes::DELEGATE),
    ];

    assert_eq!(Verb::ALL.len(), expected.len());
    for (verb, name, scope) in expected {
        assert_eq!(verb.name(), name);
        assert_eq!(Verb::from_name(name), Some(verb));
        assert_eq!(verb.scope(), scope);
    }
    assert_eq!(Verb::from_name("unknown"), None);
}

#[test]
fn section5_enforced_limit_constants() {
    assert_eq!(MAX_LOCK_DEPTH, 12);
    assert_eq!(MAX_LOCK_NODES, 128);
    assert_eq!(MAX_INDIRECT_HOPS, 4);
    assert_eq!(MAX_NAME_BYTES, 64);
    assert_eq!(MAX_LOCK_DOC_BYTES, 16_384);
}

#[test]
fn section5_1_toml_authoring_json_shape_and_unknown_top_level_rejection()
-> Result<(), Box<dyn std::error::Error>> {
    let toml_doc = r#"
[lock.speak]
all-of = [{ role = "member" }, { not = { tag = "muted" } }]
"#;
    let parsed = parse_lock_doc(toml_doc)?;
    let speak = parsed
        .get(&Verb::Speak)
        .ok_or("missing parsed speak verb lock")?;
    let json = serde_json::to_string(speak)?;
    assert_eq!(
        json,
        r#"{"all-of":[{"role":"member"},{"not":{"tag":"muted"}}]}"#
    );

    let unknown_top_level = r#"
[lock.speak]
const = true

[extra]
foo = "bar"
"#;
    let err = match parse_lock_doc(unknown_top_level) {
        Ok(_) => return Err("unknown top-level table must fail with lock.parse".into()),
        Err(err) => err,
    };
    assert_eq!(err.code(), "lock.parse");
    Ok(())
}

#[test]
fn section5_1_scopes_hex_case_insensitivity_and_fresh_vs_stored_names()
-> Result<(), Box<dyn std::error::Error>> {
    let scopes = [
        ("join", WorldScopes::JOIN),
        ("chat", WorldScopes::CHAT),
        ("input", WorldScopes::INPUT),
        ("delegate", WorldScopes::DELEGATE),
        ("history", WorldScopes::HISTORY),
        ("builder", WorldScopes::BUILDER),
        ("moderator", WorldScopes::MODERATOR),
    ];
    for (name, scope) in scopes {
        assert_eq!(scope_by_name(name), Some(scope));
    }
    assert_eq!(scope_by_name("admin"), None);

    let lower = "aa".repeat(32);
    let upper = "AA".repeat(32);
    assert_eq!(decode_key_hex(&lower), Some([0xaa; 32]));
    assert_eq!(decode_key_hex(&upper), Some([0xaa; 32]));
    assert_eq!(decode_key_hex("zz"), None);

    let padded = LockExpr::Role(String::from(" legacy "));
    assert_eq!(validate_lock(&padded), Err(LockError::BadName));
    assert_eq!(validate_stored_lock(&padded), Ok(()));

    let ctrl = LockExpr::Tag(String::from("bad\ntag"));
    assert_eq!(validate_lock(&ctrl), Err(LockError::BadName));
    assert_eq!(validate_stored_lock(&ctrl), Ok(()));

    let empty = LockExpr::Role(String::new());
    assert_eq!(validate_lock(&empty), Err(LockError::BadName));
    assert_eq!(validate_stored_lock(&empty), Err(LockError::BadName));

    let too_long = LockExpr::Role("a".repeat(MAX_NAME_BYTES + 1));
    assert_eq!(validate_lock(&too_long), Err(LockError::BadName));
    assert_eq!(validate_stored_lock(&too_long), Err(LockError::BadName));
    Ok(())
}

#[test]
fn section5_2_all_eleven_stable_refusal_codes() {
    let sample_ref = LockRef {
        domain: String::from("world"),
        verb: Verb::Speak,
    };
    let cases = [
        (LockError::Parse(String::from("bad")), "lock.parse"),
        (LockError::TooLarge, "lock.too_large"),
        (
            LockError::UnknownVerb(String::from("fly")),
            "lock.unknown_verb",
        ),
        (LockError::TooDeep, "lock.too_deep"),
        (LockError::TooManyNodes, "lock.too_many_nodes"),
        (LockError::BadName, "lock.bad_name"),
        (LockError::BadKey(String::from("00")), "lock.bad_key"),
        (
            LockError::UnknownScope(String::from("x")),
            "lock.unknown_scope",
        ),
        (
            LockError::NegatedPresentedFact,
            "lock.negated_presented_fact",
        ),
        (LockError::Cycle(sample_ref), "lock.cycle"),
        (LockError::TooManyHops, "lock.too_many_hops"),
    ];
    for (err, expected_code) in cases {
        assert_eq!(err.code(), expected_code);
    }

    // Negating a scope or lock subtree is refused with lock.negated_presented_fact.
    let neg_scope = LockExpr::Not(Box::new(LockExpr::Scope(String::from("chat"))));
    assert_eq!(
        validate_lock(&neg_scope),
        Err(LockError::NegatedPresentedFact)
    );
    let neg_lock = LockExpr::Not(Box::new(LockExpr::Lock(LockRef {
        domain: String::from("room:lobby"),
        verb: Verb::Enter,
    })));
    assert_eq!(
        validate_lock(&neg_lock),
        Err(LockError::NegatedPresentedFact)
    );

    // Oversized authoring document is refused with lock.too_large before parsing.
    let oversized = " ".repeat(MAX_LOCK_DOC_BYTES + 1);
    assert_eq!(parse_lock_doc(&oversized), Err(LockError::TooLarge));
}

#[test]
fn section5_2_save_reference_validation_and_branch_fail_closed_evaluation() {
    let at = LockRef {
        domain: String::from("room:a"),
        verb: Verb::Speak,
    };
    let missing_target = LockRef {
        domain: String::from("room:missing"),
        verb: Verb::Speak,
    };
    let missing_ref_expr = LockExpr::Lock(missing_target.clone());

    // Missing reference is legal to save, but evaluates false until target exists.
    assert_eq!(
        validate_references(&at, &missing_ref_expr, &NoLocks),
        Ok(())
    );
    let facts = AdmissionFacts::default();
    assert!(!evaluate(&missing_ref_expr, &facts, &NoLocks).admitted);

    // Empty all-of passes; empty any-of fails.
    assert!(evaluate(&LockExpr::AllOf(Vec::new()), &facts, &NoLocks).admitted);
    assert!(!evaluate(&LockExpr::AnyOf(Vec::new()), &facts, &NoLocks).admitted);

    // Direct self-cycle is refused with lock.cycle.
    let self_cycle = LockExpr::Lock(at.clone());
    assert_eq!(
        validate_references(&at, &self_cycle, &NoLocks),
        Err(LockError::Cycle(at.clone()))
    );

    // Chain exceeding MAX_INDIRECT_HOPS (4) is refused at save time and fails closed at eval,
    // while another branch of any-of can still pass.
    let mut resolver: BTreeMap<LockRef, LockExpr> = BTreeMap::new();
    for hop in 1..=MAX_INDIRECT_HOPS {
        let cur = LockRef {
            domain: format!("room:h{hop}"),
            verb: Verb::Speak,
        };
        let next = LockRef {
            domain: format!("room:h{}", hop + 1),
            verb: Verb::Speak,
        };
        resolver.insert(cur, LockExpr::Lock(next));
    }
    let terminal = LockRef {
        domain: format!("room:h{}", MAX_INDIRECT_HOPS + 1),
        verb: Verb::Speak,
    };
    resolver.insert(terminal, LockExpr::Const(true));

    let too_many_hops_expr = LockExpr::Lock(LockRef {
        domain: String::from("room:h1"),
        verb: Verb::Speak,
    });
    assert_eq!(
        validate_references(&at, &too_many_hops_expr, &resolver),
        Err(LockError::TooManyHops)
    );
    assert!(!evaluate(&too_many_hops_expr, &facts, &resolver).admitted);

    let mut roles = BTreeSet::new();
    roles.insert(String::from("vip"));
    let vip_facts = AdmissionFacts {
        roles,
        ..AdmissionFacts::default()
    };
    let fallback = LockExpr::AnyOf(vec![
        too_many_hops_expr,
        LockExpr::Lock(missing_target),
        LockExpr::Role(String::from("unknown_role")),
        LockExpr::Role(String::from("vip")),
    ]);
    assert!(evaluate(&fallback, &vip_facts, &resolver).admitted);
}
