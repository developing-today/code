//! Property-based tests for `id_caps::admission_lock` (#4403, #25105).
//!
//! Covers `Verb` parsing, `decode_key_hex` round-trips and case insensitivity,
//! boolean evaluation algebra, negation safety (`Not` over `Scope` / `Lock`),
//! depth and node bounds, indirect-reference hop caps and cycle detection, and
//! `parse_lock_doc` size limits and TOML round-trips.

use std::collections::BTreeMap;

use id_caps::admission_lock::{
    AdmissionFacts, LockError, LockExpr, LockRef, MAX_INDIRECT_HOPS, MAX_LOCK_DEPTH,
    MAX_LOCK_DOC_BYTES, MAX_LOCK_NODES, NoLocks, Verb, decode_key_hex, evaluate, parse_lock_doc,
    scope_by_name, validate_lock, validate_references, validate_stored_lock,
};
use proptest::prelude::*;

const VALID_SCOPES: &[&str] = &[
    "join",
    "chat",
    "input",
    "delegate",
    "history",
    "builder",
    "moderator",
];

fn encode_hex(bytes: &[u8; 32], uppercase: bool) -> String {
    const LOWER: &[u8; 16] = b"0123456789abcdef";
    const UPPER: &[u8; 16] = b"0123456789ABCDEF";
    let table = if uppercase { UPPER } else { LOWER };
    let mut out = String::with_capacity(64);
    for &byte in bytes {
        if let Some(&hi) = table.get(usize::from(byte >> 4)) {
            out.push(char::from(hi));
        }
        if let Some(&lo) = table.get(usize::from(byte & 0x0f)) {
            out.push(char::from(lo));
        }
    }
    out
}

proptest! {
    #[test]
    fn prop_verb_name_roundtrip_and_unknown_rejected(
        idx in 0..Verb::ALL.len(),
        other in "[a-zA-Z0-9_\\-]{0,24}",
    ) {
        let Some(&verb) = Verb::ALL.get(idx) else {
            return Err(TestCaseError::fail("index out of bounds for Verb::ALL"));
        };
        prop_assert_eq!(Verb::from_name(verb.name()), Some(verb));
        prop_assert_eq!(format!("{verb}"), verb.name());

        if !Verb::ALL.iter().any(|v| v.name() == other) {
            prop_assert_eq!(Verb::from_name(&other), None);
        }
    }

    #[test]
    fn prop_decode_key_hex_roundtrip_and_case_insensitivity(
        bytes in any::<[u8; 32]>(),
        uppercase in any::<bool>(),
    ) {
        let hex = encode_hex(&bytes, uppercase);
        prop_assert_eq!(hex.len(), 64);
        prop_assert_eq!(decode_key_hex(&hex), Some(bytes));
    }

    #[test]
    fn prop_decode_key_hex_rejects_wrong_length_or_non_hex(
        raw in "[0-9a-zA-Z_\\- ]{0,80}",
    ) {
        let valid = raw.len() == 64 && raw.bytes().all(|b| b.is_ascii_hexdigit());
        prop_assert_eq!(decode_key_hex(&raw).is_some(), valid);
    }

    #[test]
    fn prop_boolean_algebra_and_empty_combinators(
        a in any::<bool>(),
        b in any::<bool>(),
        c in any::<bool>(),
    ) {
        let facts = AdmissionFacts::default();

        let d_const = evaluate(&LockExpr::Const(a), &facts, &NoLocks);
        prop_assert_eq!(d_const.admitted, a);

        let double_neg = LockExpr::Not(Box::new(LockExpr::Not(Box::new(LockExpr::Const(a)))));
        prop_assert_eq!(evaluate(&double_neg, &facts, &NoLocks).admitted, a);

        let all = LockExpr::AllOf(vec![
            LockExpr::Const(a),
            LockExpr::Const(b),
            LockExpr::Const(c),
        ]);
        prop_assert_eq!(evaluate(&all, &facts, &NoLocks).admitted, a && b && c);

        let any = LockExpr::AnyOf(vec![
            LockExpr::Const(a),
            LockExpr::Const(b),
            LockExpr::Const(c),
        ]);
        prop_assert_eq!(evaluate(&any, &facts, &NoLocks).admitted, a || b || c);

        let empty_all = evaluate(&LockExpr::AllOf(Vec::new()), &facts, &NoLocks);
        prop_assert!(empty_all.admitted);
        prop_assert_eq!(empty_all.deciding, None);

        let empty_any = evaluate(&LockExpr::AnyOf(Vec::new()), &facts, &NoLocks);
        prop_assert!(!empty_any.admitted);
        prop_assert_eq!(empty_any.deciding, None);
    }

    #[test]
    fn prop_negating_scope_or_lock_is_always_rejected(
        scope_idx in 0..VALID_SCOPES.len(),
        verb_idx in 0..Verb::ALL.len(),
        domain_suffix in "[a-z0-9_]{1,16}",
    ) {
        let Some(&scope_name) = VALID_SCOPES.get(scope_idx) else {
            return Err(TestCaseError::fail("missing scope name"));
        };
        let Some(&verb) = Verb::ALL.get(verb_idx) else {
            return Err(TestCaseError::fail("missing verb"));
        };
        prop_assert!(scope_by_name(scope_name).is_some());

        let neg_scope = LockExpr::Not(Box::new(LockExpr::Scope(String::from(scope_name))));
        prop_assert_eq!(validate_lock(&neg_scope), Err(LockError::NegatedPresentedFact));
        prop_assert_eq!(
            validate_stored_lock(&neg_scope),
            Err(LockError::NegatedPresentedFact)
        );
        prop_assert_eq!(
            LockError::NegatedPresentedFact.code(),
            "lock.negated_presented_fact"
        );

        let neg_lock = LockExpr::Not(Box::new(LockExpr::AllOf(vec![LockExpr::Lock(LockRef {
            domain: format!("room:{domain_suffix}"),
            verb,
        })])));
        prop_assert_eq!(validate_lock(&neg_lock), Err(LockError::NegatedPresentedFact));
        prop_assert_eq!(
            validate_stored_lock(&neg_lock),
            Err(LockError::NegatedPresentedFact)
        );
    }

    #[test]
    fn prop_depth_and_node_bounds_are_enforced(
        extra_depth in 0usize..=6,
        child_count in 0usize..=(MAX_LOCK_NODES + 8),
    ) {
        let mut expr = LockExpr::Const(true);
        let depth_target = MAX_LOCK_DEPTH + extra_depth;
        for _ in 1..depth_target {
            expr = LockExpr::Not(Box::new(expr));
        }
        prop_assert_eq!(expr.depth(), depth_target);
        prop_assert_eq!(expr.node_count(), depth_target);
        if depth_target <= MAX_LOCK_DEPTH {
            prop_assert_eq!(validate_lock(&expr), Ok(()));
        } else {
            prop_assert_eq!(validate_lock(&expr), Err(LockError::TooDeep));
        }

        let flat = LockExpr::AllOf(vec![LockExpr::Const(true); child_count]);
        prop_assert_eq!(flat.node_count(), child_count + 1);
        if child_count + 1 <= MAX_LOCK_NODES {
            prop_assert_eq!(validate_lock(&flat), Ok(()));
        } else {
            prop_assert_eq!(validate_lock(&flat), Err(LockError::TooManyNodes));
        }
    }

    #[test]
    fn prop_indirect_chain_hops_and_cycle_detection(
        chain_len in 1usize..=8,
        verb_idx in 0..Verb::ALL.len(),
    ) {
        let Some(&verb) = Verb::ALL.get(verb_idx) else {
            return Err(TestCaseError::fail("missing verb"));
        };
        let mut map: BTreeMap<LockRef, LockExpr> = BTreeMap::new();
        for i in 1..chain_len {
            let cur = LockRef {
                domain: format!("room:d{i}"),
                verb,
            };
            let next = LockRef {
                domain: format!("room:d{}", i + 1),
                verb,
            };
            map.insert(cur, LockExpr::Lock(next));
        }
        map.insert(
            LockRef {
                domain: format!("room:d{chain_len}"),
                verb,
            },
            LockExpr::Const(true),
        );

        let root_ref = LockRef {
            domain: String::from("room:d0"),
            verb,
        };
        let root_lock = LockExpr::Lock(LockRef {
            domain: String::from("room:d1"),
            verb,
        });

        let val_res = validate_references(&root_ref, &root_lock, &map);
        let eval_res = evaluate(&root_lock, &AdmissionFacts::default(), &map);
        if chain_len <= MAX_INDIRECT_HOPS {
            prop_assert_eq!(val_res, Ok(()));
            prop_assert!(eval_res.admitted);
        } else {
            prop_assert_eq!(val_res, Err(LockError::TooManyHops));
            prop_assert!(!eval_res.admitted);
        }

        // Introduce a cycle back to root_ref within hop budget
        if chain_len <= MAX_INDIRECT_HOPS {
            map.insert(
                LockRef {
                    domain: format!("room:d{chain_len}"),
                    verb,
                },
                LockExpr::Lock(root_ref.clone()),
            );
            prop_assert_eq!(
                validate_references(&root_ref, &root_lock, &map),
                Err(LockError::Cycle(root_ref))
            );
        }
    }

    #[test]
    fn prop_parse_lock_doc_size_cap_and_role_roundtrip(
        verb_idx in 0..Verb::ALL.len(),
        role in "[a-z0-9_-]{1,24}",
        extra_bytes in 1usize..=128,
    ) {
        let oversized = " ".repeat(MAX_LOCK_DOC_BYTES + extra_bytes);
        prop_assert_eq!(parse_lock_doc(&oversized), Err(LockError::TooLarge));

        let Some(&verb) = Verb::ALL.get(verb_idx) else {
            return Err(TestCaseError::fail("missing verb"));
        };
        let doc = format!("[lock.{}]\nrole = \"{role}\"\n", verb.name());
        let parsed = match parse_lock_doc(&doc) {
            Ok(locks) => locks,
            Err(err) => return Err(TestCaseError::fail(format!("unexpected parse error: {err}"))),
        };
        let Some(lock) = parsed.get(&verb) else {
            return Err(TestCaseError::fail("parsed map missing expected verb"));
        };
        prop_assert_eq!(lock, &LockExpr::Role(role.clone()));

        let mut facts = AdmissionFacts::default();
        prop_assert!(!evaluate(lock, &facts, &NoLocks).admitted);
        facts.roles.insert(role);
        prop_assert!(evaluate(lock, &facts, &NoLocks).admitted);
    }
}
