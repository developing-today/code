//! Property-based tests for `id_caps::admission_lock`.
//!
//! Covers `Verb` and `scope_by_name` round-trips, `decode_key_hex` encoding and
//! rejection invariants, `validate_lock` vs `validate_stored_lock` name rules,
//! negation restrictions (`not` over `scope` or `lock`), depth/node bounds,
//! `evaluate` boolean semantics and case-insensitive key/member matching, and
//! `validate_references` cycle detection and `MAX_INDIRECT_HOPS` enforcement.

use std::collections::BTreeMap;

use id_caps::admission_lock::{
    AdmissionFacts, LockError, LockExpr, LockRef, MAX_INDIRECT_HOPS, MAX_LOCK_DEPTH,
    MAX_LOCK_DOC_BYTES, MAX_LOCK_NODES, MAX_NAME_BYTES, NoLocks, Verb, decode_key_hex, evaluate,
    parse_lock_doc, scope_by_name, validate_lock, validate_references, validate_stored_lock,
};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn to_hex_lower(bytes: [u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for b in bytes {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

fn to_hex_upper(bytes: [u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for b in bytes {
        out.push_str(&format!("{b:02X}"));
    }
    out
}

proptest! {
    #[test]
    fn verb_and_scope_name_round_trips(
        verb_idx in 0_usize..Verb::ALL.len(),
        bad in "[A-Z][a-z]{1,12}",
    ) {
        let v = Verb::ALL[verb_idx];
        prop_assert_eq!(Verb::from_name(v.name()), Some(v));
        prop_assert_eq!(format!("{v}"), v.name());
        prop_assert_eq!(Verb::from_name(&bad), None);

        for (name, scope) in [
            ("join", WorldScopes::JOIN),
            ("chat", WorldScopes::CHAT),
            ("input", WorldScopes::INPUT),
            ("delegate", WorldScopes::DELEGATE),
            ("history", WorldScopes::HISTORY),
            ("builder", WorldScopes::BUILDER),
            ("moderator", WorldScopes::MODERATOR),
        ] {
            prop_assert_eq!(scope_by_name(name), Some(scope));
        }
        prop_assert_eq!(scope_by_name(&bad), None);
    }

    #[test]
    fn decode_key_hex_round_trips_both_cases_and_rejects_bad_input(
        key in any::<[u8; 32]>(),
        bad_len in 0_usize..64,
    ) {
        let lower = to_hex_lower(key);
        let upper = to_hex_upper(key);
        prop_assert_eq!(decode_key_hex(&lower), Some(key));
        prop_assert_eq!(decode_key_hex(&upper), Some(key));
        prop_assert_eq!(decode_key_hex(&lower[..bad_len]), None);

        let mut non_hex = lower;
        non_hex.replace_range(0..1, "g");
        prop_assert_eq!(decode_key_hex(&non_hex), None);
    }

    #[test]
    fn validate_lock_enforces_name_rules_and_rejects_negated_presented_facts(
        name in "[a-zA-Z0-9_ :.-]{1,80}",
        pad_space in any::<bool>(),
        use_lock_ref in any::<bool>(),
    ) {
        let candidate = if pad_space {
            format!(" {name} ")
        } else {
            name.clone()
        };
        let expr = LockExpr::Role(candidate.clone());
        let expected_stored_ok = !candidate.is_empty() && candidate.len() <= MAX_NAME_BYTES;
        let expected_live_ok = expected_stored_ok
            && candidate.trim() == candidate
            && !candidate.chars().any(char::is_control);

        prop_assert_eq!(validate_stored_lock(&expr).is_ok(), expected_stored_ok);
        prop_assert_eq!(validate_lock(&expr).is_ok(), expected_live_ok);

        let unnegatable = if use_lock_ref {
            LockExpr::Lock(LockRef {
                domain: "room:stage".to_owned(),
                verb: Verb::Speak,
            })
        } else {
            LockExpr::Scope("chat".to_owned())
        };
        let wrapped = LockExpr::Not(Box::new(unnegatable));
        prop_assert_eq!(validate_lock(&wrapped), Err(LockError::NegatedPresentedFact));
        prop_assert_eq!(
            validate_stored_lock(&wrapped),
            Err(LockError::NegatedPresentedFact)
        );
    }

    #[test]
    fn validate_lock_enforces_depth_node_count_and_doc_size_bounds(
        extra_depth in 0_usize..=4,
        leaf_count in 1_usize..=(MAX_LOCK_NODES + 10),
    ) {
        let target_depth = MAX_LOCK_DEPTH + extra_depth;
        let mut expr = LockExpr::Const(true);
        for _ in 1..target_depth {
            expr = LockExpr::Not(Box::new(expr));
        }
        prop_assert_eq!(expr.depth(), target_depth);
        if target_depth > MAX_LOCK_DEPTH {
            prop_assert_eq!(validate_lock(&expr), Err(LockError::TooDeep));
        } else {
            prop_assert_eq!(validate_lock(&expr), Ok(()));
        }

        let wide = LockExpr::AllOf(vec![LockExpr::Const(true); leaf_count]);
        prop_assert_eq!(wide.node_count(), 1 + leaf_count);
        if 1 + leaf_count > MAX_LOCK_NODES {
            prop_assert_eq!(validate_lock(&wide), Err(LockError::TooManyNodes));
        } else {
            prop_assert_eq!(validate_lock(&wide), Ok(()));
        }

        let oversized_doc = "a".repeat(MAX_LOCK_DOC_BYTES + 1);
        prop_assert_eq!(parse_lock_doc(&oversized_doc), Err(LockError::TooLarge));
    }

    #[test]
    fn evaluate_boolean_laws_and_case_insensitive_key_member_matching(
        agent in any::<[u8; 32]>(),
        other in any::<[u8; 32]>(),
        flag_a in any::<bool>(),
        flag_b in any::<bool>(),
        use_upper in any::<bool>(),
    ) {
        let mut facts = AdmissionFacts {
            agent,
            scopes: Some(WorldScopes::GUEST),
            ..AdmissionFacts::default()
        };
        facts.members.insert(agent);

        let a = LockExpr::Const(flag_a);
        let b = LockExpr::Const(flag_b);

        prop_assert_eq!(
            evaluate(&LockExpr::AllOf(vec![a.clone(), b.clone()]), &facts, &NoLocks).admitted,
            flag_a && flag_b
        );
        prop_assert_eq!(
            evaluate(&LockExpr::AnyOf(vec![a.clone(), b]), &facts, &NoLocks).admitted,
            flag_a || flag_b
        );
        prop_assert_eq!(
            evaluate(&LockExpr::Not(Box::new(a)), &facts, &NoLocks).admitted,
            !flag_a
        );
        prop_assert!(evaluate(&LockExpr::AllOf(Vec::new()), &facts, &NoLocks).admitted);
        prop_assert!(!evaluate(&LockExpr::AnyOf(Vec::new()), &facts, &NoLocks).admitted);

        let hex_agent = if use_upper {
            to_hex_upper(agent)
        } else {
            to_hex_lower(agent)
        };
        let hex_other = to_hex_lower(other);
        prop_assert!(evaluate(&LockExpr::Key(hex_agent.clone()), &facts, &NoLocks).admitted);
        prop_assert!(evaluate(&LockExpr::Member(hex_agent), &facts, &NoLocks).admitted);
        prop_assert_eq!(
            evaluate(&LockExpr::Key(hex_other), &facts, &NoLocks).admitted,
            other == agent
        );
    }

    #[test]
    fn validate_references_detects_cycles_and_enforces_max_indirect_hops(
        chain_len in 1_usize..=(MAX_INDIRECT_HOPS + 2),
    ) {
        let mut map: BTreeMap<LockRef, LockExpr> = BTreeMap::new();
        for i in 0..chain_len {
            let from = LockRef {
                domain: format!("d{i}"),
                verb: Verb::Enter,
            };
            let to = LockRef {
                domain: format!("d{}", i + 1),
                verb: Verb::Enter,
            };
            map.insert(from, LockExpr::Lock(to));
        }
        let root = LockRef {
            domain: "root".to_owned(),
            verb: Verb::Enter,
        };
        let root_lock = LockExpr::Lock(LockRef {
            domain: "d0".to_owned(),
            verb: Verb::Enter,
        });
        let res = validate_references(&root, &root_lock, &map);
        if chain_len >= MAX_INDIRECT_HOPS {
            prop_assert_eq!(res, Err(LockError::TooManyHops));
        } else {
            prop_assert_eq!(res, Ok(()));
        }

        // Self-cycle is always refused.
        let self_ref = LockRef {
            domain: "self".to_owned(),
            verb: Verb::Speak,
        };
        let self_lock = LockExpr::Lock(self_ref.clone());
        prop_assert_eq!(
            validate_references(&self_ref, &self_lock, &NoLocks),
            Err(LockError::Cycle(self_ref))
        );
    }
}
