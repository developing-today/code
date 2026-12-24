//! Standalone `WANTS_PROTOCOL.md` vs. `id_caps::admission_lock` contract tests
//! (Refs #20792, #20785, #28216).
//!
//! Pins `Verb` <-> `WorldScopes` mapping, `LockExpr` kebab-case TOML/JSON wire
//! format, `LockError::code()` stable refusal codes, depth/node/hop/name/doc
//! bounds, negation safety over subject-presented `Scope` and indirect `Lock`,
//! cycle/hop-limit detection in `validate_references`, and `proptest!`
//! invariants over `evaluate` and `decode_key_hex`.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::admission_lock::{
    AdmissionFacts, Decision, LockError, LockExpr, LockRef, MAX_INDIRECT_HOPS, MAX_LOCK_DEPTH,
    MAX_LOCK_DOC_BYTES, MAX_LOCK_NODES, MAX_NAME_BYTES, NoLocks, Verb, decode_key_hex, evaluate,
    parse_lock_doc, scope_by_name, validate_lock, validate_references,
};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

const LOWER_HEX_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const UPPER_HEX_A: &str = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
const KEY_A: [u8; 32] = [0xaa; 32];

fn lock_ref(domain: &str, verb: Verb) -> LockRef {
    LockRef {
        domain: domain.to_owned(),
        verb,
    }
}

#[test]
fn lock_error_codes_and_display_strings_are_stable() {
    let cases = [
        (LockError::Parse("bad".to_owned()), "lock.parse"),
        (LockError::TooLarge, "lock.too_large"),
        (
            LockError::UnknownVerb("fly".to_owned()),
            "lock.unknown_verb",
        ),
        (LockError::TooDeep, "lock.too_deep"),
        (LockError::TooManyNodes, "lock.too_many_nodes"),
        (LockError::BadName, "lock.bad_name"),
        (LockError::BadKey("xyz".to_owned()), "lock.bad_key"),
        (
            LockError::UnknownScope("root".to_owned()),
            "lock.unknown_scope",
        ),
        (
            LockError::NegatedPresentedFact,
            "lock.negated_presented_fact",
        ),
        (
            LockError::Cycle(lock_ref("world", Verb::Enter)),
            "lock.cycle",
        ),
        (LockError::TooManyHops, "lock.too_many_hops"),
    ];

    let mut seen_codes = BTreeSet::new();
    for (err, expected_code) in cases {
        assert_eq!(err.code(), expected_code);
        assert!(seen_codes.insert(expected_code));
        assert!(!format!("{err}").is_empty());
    }
    assert_eq!(seen_codes.len(), 11);
}

#[test]
fn scope_by_name_maps_all_seven_canonical_scopes_and_rejects_case_variants() {
    let cases = [
        ("join", WorldScopes::JOIN),
        ("chat", WorldScopes::CHAT),
        ("input", WorldScopes::INPUT),
        ("delegate", WorldScopes::DELEGATE),
        ("history", WorldScopes::HISTORY),
        ("builder", WorldScopes::BUILDER),
        ("moderator", WorldScopes::MODERATOR),
    ];

    for (name, expected) in cases {
        assert_eq!(scope_by_name(name), Some(expected));
    }
    for invalid in ["", "JOIN", "Chat", " join", "admin", "owner", "*"] {
        assert_eq!(scope_by_name(invalid), None);
    }
}

#[test]
fn validate_references_enforces_exact_max_indirect_hops_and_cycle_detection() {
    let mut store: BTreeMap<LockRef, LockExpr> = BTreeMap::new();
    // Chain: d0 -> d1 -> d2 -> d3 -> d4 (4 hops, valid)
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

    let root_ref = lock_ref("d0", Verb::Enter);
    let root_lock = LockExpr::Lock(lock_ref("d1", Verb::Enter));
    assert_eq!(MAX_INDIRECT_HOPS, 4);
    assert_eq!(validate_references(&root_ref, &root_lock, &store), Ok(()));

    let decision = evaluate(&root_lock, &AdmissionFacts::default(), &store);
    assert!(decision.admitted);

    // Extending d4 -> d5 makes a 5-hop chain: rejected at save and fails closed at eval.
    store.insert(
        lock_ref("d4", Verb::Enter),
        LockExpr::Lock(lock_ref("d5", Verb::Enter)),
    );
    store.insert(lock_ref("d5", Verb::Enter), LockExpr::Const(true));
    assert_eq!(
        validate_references(&root_ref, &root_lock, &store),
        Err(LockError::TooManyHops)
    );
    let eval_too_deep = evaluate(&root_lock, &AdmissionFacts::default(), &store);
    assert!(!eval_too_deep.admitted);

    // Direct self-cycle is rejected with LockError::Cycle.
    let self_cycle = LockExpr::Lock(root_ref.clone());
    assert_eq!(
        validate_references(&root_ref, &self_cycle, &NoLocks),
        Err(LockError::Cycle(root_ref))
    );
}

#[test]
fn check_name_rejects_whitespace_and_controls_and_hex_accepts_uppercase() {
    // Oracle: `check_name` rejects empty, overlong, whitespace-padded/only,
    // and ASCII/Unicode control-character names with `LockError::BadName`.
    assert_eq!(MAX_NAME_BYTES, 64);
    assert_eq!(
        validate_lock(&LockExpr::Role("   ".to_owned())),
        Err(LockError::BadName)
    );
    assert_eq!(
        validate_lock(&LockExpr::Tag("line1\nline2".to_owned())),
        Err(LockError::BadName)
    );
    assert_eq!(
        validate_lock(&LockExpr::Lock(lock_ref("room\0id", Verb::Speak))),
        Err(LockError::BadName)
    );
    assert_eq!(
        validate_lock(&LockExpr::Role(" mod".to_owned())),
        Err(LockError::BadName)
    );
    assert_eq!(
        validate_lock(&LockExpr::Role("mod ".to_owned())),
        Err(LockError::BadName)
    );
    assert_eq!(
        validate_lock(&LockExpr::Tag("a\tb".to_owned())),
        Err(LockError::BadName)
    );
    assert_eq!(
        validate_lock(&LockExpr::Tag("a\rb".to_owned())),
        Err(LockError::BadName)
    );
    assert_eq!(
        validate_lock(&LockExpr::Tag("\u{0085}".to_owned())),
        Err(LockError::BadName)
    );

    // `decode_key_hex` intentionally remains case-insensitive (0-9a-fA-F) for
    // backward compatibility and matches decoded `[u8; 32]` agent bytes.
    assert_eq!(decode_key_hex(UPPER_HEX_A), Some(KEY_A));
    assert_eq!(decode_key_hex(LOWER_HEX_A), Some(KEY_A));
    let facts = AdmissionFacts {
        agent: KEY_A,
        ..AdmissionFacts::default()
    };
    assert!(evaluate(&LockExpr::Key(UPPER_HEX_A.to_owned()), &facts, &NoLocks).admitted);
}

#[test]
fn decision_deciding_atom_behavior_on_any_of_and_not_empty_all_of() {
    // Oracle: matches the reconciled `Decision::deciding` contract:
    // `AnyOf` refusal returns the LAST failing alternative, and `Not(AllOf([]))`
    // refuses with `deciding: None`.
    let facts = AdmissionFacts::default();
    let any_fail = LockExpr::AnyOf(vec![
        LockExpr::Role("first".to_owned()),
        LockExpr::Role("second".to_owned()),
    ]);
    assert_eq!(
        evaluate(&any_fail, &facts, &NoLocks),
        Decision {
            admitted: false,
            deciding: Some(LockExpr::Role("second".to_owned())),
        }
    );

    let not_empty_all = LockExpr::Not(Box::new(LockExpr::AllOf(Vec::new())));
    assert_eq!(
        evaluate(&not_empty_all, &facts, &NoLocks),
        Decision {
            admitted: false,
            deciding: None,
        }
    );
}

#[test]
fn parse_lock_doc_enforces_exact_doc_byte_limit() {
    assert_eq!(MAX_LOCK_DOC_BYTES, 16 * 1024);
    let prefix = "[lock.enter]\nconst = true\n";
    let pad_len = MAX_LOCK_DOC_BYTES - prefix.len();
    let exact_doc = format!("{prefix}{}", " ".repeat(pad_len));
    assert_eq!(exact_doc.len(), MAX_LOCK_DOC_BYTES);
    assert!(parse_lock_doc(&exact_doc).is_ok());

    let over_doc = format!("{exact_doc} ");
    assert_eq!(over_doc.len(), MAX_LOCK_DOC_BYTES + 1);
    assert_eq!(parse_lock_doc(&over_doc), Err(LockError::TooLarge));
}

fn world_held_lock_strategy() -> impl Strategy<Value = LockExpr> {
    let leaf = prop_oneof![
        "[a-z]{1,8}".prop_map(LockExpr::Role),
        "[a-z]{1,8}".prop_map(LockExpr::Tag),
        any::<bool>().prop_map(LockExpr::Const),
        Just(LockExpr::Key(LOWER_HEX_A.to_owned())),
        Just(LockExpr::Member(LOWER_HEX_A.to_owned())),
    ];

    leaf.prop_recursive(4, 24, 3, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..=3).prop_map(LockExpr::AllOf),
            prop::collection::vec(inner.clone(), 0..=3).prop_map(LockExpr::AnyOf),
            inner.prop_map(|child| LockExpr::Not(Box::new(child))),
        ]
    })
}

fn facts_strategy() -> impl Strategy<Value = AdmissionFacts> {
    (
        any::<bool>(),
        prop::collection::btree_set("[a-z]{1,8}", 0..=4),
        prop::collection::btree_set("[a-z]{1,8}", 0..=4),
        any::<bool>(),
    )
        .prop_map(|(agent_is_a, roles, tags, member_is_a)| {
            let mut members = BTreeSet::new();
            if member_is_a {
                members.insert(KEY_A);
            }
            AdmissionFacts {
                agent: if agent_is_a { KEY_A } else { [0x11; 32] },
                keys: BTreeSet::new(),
                roles,
                tags,
                members,
                scopes: Some(WorldScopes::GUEST),
            }
        })
}

proptest! {
    #[test]
    fn prop_valid_world_held_locks_json_round_trip_and_double_negation_involution(
        expr in world_held_lock_strategy(),
        facts in facts_strategy(),
    ) {
        prop_assume!(expr.depth() + 2 <= MAX_LOCK_DEPTH);
        prop_assume!(expr.node_count() + 2 <= MAX_LOCK_NODES);
        prop_assert_eq!(validate_lock(&expr), Ok(()));

        let encoded = serde_json::to_string(&expr);
        prop_assert!(encoded.is_ok());
        if let Ok(json) = encoded {
            let decoded = serde_json::from_str::<LockExpr>(&json);
            prop_assert_eq!(decoded.ok(), Some(expr.clone()));
        }

        let direct = evaluate(&expr, &facts, &NoLocks);
        let double_not = LockExpr::Not(Box::new(LockExpr::Not(Box::new(expr))));
        prop_assert_eq!(validate_lock(&double_not), Ok(()));
        let negated_twice = evaluate(&double_not, &facts, &NoLocks);
        prop_assert_eq!(negated_twice.admitted, direct.admitted);
    }

    #[test]
    fn prop_negated_scope_or_indirect_lock_always_rejected(
        scope in prop::sample::select(&["join", "chat", "input", "delegate", "history", "builder", "moderator"][..]),
        domain in "[a-z:]{1,12}",
        verb in prop::sample::select(&Verb::ALL[..]),
    ) {
        let neg_scope = LockExpr::Not(Box::new(LockExpr::Scope((*scope).to_owned())));
        prop_assert_eq!(validate_lock(&neg_scope), Err(LockError::NegatedPresentedFact));

        let neg_lock = LockExpr::Not(Box::new(LockExpr::Lock(LockRef { domain, verb })));
        prop_assert_eq!(validate_lock(&neg_lock), Err(LockError::NegatedPresentedFact));
    }

    #[test]
    fn prop_decode_key_hex_round_trips_any_32_byte_key(bytes in any::<[u8; 32]>()) {
        let hex_lower: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        let hex_upper: String = bytes.iter().map(|b| format!("{b:02X}")).collect();
        prop_assert_eq!(decode_key_hex(&hex_lower), Some(bytes));
        prop_assert_eq!(decode_key_hex(&hex_upper), Some(bytes));
    }
}
