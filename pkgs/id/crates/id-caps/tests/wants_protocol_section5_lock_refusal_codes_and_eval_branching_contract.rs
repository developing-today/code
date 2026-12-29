//! Contract tests for `WANTS_PROTOCOL.md` Section 5 (`## 5. Admission locks`):
//! all 11 stable `LockError::code()` refusal codes, empty `all-of`/`any-of`
//! semantics, missing/hop-exceeded indirect branch evaluation, and `not`
//! presented-fact negation bans.

use std::collections::BTreeMap;

use id_caps::admission_lock::{
    AdmissionFacts, LockError, LockExpr, LockRef, MAX_INDIRECT_HOPS, MAX_LOCK_DEPTH,
    MAX_LOCK_DOC_BYTES, MAX_LOCK_NODES, MAX_NAME_BYTES, NoLocks, Verb, evaluate, parse_lock_doc,
    scope_by_name, validate_lock, validate_references,
};
use id_caps::world_scopes::WorldScopes;

#[test]
fn admission_lock_constants_verbs_and_scopes_match_section5() {
    assert_eq!(MAX_LOCK_DEPTH, 12);
    assert_eq!(MAX_LOCK_NODES, 128);
    assert_eq!(MAX_INDIRECT_HOPS, 4);
    assert_eq!(MAX_NAME_BYTES, 64);
    assert_eq!(MAX_LOCK_DOC_BYTES, 16_384);

    assert_eq!(Verb::ALL.len(), 5);
    assert_eq!(
        Verb::from_name("enter").map(Verb::scope),
        Some(WorldScopes::JOIN)
    );
    assert_eq!(
        Verb::from_name("use").map(Verb::scope),
        Some(WorldScopes::INPUT)
    );
    assert_eq!(
        Verb::from_name("speak").map(Verb::scope),
        Some(WorldScopes::CHAT)
    );
    assert_eq!(
        Verb::from_name("build").map(Verb::scope),
        Some(WorldScopes::BUILDER)
    );
    assert_eq!(
        Verb::from_name("delegate").map(Verb::scope),
        Some(WorldScopes::DELEGATE)
    );
    assert_eq!(Verb::from_name("unknown"), None);

    for (name, expected) in [
        ("join", WorldScopes::JOIN),
        ("chat", WorldScopes::CHAT),
        ("input", WorldScopes::INPUT),
        ("delegate", WorldScopes::DELEGATE),
        ("history", WorldScopes::HISTORY),
        ("builder", WorldScopes::BUILDER),
        ("moderator", WorldScopes::MODERATOR),
    ] {
        assert_eq!(scope_by_name(name), Some(expected));
    }
    assert_eq!(scope_by_name("admin"), None);
}

#[test]
fn admission_lock_all_eleven_stable_refusal_codes() {
    let parse_err = parse_lock_doc("not valid toml = [");
    assert_eq!(parse_err.err().map(|e| e.code()), Some("lock.parse"));

    let oversized = " ".repeat(MAX_LOCK_DOC_BYTES + 1);
    assert_eq!(
        parse_lock_doc(&oversized).err().map(|e| e.code()),
        Some("lock.too_large")
    );

    let unknown_verb = "[lock.fly]\nconst = true\n";
    assert_eq!(
        parse_lock_doc(unknown_verb).err().map(|e| e.code()),
        Some("lock.unknown_verb")
    );

    let mut deep = LockExpr::Const(true);
    for _ in 0..MAX_LOCK_DEPTH {
        deep = LockExpr::Not(Box::new(deep));
    }
    assert_eq!(deep.depth(), MAX_LOCK_DEPTH + 1);
    assert_eq!(
        validate_lock(&deep).err().map(|e| e.code()),
        Some("lock.too_deep")
    );

    let wide = LockExpr::AllOf(vec![LockExpr::Const(true); MAX_LOCK_NODES]);
    assert_eq!(wide.node_count(), MAX_LOCK_NODES + 1);
    assert_eq!(
        validate_lock(&wide).err().map(|e| e.code()),
        Some("lock.too_many_nodes")
    );

    for bad_name in ["", " leading", "trailing ", "bad\nctrl"] {
        assert_eq!(
            validate_lock(&LockExpr::Role(bad_name.to_owned()))
                .err()
                .map(|e| e.code()),
            Some("lock.bad_name")
        );
    }

    assert_eq!(
        validate_lock(&LockExpr::Key("not-64-hex".to_owned()))
            .err()
            .map(|e| e.code()),
        Some("lock.bad_key")
    );

    assert_eq!(
        validate_lock(&LockExpr::Scope("superuser".to_owned()))
            .err()
            .map(|e| e.code()),
        Some("lock.unknown_scope")
    );

    let neg_scope = LockExpr::Not(Box::new(LockExpr::AllOf(vec![LockExpr::Scope(
        "chat".to_owned(),
    )])));
    assert_eq!(
        validate_lock(&neg_scope).err().map(|e| e.code()),
        Some("lock.negated_presented_fact")
    );

    let neg_lock = LockExpr::Not(Box::new(LockExpr::Lock(LockRef {
        domain: "room-a".to_owned(),
        verb: Verb::Enter,
    })));
    assert_eq!(
        validate_lock(&neg_lock).err().map(|e| e.code()),
        Some("lock.negated_presented_fact")
    );

    let self_ref = LockRef {
        domain: "world".to_owned(),
        verb: Verb::Enter,
    };
    let cycle_res = validate_references(&self_ref, &LockExpr::Lock(self_ref.clone()), &NoLocks);
    assert_eq!(cycle_res.err().map(|e| e.code()), Some("lock.cycle"));

    let mut resolver: BTreeMap<LockRef, LockExpr> = BTreeMap::new();
    for hop in 1..=MAX_INDIRECT_HOPS {
        let from = LockRef {
            domain: format!("d{hop}"),
            verb: Verb::Enter,
        };
        let to = LockRef {
            domain: format!("d{}", hop + 1),
            verb: Verb::Enter,
        };
        resolver.insert(from, LockExpr::Lock(to));
    }
    let root = LockRef {
        domain: "d0".to_owned(),
        verb: Verb::Enter,
    };
    let first_hop = LockExpr::Lock(LockRef {
        domain: "d1".to_owned(),
        verb: Verb::Enter,
    });
    let hop_res = validate_references(&root, &first_hop, &resolver);
    assert_eq!(hop_res.err().map(|e| e.code()), Some("lock.too_many_hops"));
    assert_eq!(LockError::TooManyHops.code(), "lock.too_many_hops");
}

#[test]
fn admission_lock_empty_combinators_and_branching_eval_semantics() {
    let facts = AdmissionFacts::default();

    assert!(evaluate(&LockExpr::AllOf(Vec::new()), &facts, &NoLocks).admitted);
    assert!(!evaluate(&LockExpr::AnyOf(Vec::new()), &facts, &NoLocks).admitted);

    assert!(!evaluate(&LockExpr::Role("unknown-role".to_owned()), &facts, &NoLocks).admitted);
    assert!(!evaluate(&LockExpr::Tag("unknown-tag".to_owned()), &facts, &NoLocks).admitted);
    assert!(!evaluate(&LockExpr::Member("0".repeat(64)), &facts, &NoLocks).admitted);

    let missing_ref = LockExpr::Lock(LockRef {
        domain: "missing-room".to_owned(),
        verb: Verb::Speak,
    });
    assert!(
        validate_references(
            &LockRef {
                domain: "world".to_owned(),
                verb: Verb::Speak,
            },
            &missing_ref,
            &NoLocks
        )
        .is_ok()
    );
    assert!(!evaluate(&missing_ref, &facts, &NoLocks).admitted);

    let any_with_fallback = LockExpr::AnyOf(vec![missing_ref, LockExpr::Const(true)]);
    assert!(evaluate(&any_with_fallback, &facts, &NoLocks).admitted);
}
