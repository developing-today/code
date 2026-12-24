#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for `id_caps::admission_lock` covering Verb/hex
//! codecs, depth/node/negation validation bounds, boolean algebra and
//! fail-closed evaluation, indirect hop-limit & cycle parity, and TOML
//! document parsing guards.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use id_caps::admission_lock::{
    AdmissionFacts, LockError, LockExpr, LockRef, MAX_INDIRECT_HOPS, MAX_LOCK_DEPTH,
    MAX_LOCK_DOC_BYTES, MAX_LOCK_NODES, MAX_NAME_BYTES, NoLocks, Verb, decode_key_hex, evaluate,
    parse_lock_doc, scope_by_name, validate_lock, validate_references,
};
use proptest::prelude::*;

fn to_hex_lower(bytes: &[u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn to_hex_upper(bytes: &[u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for b in bytes {
        let _ = write!(out, "{b:02X}");
    }
    out
}

fn arb_verb() -> impl Strategy<Value = Verb> {
    prop_oneof![
        Just(Verb::Enter),
        Just(Verb::Use),
        Just(Verb::Speak),
        Just(Verb::Build),
        Just(Verb::Delegate),
    ]
}

fn arb_valid_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9:_-]{0,24}"
}

fn arb_scope_name() -> impl Strategy<Value = &'static str> {
    prop_oneof![
        Just("join"),
        Just("chat"),
        Just("input"),
        Just("delegate"),
        Just("history"),
        Just("builder"),
        Just("moderator"),
    ]
}

fn arb_world_held_atom() -> impl Strategy<Value = LockExpr> {
    prop_oneof![
        any::<[u8; 32]>().prop_map(|k| LockExpr::Key(to_hex_lower(&k))),
        arb_valid_name().prop_map(LockExpr::Role),
        arb_valid_name().prop_map(LockExpr::Tag),
        any::<[u8; 32]>().prop_map(|m| LockExpr::Member(to_hex_lower(&m))),
        any::<bool>().prop_map(LockExpr::Const),
    ]
}

proptest! {
    #[test]
    fn verb_bijection_and_scope_mapping(verb in arb_verb()) {
        prop_assert!(Verb::ALL.contains(&verb));
        prop_assert_eq!(Verb::from_name(verb.name()), Some(verb));
        prop_assert_eq!(verb.to_string(), verb.name());
        prop_assert!(verb.scope() != id_caps::world_scopes::WorldScopes::EMPTY);

        let Ok(json) = serde_json::to_string(&verb) else {
            return Err(TestCaseError::fail("Verb JSON serialize failed"));
        };
        let Ok(decoded) = serde_json::from_str::<Verb>(&json) else {
            return Err(TestCaseError::fail("Verb JSON deserialize failed"));
        };
        prop_assert_eq!(decoded, verb);
    }

    #[test]
    fn decode_key_hex_roundtrip_and_invalid_rejections(
        key in any::<[u8; 32]>(),
        bad_len in prop_oneof![0_usize..=63_usize, 65_usize..=96_usize],
        bad_pos in 0_usize..64_usize,
    ) {
        let lower = to_hex_lower(&key);
        let upper = to_hex_upper(&key);
        prop_assert_eq!(decode_key_hex(&lower), Some(key));
        prop_assert_eq!(decode_key_hex(&upper), Some(key));

        // Wrong length is always rejected.
        let wrong_len = "a".repeat(bad_len);
        prop_assert_eq!(decode_key_hex(&wrong_len), None);

        // Replacing any single byte with non-hex 'g' is rejected.
        let mut mutated = lower.into_bytes();
        mutated[bad_pos] = b'g';
        let Ok(bad_str) = String::from_utf8(mutated) else {
            return Err(TestCaseError::fail("ASCII mutation should stay UTF-8"));
        };
        prop_assert_eq!(decode_key_hex(&bad_str), None);
    }

    #[test]
    fn validate_lock_bounds_and_negation_invariants(
        scope in arb_scope_name(),
        domain in arb_valid_name(),
        verb in arb_verb(),
        atom in arb_world_held_atom(),
    ) {
        // World-held atom and its negation are valid.
        prop_assert_eq!(validate_lock(&atom), Ok(()));
        prop_assert_eq!(validate_lock(&LockExpr::Not(Box::new(atom.clone()))), Ok(()));

        // Direct or nested `not` over `scope` or `lock` is refused as NegatedPresentedFact.
        let neg_scope = LockExpr::Not(Box::new(LockExpr::Scope(scope.to_owned())));
        prop_assert_eq!(validate_lock(&neg_scope), Err(LockError::NegatedPresentedFact));

        let nested_neg_lock = LockExpr::Not(Box::new(LockExpr::AnyOf(vec![
            atom,
            LockExpr::Lock(LockRef { domain, verb }),
        ])));
        prop_assert_eq!(
            validate_lock(&nested_neg_lock),
            Err(LockError::NegatedPresentedFact)
        );

        // Exact MAX_LOCK_DEPTH passes; MAX_LOCK_DEPTH + 1 fails with TooDeep.
        let mut exact_depth = LockExpr::Const(true);
        for _ in 1..MAX_LOCK_DEPTH {
            exact_depth = LockExpr::Not(Box::new(exact_depth));
        }
        prop_assert_eq!(exact_depth.depth(), MAX_LOCK_DEPTH);
        prop_assert_eq!(validate_lock(&exact_depth), Ok(()));

        let too_deep = LockExpr::Not(Box::new(exact_depth));
        prop_assert_eq!(too_deep.depth(), MAX_LOCK_DEPTH + 1);
        prop_assert_eq!(validate_lock(&too_deep), Err(LockError::TooDeep));

        // Exact MAX_LOCK_NODES passes; MAX_LOCK_NODES + 1 fails with TooManyNodes.
        let exact_nodes = LockExpr::AllOf(vec![LockExpr::Const(true); MAX_LOCK_NODES - 1]);
        prop_assert_eq!(exact_nodes.node_count(), MAX_LOCK_NODES);
        prop_assert_eq!(validate_lock(&exact_nodes), Ok(()));

        let too_many = LockExpr::AllOf(vec![LockExpr::Const(true); MAX_LOCK_NODES]);
        prop_assert_eq!(too_many.node_count(), MAX_LOCK_NODES + 1);
        prop_assert_eq!(validate_lock(&too_many), Err(LockError::TooManyNodes));

        // Empty or overlong role name fails with BadName.
        prop_assert_eq!(validate_lock(&LockExpr::Role(String::new())), Err(LockError::BadName));
        prop_assert_eq!(
            validate_lock(&LockExpr::Role("r".repeat(MAX_NAME_BYTES + 1))),
            Err(LockError::BadName)
        );
        prop_assert_eq!(
            validate_lock(&LockExpr::Role("r".repeat(MAX_NAME_BYTES))),
            Ok(())
        );
    }

    #[test]
    fn evaluate_boolean_identities_and_scope_monotonicity(
        agent in any::<[u8; 32]>(),
        alt_key in any::<[u8; 32]>(),
        member_id in any::<[u8; 32]>(),
        role_name in arb_valid_name(),
        tag_name in arb_valid_name(),
        scope_name in arb_scope_name(),
        atom in arb_world_held_atom(),
    ) {
        let mut facts = AdmissionFacts {
            agent,
            keys: BTreeSet::from([alt_key]),
            roles: BTreeSet::from([role_name.clone()]),
            tags: BTreeSet::from([tag_name.clone()]),
            members: BTreeSet::from([member_id]),
            scopes: scope_by_name(scope_name),
        };

        // Empty AllOf passes, empty AnyOf fails, both with deciding = None.
        let all_empty = evaluate(&LockExpr::AllOf(Vec::new()), &facts, &NoLocks);
        prop_assert!(all_empty.admitted);
        prop_assert!(all_empty.deciding.is_none());

        let any_empty = evaluate(&LockExpr::AnyOf(Vec::new()), &facts, &NoLocks);
        prop_assert!(!any_empty.admitted);
        prop_assert!(any_empty.deciding.is_none());

        // Double negation on world-held atom preserves outcome.
        let direct = evaluate(&atom, &facts, &NoLocks);
        let double_neg = evaluate(
            &LockExpr::Not(Box::new(LockExpr::Not(Box::new(atom)))),
            &facts,
            &NoLocks,
        );
        prop_assert_eq!(direct.admitted, double_neg.admitted);

        // Positive atoms match populated facts.
        prop_assert!(evaluate(&LockExpr::Key(to_hex_lower(&agent)), &facts, &NoLocks).admitted);
        prop_assert!(evaluate(&LockExpr::Key(to_hex_upper(&alt_key)), &facts, &NoLocks).admitted);
        prop_assert!(evaluate(&LockExpr::Role(role_name), &facts, &NoLocks).admitted);
        prop_assert!(evaluate(&LockExpr::Tag(tag_name), &facts, &NoLocks).admitted);
        prop_assert!(
            evaluate(&LockExpr::Member(to_hex_lower(&member_id)), &facts, &NoLocks).admitted
        );
        prop_assert!(evaluate(&LockExpr::Scope(scope_name.to_owned()), &facts, &NoLocks).admitted);

        // Removing scopes makes Scope fail closed.
        facts.scopes = None;
        prop_assert!(!evaluate(&LockExpr::Scope(scope_name.to_owned()), &facts, &NoLocks).admitted);

        // Missing indirect lock fails closed.
        let missing = LockExpr::Lock(LockRef {
            domain: "room:nowhere".to_owned(),
            verb: Verb::Enter,
        });
        let miss_dec = evaluate(&missing, &facts, &NoLocks);
        prop_assert!(!miss_dec.admitted);
        prop_assert_eq!(miss_dec.deciding, Some(missing));
    }

    #[test]
    fn indirect_hop_limit_and_cycle_detection_parity(
        verb in arb_verb(),
        chain_len in 1_usize..=(MAX_INDIRECT_HOPS + 2),
    ) {
        let mut resolver: BTreeMap<LockRef, LockExpr> = BTreeMap::new();
        for hop in 1..chain_len {
            let cur = LockRef {
                domain: format!("d{hop}"),
                verb,
            };
            let next = LockRef {
                domain: format!("d{}", hop + 1),
                verb,
            };
            resolver.insert(cur, LockExpr::Lock(next));
        }
        resolver.insert(
            LockRef {
                domain: format!("d{chain_len}"),
                verb,
            },
            LockExpr::Const(true),
        );

        let root_ref = LockRef {
            domain: "d0".to_owned(),
            verb,
        };
        let root_lock = LockExpr::Lock(LockRef {
            domain: "d1".to_owned(),
            verb,
        });

        let val_res = validate_references(&root_ref, &root_lock, &resolver);
        let eval_res = evaluate(&root_lock, &AdmissionFacts::default(), &resolver);

        if chain_len <= MAX_INDIRECT_HOPS {
            prop_assert_eq!(val_res, Ok(()));
            prop_assert!(eval_res.admitted);
        } else {
            prop_assert_eq!(val_res, Err(LockError::TooManyHops));
            prop_assert!(!eval_res.admitted);
        }

        // Direct self-cycle is always rejected with LockError::Cycle.
        let self_ref = LockExpr::Lock(root_ref.clone());
        prop_assert_eq!(
            validate_references(&root_ref, &self_ref, &resolver),
            Err(LockError::Cycle(root_ref))
        );
    }

    #[test]
    fn parse_lock_doc_valid_oversize_and_unknown_verb(
        verb in arb_verb(),
        role_name in "[a-z][a-z0-9_-]{1,16}",
        unknown_verb in "zzz_[a-z]{3,10}",
    ) {
        let doc = format!("[lock.{}]\nrole = \"{}\"\n", verb.name(), role_name);
        let Ok(parsed) = parse_lock_doc(&doc) else {
            return Err(TestCaseError::fail("valid lock doc should parse"));
        };
        prop_assert_eq!(parsed.get(&verb), Some(&LockExpr::Role(role_name.clone())));

        let bad_verb_doc = format!("[lock.{unknown_verb}]\nrole = \"{role_name}\"\n");
        prop_assert_eq!(
            parse_lock_doc(&bad_verb_doc),
            Err(LockError::UnknownVerb(unknown_verb))
        );

        // Input exceeding MAX_LOCK_DOC_BYTES is rejected before TOML parsing.
        let huge = "#".repeat(MAX_LOCK_DOC_BYTES + 1);
        prop_assert_eq!(parse_lock_doc(&huge), Err(LockError::TooLarge));
    }
}
