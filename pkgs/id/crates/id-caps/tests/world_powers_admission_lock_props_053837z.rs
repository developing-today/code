//! Property-based tests for `id_caps::world_powers` and `id_caps::admission_lock`.
//!
//! Covers `WorldPowers` boolean lattice algebra, name/bit round-trips,
//! legacy `WorldScopes` implication, and `admission_lock` key hex decoding,
//! boolean evaluation, negation/depth/node bounds, and indirect hop/cycle limits.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use id_caps::admission_lock::{
    AdmissionFacts, LockError, LockExpr, LockRef, MAX_INDIRECT_HOPS, MAX_LOCK_DEPTH,
    MAX_LOCK_DOC_BYTES, MAX_LOCK_NODES, NoLocks, Verb, decode_key_hex, evaluate, parse_lock_doc,
    scope_by_name, validate_lock, validate_references, validate_stored_lock,
};
use id_caps::world_powers::{MUTED_TAG, WorldPowers, power_to_change_tag};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn powers_strat() -> impl Strategy<Value = WorldPowers> {
    (0u16..=WorldPowers::all_recognized().bits())
        .prop_filter_map("recognized WorldPowers bits", WorldPowers::from_bits)
}

fn scopes_strat() -> impl Strategy<Value = WorldScopes> {
    (0u8..=WorldScopes::all_recognized().bits())
        .prop_filter_map("recognized WorldScopes bits", WorldScopes::from_bits)
}

fn hex_lower(bytes: &[u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn hex_upper(bytes: &[u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for b in bytes {
        let _ = write!(out, "{b:02X}");
    }
    out
}

proptest! {
    #[test]
    fn prop_world_powers_boolean_lattice_names_and_implied_by(
        a in powers_strat(),
        b in powers_strat(),
        c in powers_strat(),
        scopes in scopes_strat(),
    ) {
        // Bit round-trip and cardinality invariants.
        prop_assert_eq!(WorldPowers::from_bits(a.bits()), Some(a));
        prop_assert_eq!(a.is_empty(), a == WorldPowers::EMPTY);
        prop_assert_eq!(a.count(), a.bits().count_ones());

        // Commutativity, associativity, absorption, and difference partition.
        prop_assert_eq!(a.union(b), b.union(a));
        prop_assert_eq!(a.intersect(b), b.intersect(a));
        prop_assert_eq!(a.union(b).union(c), a.union(b.union(c)));
        prop_assert_eq!(a.intersect(b).intersect(c), a.intersect(b.intersect(c)));
        prop_assert!(a.union(b).contains(a));
        prop_assert!(a.contains(a.intersect(b)));
        prop_assert!(a.difference(b).intersect(b).is_empty());
        prop_assert_eq!(a.difference(b).union(a.intersect(b)), a);

        // Name round-trip and Display formatting.
        let names: Vec<&'static str> = a.names().collect();
        prop_assert_eq!(WorldPowers::from_names(names.iter().copied()), Some(a));
        prop_assert_eq!(a.to_string(), names.join(","));

        // Legacy WorldScopes implication and effective union.
        let implied = WorldPowers::implied_by(scopes);
        prop_assert_eq!(implied.contains(WorldPowers::INSTALL), scopes.is_builder());
        prop_assert_eq!(implied.contains(WorldPowers::REVOKE), scopes.is_moderator());
        prop_assert_eq!(implied.contains(WorldPowers::BOOT), scopes.is_moderator());
        prop_assert_eq!(implied.contains(WorldPowers::MUTE), scopes.is_moderator());
        prop_assert_eq!(WorldPowers::effective(scopes, a), implied.union(a));
    }

    #[test]
    fn prop_world_powers_rejects_unrecognized_high_bits(
        low in 0u16..=WorldPowers::all_recognized().bits(),
        high_bit in 9u16..16,
    ) {
        let bad = low | (1u16 << high_bit);
        prop_assert_eq!(WorldPowers::from_bits(bad), None);
    }

    #[test]
    fn prop_admission_lock_key_hex_and_boolean_laws(
        agent in prop::array::uniform32(any::<u8>()),
        alt_key in prop::array::uniform32(any::<u8>()),
        has_role_a in any::<bool>(),
        has_tag_muted in any::<bool>(),
        scopes_opt in prop::option::of(scopes_strat()),
    ) {
        let lower = hex_lower(&agent);
        let upper = hex_upper(&agent);
        prop_assert_eq!(decode_key_hex(&lower), Some(agent));
        prop_assert_eq!(decode_key_hex(&upper), Some(agent));
        prop_assert_eq!(decode_key_hex(&lower[..63]), None);

        let mut facts = AdmissionFacts {
            agent,
            keys: BTreeSet::from([alt_key]),
            roles: BTreeSet::new(),
            tags: BTreeSet::new(),
            members: BTreeSet::from([alt_key]),
            scopes: scopes_opt,
        };
        if has_role_a {
            facts.roles.insert("speaker".to_owned());
        }
        if has_tag_muted {
            facts.tags.insert(MUTED_TAG.to_owned());
        }

        // Key and Member atoms match case-insensitively.
        let key_expr = LockExpr::Key(upper);
        prop_assert_eq!(validate_lock(&key_expr), Ok(()));
        prop_assert!(evaluate(&key_expr, &facts, &NoLocks).admitted);

        let member_expr = LockExpr::Member(hex_lower(&alt_key));
        prop_assert_eq!(validate_lock(&member_expr), Ok(()));
        prop_assert!(evaluate(&member_expr, &facts, &NoLocks).admitted);

        // De Morgan's law over world-held atoms (Role and Tag).
        let a = LockExpr::Role("speaker".to_owned());
        let b = LockExpr::Tag(MUTED_TAG.to_owned());
        let lhs = LockExpr::Not(Box::new(LockExpr::AllOf(vec![a.clone(), b.clone()])));
        let rhs = LockExpr::AnyOf(vec![
            LockExpr::Not(Box::new(a)),
            LockExpr::Not(Box::new(b)),
        ]);
        prop_assert_eq!(validate_lock(&lhs), Ok(()));
        prop_assert_eq!(validate_lock(&rhs), Ok(()));
        prop_assert_eq!(
            evaluate(&lhs, &facts, &NoLocks).admitted,
            evaluate(&rhs, &facts, &NoLocks).admitted
        );

        // Scope atom fails closed when scopes is None.
        let scope_expr = LockExpr::Scope("chat".to_owned());
        prop_assert_eq!(validate_lock(&scope_expr), Ok(()));
        let expected_chat = scopes_opt.is_some_and(|s| s.contains(WorldScopes::CHAT));
        prop_assert_eq!(evaluate(&scope_expr, &facts, &NoLocks).admitted, expected_chat);

        // Negating Scope or Lock is always refused at validation time.
        let bad_not_scope = LockExpr::Not(Box::new(scope_expr));
        prop_assert_eq!(validate_lock(&bad_not_scope), Err(LockError::NegatedPresentedFact));
        let bad_not_lock = LockExpr::Not(Box::new(LockExpr::Lock(LockRef {
            domain: "room:stage".to_owned(),
            verb: Verb::Speak,
        })));
        prop_assert_eq!(validate_lock(&bad_not_lock), Err(LockError::NegatedPresentedFact));
    }

    #[test]
    fn prop_indirect_hop_boundary_parity(chain_hops in 0usize..=6) {
        // Build a chain of `chain_hops` indirect hops ending in Const(true).
        // `at` is domain-0; domain-i points to domain-(i+1) for i < chain_hops.
        let mut map: BTreeMap<LockRef, LockExpr> = BTreeMap::new();
        for i in 1..=chain_hops {
            let r = LockRef {
                domain: format!("room:{i}"),
                verb: Verb::Enter,
            };
            let expr = if i < chain_hops {
                LockExpr::Lock(LockRef {
                    domain: format!("room:{}", i + 1),
                    verb: Verb::Enter,
                })
            } else {
                LockExpr::Const(true)
            };
            map.insert(r, expr);
        }

        let at = LockRef {
            domain: "room:0".to_owned(),
            verb: Verb::Enter,
        };
        let root = if chain_hops == 0 {
            LockExpr::Const(true)
        } else {
            LockExpr::Lock(LockRef {
                domain: "room:1".to_owned(),
                verb: Verb::Enter,
            })
        };

        let val_res = validate_references(&at, &root, &map);
        let eval_res = evaluate(&root, &AdmissionFacts::default(), &map);
        if chain_hops <= MAX_INDIRECT_HOPS {
            prop_assert_eq!(val_res, Ok(()));
            prop_assert!(eval_res.admitted);
        } else {
            prop_assert_eq!(val_res, Err(LockError::TooManyHops));
            prop_assert!(!eval_res.admitted);
        }
    }
}

#[test]
fn admission_lock_bounds_cycles_and_tag_powers() {
    assert_eq!(power_to_change_tag(MUTED_TAG), WorldPowers::MUTE);
    assert_eq!(power_to_change_tag("vip"), WorldPowers::TAG);
    assert_eq!(WorldPowers::from_name("unknown"), None);

    for verb in Verb::ALL {
        assert_eq!(Verb::from_name(verb.name()), Some(verb));
        assert!(!verb.scope().is_empty());
    }
    for name in [
        "join",
        "chat",
        "input",
        "delegate",
        "history",
        "builder",
        "moderator",
    ] {
        assert!(scope_by_name(name).is_some());
    }
    assert!(scope_by_name("bogus").is_none());

    // Empty AllOf / AnyOf decision traces.
    let empty_all = evaluate(
        &LockExpr::AllOf(vec![]),
        &AdmissionFacts::default(),
        &NoLocks,
    );
    assert!(empty_all.admitted);
    assert_eq!(empty_all.deciding, None);
    let empty_any = evaluate(
        &LockExpr::AnyOf(vec![]),
        &AdmissionFacts::default(),
        &NoLocks,
    );
    assert!(!empty_any.admitted);
    assert_eq!(empty_any.deciding, None);

    // Depth and node-count validation boundaries.
    let mut deep = LockExpr::Const(true);
    for _ in 0..MAX_LOCK_DEPTH {
        deep = LockExpr::Not(Box::new(deep));
    }
    assert_eq!(deep.depth(), MAX_LOCK_DEPTH + 1);
    assert_eq!(validate_lock(&deep), Err(LockError::TooDeep));

    let wide = LockExpr::AllOf(vec![LockExpr::Const(true); MAX_LOCK_NODES]);
    assert_eq!(wide.node_count(), MAX_LOCK_NODES + 1);
    assert_eq!(validate_lock(&wide), Err(LockError::TooManyNodes));

    // Stored lock allows legacy whitespace while validate_lock refuses it.
    let legacy = LockExpr::Tag(" legacy ".to_owned());
    assert_eq!(validate_lock(&legacy), Err(LockError::BadName));
    assert_eq!(validate_stored_lock(&legacy), Ok(()));

    // Self-cycle rejected.
    let self_ref = LockRef {
        domain: "world".to_owned(),
        verb: Verb::Speak,
    };
    let res = validate_references(&self_ref, &LockExpr::Lock(self_ref.clone()), &NoLocks);
    assert_eq!(res, Err(LockError::Cycle(self_ref)));

    // Oversized authoring document rejected before TOML parse.
    let huge = "a".repeat(MAX_LOCK_DOC_BYTES + 1);
    assert_eq!(parse_lock_doc(&huge), Err(LockError::TooLarge));
}
