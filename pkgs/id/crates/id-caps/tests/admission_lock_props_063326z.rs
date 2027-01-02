//! Property-based tests for `id_caps::admission_lock` (Refs #21488).
//!
//! Covers verb/scope bijections, hex key decoding, negation anti-bypass,
//! scope monotonicity for valid locks, strict vs. stored name validation,
//! depth/node bounds, indirect hop/cycle enforcement, short-circuit deciding
//! atoms, and `parse_lock_doc` size/verb guardrails.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::admission_lock::{
    AdmissionFacts, LockError, LockExpr, LockRef, MAX_INDIRECT_HOPS, MAX_LOCK_DEPTH,
    MAX_LOCK_DOC_BYTES, MAX_LOCK_NODES, MAX_NAME_BYTES, NoLocks, Verb, decode_key_hex, evaluate,
    parse_lock_doc, scope_by_name, validate_lock, validate_references, validate_stored_lock,
};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

const CANONICAL_SCOPES: [(&str, WorldScopes); 7] = [
    ("join", WorldScopes::JOIN),
    ("chat", WorldScopes::CHAT),
    ("input", WorldScopes::INPUT),
    ("delegate", WorldScopes::DELEGATE),
    ("history", WorldScopes::HISTORY),
    ("builder", WorldScopes::BUILDER),
    ("moderator", WorldScopes::MODERATOR),
];

fn encode_hex_with_case(bytes: &[u8; 32], upper_mask: u64) -> String {
    let mut out = String::with_capacity(64);
    for (idx, byte) in bytes.iter().enumerate() {
        let hi = (byte >> 4) & 0x0f;
        let lo = byte & 0x0f;
        let hi_upper = ((upper_mask >> (idx * 2 % 64)) & 1) == 1;
        let lo_upper = ((upper_mask >> ((idx * 2 + 1) % 64)) & 1) == 1;
        out.push(nibble_char(hi, hi_upper));
        out.push(nibble_char(lo, lo_upper));
    }
    out
}

fn nibble_char(nibble: u8, upper: bool) -> char {
    match nibble {
        0..=9 => char::from(b'0' + nibble),
        10..=15 => {
            let base = if upper { b'A' } else { b'a' };
            char::from(base + (nibble - 10))
        }
        _ => '0',
    }
}

fn arb_valid_name() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9][a-zA-Z0-9:_-]{0,15}".prop_map(String::from)
}

fn arb_scope_name() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(String::from("join")),
        Just(String::from("chat")),
        Just(String::from("input")),
        Just(String::from("delegate")),
        Just(String::from("history")),
        Just(String::from("builder")),
        Just(String::from("moderator")),
    ]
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

fn arb_world_scopes() -> impl Strategy<Value = WorldScopes> {
    (0u8..128u8).prop_filter_map("valid WorldScopes bitmask", WorldScopes::from_bits)
}

fn arb_world_held_atom() -> impl Strategy<Value = LockExpr> {
    prop_oneof![
        arb_valid_name().prop_map(LockExpr::Role),
        arb_valid_name().prop_map(LockExpr::Tag),
        any::<[u8; 32]>().prop_map(|k| LockExpr::Key(encode_hex_with_case(&k, 0))),
        any::<[u8; 32]>().prop_map(|m| LockExpr::Member(encode_hex_with_case(&m, 0))),
        any::<bool>().prop_map(LockExpr::Const),
    ]
}

fn arb_world_held_tree() -> impl Strategy<Value = LockExpr> {
    arb_world_held_atom().prop_recursive(3, 16, 3, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..=3).prop_map(LockExpr::AllOf),
            prop::collection::vec(inner.clone(), 0..=3).prop_map(LockExpr::AnyOf),
            inner.prop_map(|kid| LockExpr::Not(Box::new(kid))),
        ]
    })
}

fn arb_valid_direct_lock() -> impl Strategy<Value = LockExpr> {
    let leaf = prop_oneof![
        arb_world_held_atom(),
        arb_scope_name().prop_map(LockExpr::Scope),
        arb_world_held_tree().prop_map(|t| LockExpr::Not(Box::new(t))),
    ];
    leaf.prop_recursive(3, 24, 3, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..=3).prop_map(LockExpr::AllOf),
            prop::collection::vec(inner, 0..=3).prop_map(LockExpr::AnyOf),
        ]
    })
}

fn arb_facts() -> impl Strategy<Value = AdmissionFacts> {
    (
        any::<[u8; 32]>(),
        prop::collection::btree_set(any::<[u8; 32]>(), 0..=3),
        prop::collection::btree_set(arb_valid_name(), 0..=4),
        prop::collection::btree_set(arb_valid_name(), 0..=4),
        prop::collection::btree_set(any::<[u8; 32]>(), 0..=3),
        prop::option::of(arb_world_scopes()),
    )
        .prop_map(
            |(agent, keys, roles, tags, members, scopes)| AdmissionFacts {
                agent,
                keys,
                roles,
                tags,
                members,
                scopes,
            },
        )
}

proptest! {
    #[test]
    fn verb_and_scope_bijections_hold(arbitrary in "[a-z_]{1,20}") {
        let mut seen_names = BTreeSet::new();
        let mut seen_scopes = BTreeSet::new();
        for verb in Verb::ALL {
            prop_assert!(seen_names.insert(verb.name()));
            prop_assert!(seen_scopes.insert(verb.scope().bits()));
            prop_assert_eq!(Verb::from_name(verb.name()), Some(verb));
            prop_assert_eq!(verb.to_string(), verb.name());
        }

        let is_known_verb = Verb::ALL.iter().any(|v| v.name() == arbitrary);
        prop_assert_eq!(Verb::from_name(&arbitrary).is_some(), is_known_verb);

        for (name, scope) in CANONICAL_SCOPES {
            prop_assert_eq!(scope_by_name(name), Some(scope));
        }
        let is_known_scope = CANONICAL_SCOPES.iter().any(|(n, _)| *n == arbitrary);
        prop_assert_eq!(scope_by_name(&arbitrary).is_some(), is_known_scope);
    }

    #[test]
    fn decode_key_hex_is_case_insensitive_and_strict_on_format(
        key in any::<[u8; 32]>(),
        upper_mask in any::<u64>(),
        bad_len in prop_oneof![0usize..64, 65usize..96],
        bad_pos in 0usize..64,
    ) {
        let encoded = encode_hex_with_case(&key, upper_mask);
        prop_assert_eq!(decode_key_hex(&encoded), Some(key));

        let wrong_len = "a".repeat(bad_len);
        prop_assert_eq!(decode_key_hex(&wrong_len), None);

        let mut corrupted = encoded.into_bytes();
        corrupted[bad_pos] = b'g';
        let corrupted_str = String::from_utf8(corrupted)
            .map_err(|e| TestCaseError::fail(format!("utf8: {e}")))?;
        prop_assert_eq!(decode_key_hex(&corrupted_str), None);
    }

    #[test]
    fn negation_over_scope_or_indirect_lock_is_always_refused(
        scope in arb_scope_name(),
        domain in arb_valid_name(),
        verb in arb_verb(),
        use_scope in any::<bool>(),
        wrap_mode in 0u8..4,
    ) {
        let forbidden_leaf = if use_scope {
            LockExpr::Scope(scope)
        } else {
            LockExpr::Lock(LockRef { domain, verb })
        };
        let inner = match wrap_mode {
            0 => forbidden_leaf,
            1 => LockExpr::AllOf(vec![LockExpr::Const(true), forbidden_leaf]),
            2 => LockExpr::AnyOf(vec![LockExpr::Const(false), forbidden_leaf]),
            _ => LockExpr::Not(Box::new(forbidden_leaf)),
        };
        let negated = LockExpr::Not(Box::new(inner));
        prop_assert_eq!(validate_lock(&negated), Err(LockError::NegatedPresentedFact));
        prop_assert_eq!(validate_stored_lock(&negated), Err(LockError::NegatedPresentedFact));
    }

    #[test]
    fn valid_direct_locks_are_monotone_in_presented_scopes(
        lock in arb_valid_direct_lock(),
        facts in arb_facts(),
        extra_scope in arb_world_scopes(),
    ) {
        prop_assert_eq!(validate_lock(&lock), Ok(()));

        let base_decision = evaluate(&lock, &facts, &NoLocks);
        let mut widened = facts.clone();
        widened.scopes = Some(match facts.scopes {
            Some(existing) => existing.union(extra_scope),
            None => extra_scope,
        });
        let widened_decision = evaluate(&lock, &widened, &NoLocks);

        if base_decision.admitted {
            prop_assert!(widened_decision.admitted);
        }
    }

    #[test]
    fn validate_lock_vs_stored_lock_whitespace_and_length_bounds(
        core in "[a-zA-Z0-9]{1,20}",
        pad in prop_oneof![Just(" "), Just("\t"), Just("\n")],
        prefix in any::<bool>(),
        excess in 1usize..16,
    ) {
        let dirty = if prefix {
            format!("{pad}{core}")
        } else {
            format!("{core}{pad}")
        };
        let dirty_role = LockExpr::Role(dirty.clone());
        let dirty_tag = LockExpr::Tag(dirty.clone());
        let dirty_ref = LockExpr::Lock(LockRef {
            domain: dirty,
            verb: Verb::Enter,
        });

        prop_assert_eq!(validate_lock(&dirty_role), Err(LockError::BadName));
        prop_assert_eq!(validate_stored_lock(&dirty_role), Ok(()));
        prop_assert_eq!(validate_lock(&dirty_tag), Err(LockError::BadName));
        prop_assert_eq!(validate_stored_lock(&dirty_tag), Ok(()));
        prop_assert_eq!(validate_lock(&dirty_ref), Err(LockError::BadName));
        prop_assert_eq!(validate_stored_lock(&dirty_ref), Ok(()));

        let empty_role = LockExpr::Role(String::new());
        prop_assert_eq!(validate_lock(&empty_role), Err(LockError::BadName));
        prop_assert_eq!(validate_stored_lock(&empty_role), Err(LockError::BadName));

        let too_long = LockExpr::Tag("a".repeat(MAX_NAME_BYTES + excess));
        prop_assert_eq!(validate_lock(&too_long), Err(LockError::BadName));
        prop_assert_eq!(validate_stored_lock(&too_long), Err(LockError::BadName));
    }

    #[test]
    fn depth_and_node_count_limits_enforce_exact_boundaries(
        depth in 1usize..=(MAX_LOCK_DEPTH + 3),
        children in 0usize..=(MAX_LOCK_NODES + 4),
    ) {
        let mut chain = LockExpr::Const(true);
        for _ in 1..depth {
            chain = LockExpr::Not(Box::new(chain));
        }
        prop_assert_eq!(chain.depth(), depth);
        if depth <= MAX_LOCK_DEPTH {
            prop_assert_eq!(validate_lock(&chain), Ok(()));
        } else {
            prop_assert_eq!(validate_lock(&chain), Err(LockError::TooDeep));
        }

        let wide = LockExpr::AllOf(vec![LockExpr::Const(true); children]);
        let total_nodes = 1 + children;
        prop_assert_eq!(wide.node_count(), total_nodes);
        if total_nodes <= MAX_LOCK_NODES {
            prop_assert_eq!(validate_lock(&wide), Ok(()));
        } else {
            prop_assert_eq!(validate_lock(&wide), Err(LockError::TooManyNodes));
        }
    }

    #[test]
    fn indirect_chains_respect_hop_limit_cycles_and_missing_targets(
        hops in 1usize..=(MAX_INDIRECT_HOPS + 2),
        verb in arb_verb(),
        terminal in any::<bool>(),
    ) {
        let mut resolver: BTreeMap<LockRef, LockExpr> = BTreeMap::new();
        for idx in 1..hops {
            let from = LockRef {
                domain: format!("dom{idx}"),
                verb,
            };
            let to = LockRef {
                domain: format!("dom{}", idx + 1),
                verb,
            };
            resolver.insert(from, LockExpr::Lock(to));
        }
        resolver.insert(
            LockRef {
                domain: format!("dom{hops}"),
                verb,
            },
            LockExpr::Const(terminal),
        );

        let root_ref = LockRef {
            domain: String::from("dom0"),
            verb,
        };
        let root_lock = LockExpr::Lock(LockRef {
            domain: String::from("dom1"),
            verb,
        });
        let facts = AdmissionFacts::default();

        if hops <= MAX_INDIRECT_HOPS {
            prop_assert_eq!(validate_references(&root_ref, &root_lock, &resolver), Ok(()));
            let dec = evaluate(&root_lock, &facts, &resolver);
            prop_assert_eq!(dec.admitted, terminal);
        } else {
            prop_assert_eq!(
                validate_references(&root_ref, &root_lock, &resolver),
                Err(LockError::TooManyHops)
            );
            let dec = evaluate(&root_lock, &facts, &resolver);
            prop_assert!(!dec.admitted);
        }

        // Replacing the terminal lock with a back-edge to dom0 creates a cycle
        // whenever hops <= MAX_INDIRECT_HOPS.
        if hops <= MAX_INDIRECT_HOPS {
            resolver.insert(
                LockRef {
                    domain: format!("dom{hops}"),
                    verb,
                },
                LockExpr::Lock(root_ref.clone()),
            );
            prop_assert_eq!(
                validate_references(&root_ref, &root_lock, &resolver),
                Err(LockError::Cycle(root_ref.clone()))
            );
        }

        // A missing indirect target is allowed at save time and fails closed at eval time.
        let missing = LockExpr::Lock(LockRef {
            domain: String::from("missing_domain"),
            verb,
        });
        prop_assert_eq!(validate_references(&root_ref, &missing, &NoLocks), Ok(()));
        let missing_dec = evaluate(&missing, &facts, &NoLocks);
        prop_assert!(!missing_dec.admitted);
        prop_assert_eq!(missing_dec.deciding, Some(missing));
    }

    #[test]
    fn short_circuit_deciding_atom_and_doc_size_guard(
        prefix_len in 0usize..5,
        suffix_len in 0usize..5,
        extra_bytes in 1usize..64,
        bad_verb in "[a-z]{6,12}",
    ) {
        let facts = AdmissionFacts {
            roles: BTreeSet::from([String::from("ok")]),
            ..AdmissionFacts::default()
        };

        // Empty combinators yield None as deciding atom.
        let empty_all = evaluate(&LockExpr::AllOf(Vec::new()), &facts, &NoLocks);
        prop_assert!(empty_all.admitted);
        prop_assert_eq!(empty_all.deciding, None);

        let empty_any = evaluate(&LockExpr::AnyOf(Vec::new()), &facts, &NoLocks);
        prop_assert!(!empty_any.admitted);
        prop_assert_eq!(empty_any.deciding, None);

        // AllOf short-circuits on the first failing atom.
        let mut all_kids = vec![LockExpr::Role(String::from("ok")); prefix_len];
        let first_fail = LockExpr::Role(String::from("first_fail"));
        all_kids.push(first_fail.clone());
        all_kids.extend((0..suffix_len).map(|i| LockExpr::Role(format!("later_{i}"))));
        let all_dec = evaluate(&LockExpr::AllOf(all_kids), &facts, &NoLocks);
        prop_assert!(!all_dec.admitted);
        prop_assert_eq!(all_dec.deciding, Some(first_fail));

        // AnyOf short-circuits on the first passing atom.
        let mut any_kids: Vec<LockExpr> = (0..prefix_len)
            .map(|i| LockExpr::Role(format!("miss_{i}")))
            .collect();
        let first_hit = LockExpr::Role(String::from("ok"));
        any_kids.push(first_hit.clone());
        any_kids.extend((0..suffix_len).map(|_| LockExpr::Const(true)));
        let any_dec = evaluate(&LockExpr::AnyOf(any_kids), &facts, &NoLocks);
        prop_assert!(any_dec.admitted);
        prop_assert_eq!(any_dec.deciding, Some(first_hit));

        // Document size guardrail triggers before TOML parsing.
        let oversized = "#".repeat(MAX_LOCK_DOC_BYTES + extra_bytes);
        prop_assert_eq!(parse_lock_doc(&oversized), Err(LockError::TooLarge));

        // Unknown verb in [lock.<verb>] is rejected.
        if Verb::from_name(&bad_verb).is_none() {
            let doc = format!("[lock.{bad_verb}]\nconst = true\n");
            prop_assert_eq!(parse_lock_doc(&doc), Err(LockError::UnknownVerb(bad_verb)));
        }
    }
}
