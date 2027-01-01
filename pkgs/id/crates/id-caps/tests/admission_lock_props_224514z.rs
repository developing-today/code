//! Property-based tests for `id_caps::admission_lock` (run `224514z`).
//!
//! Covers `Verb` round-trips, `decode_key_hex` case-insensitivity and
//! rejection paths, `validate_lock` negation/bound refusals, `evaluate`
//! boolean laws (empty identities, De Morgan on world-held atoms),
//! `validate_references` cycle/hop detection, and `parse_lock_doc` bounds.

use std::collections::BTreeMap;

use id_caps::admission_lock::{
    AdmissionFacts, LockError, LockExpr, LockRef, MAX_INDIRECT_HOPS, MAX_LOCK_DEPTH,
    MAX_LOCK_DOC_BYTES, MAX_LOCK_NODES, NoLocks, Verb, decode_key_hex, evaluate, parse_lock_doc,
    scope_by_name, validate_lock, validate_references,
};
use proptest::prelude::*;

fn arb_verb() -> impl Strategy<Value = Verb> {
    prop_oneof![
        Just(Verb::Enter),
        Just(Verb::Use),
        Just(Verb::Speak),
        Just(Verb::Build),
        Just(Verb::Delegate),
    ]
}

fn arb_key_bytes() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn to_hex_lower(bytes: &[u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn to_hex_upper(bytes: &[u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02X}");
    }
    out
}

fn arb_world_held_atom() -> impl Strategy<Value = LockExpr> {
    prop_oneof![
        Just(LockExpr::Const(true)),
        Just(LockExpr::Const(false)),
        "[a-z]{1,12}".prop_map(LockExpr::Role),
        "[a-z]{1,12}".prop_map(LockExpr::Tag),
    ]
}

proptest! {
    #[test]
    fn verb_roundtrips_name_display_and_serde(verb in arb_verb()) {
        prop_assert_eq!(Verb::from_name(verb.name()), Some(verb));
        prop_assert_eq!(format!("{verb}"), verb.name());
        let encoded = serde_json::to_string(&verb);
        prop_assert!(encoded.is_ok());
        if let Ok(json) = encoded {
            let decoded: Result<Verb, _> = serde_json::from_str(&json);
            prop_assert_eq!(decoded.ok(), Some(verb));
        }
    }

    #[test]
    fn decode_key_hex_is_case_insensitive_and_rejects_bad_lengths(
        bytes in arb_key_bytes(),
        bad_len in (0usize..=80).prop_filter("not 64", |l| *l != 64),
    ) {
        let lo = to_hex_lower(&bytes);
        let hi = to_hex_upper(&bytes);
        prop_assert_eq!(decode_key_hex(&lo), Some(bytes));
        prop_assert_eq!(decode_key_hex(&hi), Some(bytes));

        let bad = "a".repeat(bad_len);
        prop_assert_eq!(decode_key_hex(&bad), None);
    }

    #[test]
    fn validate_lock_rejects_negated_scope_and_lock(
        domain in "[a-z]{1,10}",
        verb in arb_verb(),
        scope in prop_oneof![Just("join"), Just("chat"), Just("input"), Just("delegate"), Just("history"), Just("builder"), Just("moderator")],
    ) {
        prop_assert!(scope_by_name(scope).is_some());
        let neg_scope = LockExpr::Not(Box::new(LockExpr::Scope(String::from(scope))));
        prop_assert_eq!(validate_lock(&neg_scope), Err(LockError::NegatedPresentedFact));

        let neg_lock = LockExpr::Not(Box::new(LockExpr::AllOf(vec![LockExpr::Lock(LockRef {
            domain,
            verb,
        })])));
        prop_assert_eq!(validate_lock(&neg_lock), Err(LockError::NegatedPresentedFact));
    }

    #[test]
    fn validate_lock_enforces_depth_and_node_bounds(extra_depth in 1usize..=4) {
        let mut expr = LockExpr::Const(true);
        for _ in 1..(MAX_LOCK_DEPTH + extra_depth) {
            expr = LockExpr::Not(Box::new(expr));
        }
        prop_assert_eq!(validate_lock(&expr), Err(LockError::TooDeep));

        let too_many = LockExpr::AllOf(vec![LockExpr::Const(true); MAX_LOCK_NODES]);
        prop_assert_eq!(validate_lock(&too_many), Err(LockError::TooManyNodes));
    }

    #[test]
    fn evaluate_satisfies_empty_identities_and_de_morgan(
        a in arb_world_held_atom(),
        b in arb_world_held_atom(),
        role in "[a-z]{1,12}",
        tag in "[a-z]{1,12}",
    ) {
        let mut facts = AdmissionFacts::default();
        facts.roles.insert(role);
        facts.tags.insert(tag);

        prop_assert!(evaluate(&LockExpr::AllOf(Vec::new()), &facts, &NoLocks).admitted);
        prop_assert!(!evaluate(&LockExpr::AnyOf(Vec::new()), &facts, &NoLocks).admitted);

        let lhs = LockExpr::Not(Box::new(LockExpr::AllOf(vec![a.clone(), b.clone()])));
        let rhs = LockExpr::AnyOf(vec![
            LockExpr::Not(Box::new(a)),
            LockExpr::Not(Box::new(b)),
        ]);
        prop_assert_eq!(
            evaluate(&lhs, &facts, &NoLocks).admitted,
            evaluate(&rhs, &facts, &NoLocks).admitted
        );
    }

    #[test]
    fn validate_references_detects_self_cycle_and_hop_overflow(
        verb in arb_verb(),
        extra in 1usize..=2,
    ) {
        let root = LockRef {
            domain: String::from("world"),
            verb,
        };
        let self_ref = LockExpr::Lock(root.clone());
        prop_assert_eq!(
            validate_references(&root, &self_ref, &NoLocks),
            Err(LockError::Cycle(root.clone()))
        );

        let mut map = BTreeMap::new();
        let chain_len = MAX_INDIRECT_HOPS + extra;
        for i in 0..chain_len {
            let cur = LockRef {
                domain: format!("d{i}"),
                verb,
            };
            let next = LockRef {
                domain: format!("d{}", i + 1),
                verb,
            };
            map.insert(cur, LockExpr::Lock(next));
        }
        let first_hop = LockExpr::Lock(LockRef {
            domain: String::from("d0"),
            verb,
        });
        prop_assert_eq!(
            validate_references(&root, &first_hop, &map),
            Err(LockError::TooManyHops)
        );
    }

    #[test]
    fn parse_lock_doc_rejects_oversized_input(extra in 1usize..=32) {
        let doc = " ".repeat(MAX_LOCK_DOC_BYTES + extra);
        prop_assert_eq!(parse_lock_doc(&doc), Err(LockError::TooLarge));
    }
}
