//! Contract tests for `WANTS_PROTOCOL.md` Section 5:
//! all 11 `LockError` save-refusal codes, `parse_lock_doc` TOML/JSON parity,
//! `MAX_LOCK_DEPTH`/`MAX_LOCK_NODES`/`MAX_NAME_BYTES`/`MAX_LOCK_DOC_BYTES`/`MAX_INDIRECT_HOPS`
//! boundaries, `validate_lock` vs `validate_stored_lock`, and `validate_references`/`evaluate`.

use std::collections::BTreeMap;

use id_caps::admission_lock::{
    AdmissionFacts, LockError, LockExpr, LockRef, LockResolver, MAX_INDIRECT_HOPS, MAX_LOCK_DEPTH,
    MAX_LOCK_DOC_BYTES, MAX_LOCK_NODES, MAX_NAME_BYTES, NoLocks, Verb, evaluate, parse_lock_doc,
    scope_by_name, validate_lock, validate_references, validate_stored_lock,
};
use id_caps::world_scopes::WorldScopes;

struct MapResolver {
    locks: BTreeMap<(String, Verb), LockExpr>,
}

impl LockResolver for MapResolver {
    fn lock(&self, domain: &str, verb: Verb) -> Option<&LockExpr> {
        self.locks.get(&(String::from(domain), verb))
    }
}

fn lref(domain: &str, verb: Verb) -> LockRef {
    LockRef {
        domain: String::from(domain),
        verb,
    }
}

#[test]
fn all_eleven_lock_error_codes_and_section5_constants_match_spec() {
    assert_eq!(MAX_LOCK_DEPTH, 12);
    assert_eq!(MAX_LOCK_NODES, 128);
    assert_eq!(MAX_INDIRECT_HOPS, 4);
    assert_eq!(MAX_NAME_BYTES, 64);
    assert_eq!(MAX_LOCK_DOC_BYTES, 16_384);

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
        (LockError::BadKey(String::from("abc")), "lock.bad_key"),
        (
            LockError::UnknownScope(String::from("root")),
            "lock.unknown_scope",
        ),
        (
            LockError::NegatedPresentedFact,
            "lock.negated_presented_fact",
        ),
        (LockError::Cycle(lref("world", Verb::Enter)), "lock.cycle"),
        (LockError::TooManyHops, "lock.too_many_hops"),
    ];

    for (err, expected) in cases {
        assert_eq!(err.code(), expected);
    }
}

#[test]
fn parse_lock_doc_example_json_parity_and_document_refusals() {
    let example = "[lock.speak]\nall-of = [{ role = \"member\" }, { not = { tag = \"muted\" } }]\n";
    let parsed = parse_lock_doc(example);
    assert!(parsed.is_ok());
    if let Ok(locks) = parsed {
        assert_eq!(locks.len(), 1);
        let speak = locks.get(&Verb::Speak);
        assert!(speak.is_some());
        if let Some(expr) = speak {
            let encoded = serde_json::to_string(expr).ok();
            assert_eq!(
                encoded.as_deref(),
                Some("{\"all-of\":[{\"role\":\"member\"},{\"not\":{\"tag\":\"muted\"}}]}")
            );
        }
    }

    // Unknown top-level TOML table is rejected with lock.parse (#[serde(deny_unknown_fields)]).
    let unknown_top = "[lock.enter]\nconst = true\n[extra]\nfoo = 1\n";
    assert_eq!(
        parse_lock_doc(unknown_top).err().map(|e| e.code()),
        Some("lock.parse")
    );

    // Unknown verb table is rejected with lock.unknown_verb.
    let unknown_verb = "[lock.teleport]\nconst = true\n";
    assert_eq!(
        parse_lock_doc(unknown_verb).err().map(|e| e.code()),
        Some("lock.unknown_verb")
    );

    // Document exceeding MAX_LOCK_DOC_BYTES is rejected with lock.too_large before TOML parsing.
    let oversized = " ".repeat(MAX_LOCK_DOC_BYTES + 1);
    assert_eq!(parse_lock_doc(&oversized), Err(LockError::TooLarge));
}

#[test]
fn validate_lock_boundaries_negation_ban_and_stored_name_compat() {
    // Depth 12 passes; depth 13 fails with TooDeep.
    let mut depth12 = LockExpr::Const(true);
    for _ in 1..MAX_LOCK_DEPTH {
        depth12 = LockExpr::AllOf(vec![depth12]);
    }
    assert_eq!(depth12.depth(), MAX_LOCK_DEPTH);
    assert_eq!(validate_lock(&depth12), Ok(()));

    let depth13 = LockExpr::AllOf(vec![depth12]);
    assert_eq!(depth13.depth(), MAX_LOCK_DEPTH + 1);
    assert_eq!(validate_lock(&depth13), Err(LockError::TooDeep));

    // 128 nodes passes; 129 nodes fails with TooManyNodes.
    let kids_127: Vec<LockExpr> = (0..(MAX_LOCK_NODES - 1))
        .map(|_| LockExpr::Const(true))
        .collect();
    let nodes128 = LockExpr::AllOf(kids_127);
    assert_eq!(nodes128.node_count(), MAX_LOCK_NODES);
    assert_eq!(validate_lock(&nodes128), Ok(()));

    let kids_128: Vec<LockExpr> = (0..MAX_LOCK_NODES).map(|_| LockExpr::Const(true)).collect();
    let nodes129 = LockExpr::AllOf(kids_128);
    assert_eq!(nodes129.node_count(), MAX_LOCK_NODES + 1);
    assert_eq!(validate_lock(&nodes129), Err(LockError::TooManyNodes));

    // Negation ban: `not` may not wrap a descendant `scope` or `lock` atom.
    let neg_scope = LockExpr::Not(Box::new(LockExpr::AnyOf(vec![LockExpr::Scope(
        String::from("chat"),
    )])));
    assert_eq!(
        validate_lock(&neg_scope),
        Err(LockError::NegatedPresentedFact)
    );
    let neg_lock = LockExpr::Not(Box::new(LockExpr::Lock(lref("room:a", Verb::Enter))));
    assert_eq!(
        validate_lock(&neg_lock),
        Err(LockError::NegatedPresentedFact)
    );

    // Key/member hex validation (64 hex chars, case-insensitive).
    let valid_hex = "aAbBcCdDeEfF01234567890123456789aAbBcCdDeEfF01234567890123456789";
    assert_eq!(
        validate_lock(&LockExpr::Key(String::from(valid_hex))),
        Ok(())
    );
    assert_eq!(
        validate_lock(&LockExpr::Member(String::from(valid_hex))),
        Ok(())
    );
    assert_eq!(
        validate_lock(&LockExpr::Key(String::from("abcd")))
            .err()
            .map(|e| e.code()),
        Some("lock.bad_key")
    );

    // All 7 scope names recognized; unknown scope fails with lock.unknown_scope.
    for s in [
        "join",
        "chat",
        "input",
        "delegate",
        "history",
        "builder",
        "moderator",
    ] {
        assert!(scope_by_name(s).is_some());
        assert_eq!(validate_lock(&LockExpr::Scope(String::from(s))), Ok(()));
    }
    assert_eq!(scope_by_name("admin"), None);
    assert_eq!(
        validate_lock(&LockExpr::Scope(String::from("admin")))
            .err()
            .map(|e| e.code()),
        Some("lock.unknown_scope")
    );

    // New names reject whitespace/control chars; validate_stored_lock uses length-only checks.
    let spaced_role = LockExpr::Role(String::from(" legacy "));
    assert_eq!(validate_lock(&spaced_role), Err(LockError::BadName));
    assert_eq!(validate_stored_lock(&spaced_role), Ok(()));

    let too_long_role = LockExpr::Role("r".repeat(MAX_NAME_BYTES + 1));
    assert_eq!(validate_lock(&too_long_role), Err(LockError::BadName));
    assert_eq!(
        validate_stored_lock(&too_long_role),
        Err(LockError::BadName)
    );
}

#[test]
fn indirect_references_missing_targets_cycles_and_hop_limit_contract() {
    let facts = AdmissionFacts {
        agent: [0x11; 32],
        scopes: Some(WorldScopes::JOIN),
        ..AdmissionFacts::default()
    };

    // Missing reference is legal to save, evaluates false, and allows an any-of sibling to pass.
    let missing = LockExpr::Lock(lref("room:missing", Verb::Enter));
    assert_eq!(
        validate_references(&lref("world", Verb::Enter), &missing, &NoLocks),
        Ok(())
    );
    assert!(!evaluate(&missing, &facts, &NoLocks).admitted);

    let fallback_any = LockExpr::AnyOf(vec![missing, LockExpr::Const(true)]);
    assert!(evaluate(&fallback_any, &facts, &NoLocks).admitted);

    // Empty all-of passes; empty any-of fails.
    assert!(evaluate(&LockExpr::AllOf(Vec::new()), &facts, &NoLocks).admitted);
    assert!(!evaluate(&LockExpr::AnyOf(Vec::new()), &facts, &NoLocks).admitted);

    // Direct self-cycle is rejected with lock.cycle.
    let self_ref = lref("room:self", Verb::Speak);
    assert_eq!(
        validate_references(&self_ref, &LockExpr::Lock(self_ref.clone()), &NoLocks),
        Err(LockError::Cycle(self_ref))
    );

    // Chain of 4 hops passes validate_references and evaluates true; 5 hops fails with TooManyHops.
    let mut map = BTreeMap::new();
    map.insert((String::from("h4"), Verb::Enter), LockExpr::Const(true));
    map.insert(
        (String::from("h3"), Verb::Enter),
        LockExpr::Lock(lref("h4", Verb::Enter)),
    );
    map.insert(
        (String::from("h2"), Verb::Enter),
        LockExpr::Lock(lref("h3", Verb::Enter)),
    );
    map.insert(
        (String::from("h1"), Verb::Enter),
        LockExpr::Lock(lref("h2", Verb::Enter)),
    );
    let resolver = MapResolver { locks: map };

    let hop4_lock = LockExpr::Lock(lref("h1", Verb::Enter));
    assert_eq!(
        validate_references(&lref("h0", Verb::Enter), &hop4_lock, &resolver),
        Ok(())
    );
    assert!(evaluate(&hop4_lock, &facts, &resolver).admitted);

    // Adding one more hop ahead of h0 makes a 5-hop chain: rejected at save and false at eval.
    let mut map5 = resolver.locks;
    map5.insert((String::from("h0"), Verb::Enter), hop4_lock);
    let resolver5 = MapResolver { locks: map5 };
    let hop5_lock = LockExpr::Lock(lref("h0", Verb::Enter));
    assert_eq!(
        validate_references(&lref("root", Verb::Enter), &hop5_lock, &resolver5),
        Err(LockError::TooManyHops)
    );
    assert!(!evaluate(&hop5_lock, &facts, &resolver5).admitted);
}
