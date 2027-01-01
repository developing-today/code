//! Section 5 (`Admission locks`) stored-lock compatibility, exact depth/node bounds,
//! deep negation rules, evaluation hop/missing-ref semantics, and TOML schema contract tests
//! binding `pkgs/id/crates/id-caps/WANTS_PROTOCOL.md` to `id_caps::admission_lock`.
//!
//! Covers Section 5 invariants not yet locked by `wants_protocol_section5_admission_locks_contract.rs`
//! or `wants_protocol_admission_lock_contract.rs`:
//! - `validate_stored_lock` vs `validate_lock` divergence on legacy whitespace/control names,
//!   while both enforce `1..=MAX_NAME_BYTES`, depth, nodes, keys, scopes, and `not` bans,
//! - exact `MAX_LOCK_DEPTH` (12 accepted, 13 rejected) and `MAX_LOCK_NODES` (128 accepted, 129 rejected),
//! - deeply nested `not` over `scope` and `lock` descendants (`lock.negated_presented_fact`),
//! - `evaluate` with `NoLocks` (missing ref -> false, `any-of` sibling passes), exact
//!   `MAX_INDIRECT_HOPS` (4 hops pass, 5th hop evaluates false and `any-of` sibling passes),
//!   `AdmissionFacts.scopes == None`, and case-insensitive `Key`/`Member` matching,
//! - `parse_lock_doc` TOML schema rejection (empty doc, unknown top-level table, multi-key
//!   expression) and deterministic `LockExpr::references()` collection across all 5 verbs.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::admission_lock::{
    AdmissionFacts, LockError, LockExpr, LockRef, MAX_INDIRECT_HOPS, MAX_LOCK_DEPTH,
    MAX_LOCK_NODES, MAX_NAME_BYTES, NoLocks, Verb, decode_key_hex, evaluate, parse_lock_doc,
    validate_lock, validate_stored_lock,
};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn make_lock_ref(domain: &str, verb: Verb) -> LockRef {
    LockRef {
        domain: String::from(domain),
        verb,
    }
}

#[test]
fn validate_stored_lock_allows_legacy_whitespace_and_controls_but_enforces_length_and_other_rules()
{
    let legacy_names = [
        " member",
        "member ",
        "mem\nber",
        "mem\tber",
        "mem\u{0000}ber",
    ];

    for name in legacy_names {
        for expr in [
            LockExpr::Role(String::from(name)),
            LockExpr::Tag(String::from(name)),
            LockExpr::Lock(make_lock_ref(name, Verb::Enter)),
        ] {
            let new_res = validate_lock(&expr);
            assert_eq!(new_res, Err(LockError::BadName));
            if let Err(err) = new_res {
                assert_eq!(err.code(), "lock.bad_name");
            }
            assert_eq!(
                validate_stored_lock(&expr),
                Ok(()),
                "stored lock must reopen legacy name {name:?}"
            );
        }
    }

    // Both validate_lock and validate_stored_lock enforce exact 1..=MAX_NAME_BYTES.
    let exact_max = "a".repeat(MAX_NAME_BYTES);
    let over_max = "a".repeat(MAX_NAME_BYTES + 1);
    assert_eq!(validate_lock(&LockExpr::Role(exact_max.clone())), Ok(()));
    assert_eq!(validate_stored_lock(&LockExpr::Role(exact_max)), Ok(()));

    for bad in ["", over_max.as_str()] {
        for expr in [
            LockExpr::Role(String::from(bad)),
            LockExpr::Tag(String::from(bad)),
            LockExpr::Lock(make_lock_ref(bad, Verb::Speak)),
        ] {
            assert_eq!(validate_lock(&expr), Err(LockError::BadName));
            assert_eq!(validate_stored_lock(&expr), Err(LockError::BadName));
        }
    }

    // validate_stored_lock still enforces bad_key, unknown_scope, and negated_presented_fact.
    assert_eq!(
        validate_stored_lock(&LockExpr::Key(String::from("short"))).map_err(|e| e.code()),
        Err("lock.bad_key")
    );
    assert_eq!(
        validate_stored_lock(&LockExpr::Scope(String::from("admin"))).map_err(|e| e.code()),
        Err("lock.unknown_scope")
    );
    assert_eq!(
        validate_stored_lock(&LockExpr::Not(Box::new(LockExpr::Scope(String::from(
            "join"
        )))))
        .map_err(|e| e.code()),
        Err("lock.negated_presented_fact")
    );
}

#[test]
fn exact_max_lock_depth_and_max_lock_nodes_boundaries_are_enforced() {
    assert_eq!(MAX_LOCK_DEPTH, 12);
    assert_eq!(MAX_LOCK_NODES, 128);

    // Atom has depth 1 and node_count 1.
    let atom = LockExpr::Const(true);
    assert_eq!(atom.depth(), 1);
    assert_eq!(atom.node_count(), 1);

    // Wrap atom in (MAX_LOCK_DEPTH - 1) Not nodes -> exact depth MAX_LOCK_DEPTH (12).
    let mut exact_depth = LockExpr::Const(true);
    for _ in 1..MAX_LOCK_DEPTH {
        exact_depth = LockExpr::Not(Box::new(exact_depth));
    }
    assert_eq!(exact_depth.depth(), MAX_LOCK_DEPTH);
    assert_eq!(exact_depth.node_count(), MAX_LOCK_DEPTH);
    assert_eq!(validate_lock(&exact_depth), Ok(()));
    assert_eq!(validate_stored_lock(&exact_depth), Ok(()));

    // One more Not wrapper -> depth MAX_LOCK_DEPTH + 1 (13) -> lock.too_deep.
    let over_depth = LockExpr::Not(Box::new(exact_depth));
    assert_eq!(over_depth.depth(), MAX_LOCK_DEPTH + 1);
    assert_eq!(validate_lock(&over_depth), Err(LockError::TooDeep));
    assert_eq!(validate_stored_lock(&over_depth), Err(LockError::TooDeep));
    assert_eq!(LockError::TooDeep.code(), "lock.too_deep");

    // AllOf with (MAX_LOCK_NODES - 1) Const children -> exact node_count MAX_LOCK_NODES (128).
    let exact_nodes = LockExpr::AllOf(vec![LockExpr::Const(true); MAX_LOCK_NODES - 1]);
    assert_eq!(exact_nodes.depth(), 2);
    assert_eq!(exact_nodes.node_count(), MAX_LOCK_NODES);
    assert_eq!(validate_lock(&exact_nodes), Ok(()));
    assert_eq!(validate_stored_lock(&exact_nodes), Ok(()));

    // One more child -> node_count MAX_LOCK_NODES + 1 (129) -> lock.too_many_nodes.
    let over_nodes = LockExpr::AllOf(vec![LockExpr::Const(true); MAX_LOCK_NODES]);
    assert_eq!(over_nodes.node_count(), MAX_LOCK_NODES + 1);
    assert_eq!(validate_lock(&over_nodes), Err(LockError::TooManyNodes));
    assert_eq!(
        validate_stored_lock(&over_nodes),
        Err(LockError::TooManyNodes)
    );
    assert_eq!(LockError::TooManyNodes.code(), "lock.too_many_nodes");
}

#[test]
fn deep_negation_of_scope_or_lock_descendant_is_rejected() {
    let forbidden = [
        LockExpr::Not(Box::new(LockExpr::AnyOf(vec![
            LockExpr::Const(true),
            LockExpr::Scope(String::from("chat")),
        ]))),
        LockExpr::Not(Box::new(LockExpr::AllOf(vec![
            LockExpr::Role(String::from("member")),
            LockExpr::Lock(make_lock_ref("plaza", Verb::Enter)),
        ]))),
        LockExpr::Not(Box::new(LockExpr::Not(Box::new(LockExpr::Scope(
            String::from("join"),
        ))))),
        LockExpr::Not(Box::new(LockExpr::Not(Box::new(LockExpr::Lock(
            make_lock_ref("room", Verb::Speak),
        ))))),
    ];

    for expr in forbidden {
        let res = validate_lock(&expr);
        assert_eq!(res, Err(LockError::NegatedPresentedFact));
        if let Err(err) = res {
            assert_eq!(err.code(), "lock.negated_presented_fact");
        }
    }

    // Negating world-held atoms (Role, Tag, Key, Member, Const) is allowed.
    let hex_key = "ab".repeat(32);
    let allowed = LockExpr::Not(Box::new(LockExpr::AnyOf(vec![
        LockExpr::Role(String::from("banned")),
        LockExpr::Tag(String::from("muted")),
        LockExpr::Key(hex_key.clone()),
        LockExpr::Member(hex_key),
        LockExpr::Const(false),
    ])));
    assert_eq!(validate_lock(&allowed), Ok(()));
}

#[test]
fn evaluate_enforces_missing_ref_hop_limit_scopes_none_and_case_insensitive_keys() {
    assert_eq!(MAX_INDIRECT_HOPS, 4);

    let agent_key = [0xab; 32];
    let alt_key = [0xcd; 32];
    let writer_set = [0xef; 32];
    let agent_upper = "AB".repeat(32);
    let alt_mixed = "Cd".repeat(32);
    let member_upper = "EF".repeat(32);

    assert_eq!(decode_key_hex(&agent_upper), Some(agent_key));
    assert_eq!(decode_key_hex(&alt_mixed), Some(alt_key));
    assert_eq!(decode_key_hex(&"ab".repeat(31)), None);
    assert_eq!(decode_key_hex(&format!("{}a", "ab".repeat(32))), None);
    assert_eq!(decode_key_hex(&"zz".repeat(32)), None);

    let mut facts = AdmissionFacts {
        agent: agent_key,
        keys: [alt_key].into_iter().collect(),
        roles: [String::from("member")].into_iter().collect(),
        tags: BTreeSet::new(),
        members: [writer_set].into_iter().collect(),
        scopes: None,
    };

    // Missing reference with NoLocks evaluates false, but an any-of sibling can still pass.
    let missing_ref = LockExpr::Lock(make_lock_ref("ghost", Verb::Enter));
    let miss_dec = evaluate(&missing_ref, &facts, &NoLocks);
    assert!(!miss_dec.admitted);
    assert_eq!(miss_dec.deciding, Some(missing_ref.clone()));

    let fallback_any = LockExpr::AnyOf(vec![missing_ref, LockExpr::Const(true)]);
    let fallback_dec = evaluate(&fallback_any, &facts, &NoLocks);
    assert!(fallback_dec.admitted);
    assert_eq!(fallback_dec.deciding, Some(LockExpr::Const(true)));

    // Scope atom fails when facts.scopes is None and passes when the matching scope is present.
    let scope_join = LockExpr::Scope(String::from("join"));
    assert!(!evaluate(&scope_join, &facts, &NoLocks).admitted);
    facts.scopes = Some(WorldScopes::JOIN);
    assert!(evaluate(&scope_join, &facts, &NoLocks).admitted);

    // Key matches agent or account keys case-insensitively; Member matches writer sets.
    assert!(evaluate(&LockExpr::Key(agent_upper), &facts, &NoLocks).admitted);
    assert!(evaluate(&LockExpr::Key(alt_mixed), &facts, &NoLocks).admitted);
    assert!(evaluate(&LockExpr::Member(member_upper), &facts, &NoLocks).admitted);
    assert!(!evaluate(&LockExpr::Role(String::from("unknown")), &facts, &NoLocks).admitted);
    assert!(!evaluate(&LockExpr::Tag(String::from("unknown")), &facts, &NoLocks).admitted);

    // Exact MAX_INDIRECT_HOPS (4) passes; 5th hop evaluates false, and any-of sibling passes.
    let mut resolver: BTreeMap<LockRef, LockExpr> = BTreeMap::new();
    resolver.insert(
        make_lock_ref("d1", Verb::Enter),
        LockExpr::Lock(make_lock_ref("d2", Verb::Enter)),
    );
    resolver.insert(
        make_lock_ref("d2", Verb::Enter),
        LockExpr::Lock(make_lock_ref("d3", Verb::Enter)),
    );
    resolver.insert(
        make_lock_ref("d3", Verb::Enter),
        LockExpr::Lock(make_lock_ref("d4", Verb::Enter)),
    );
    resolver.insert(make_lock_ref("d4", Verb::Enter), LockExpr::Const(true));

    let four_hops = LockExpr::Lock(make_lock_ref("d1", Verb::Enter));
    let four_dec = evaluate(&four_hops, &facts, &resolver);
    assert!(four_dec.admitted, "4 indirect hops must pass");
    assert_eq!(four_dec.deciding, Some(LockExpr::Const(true)));

    // Extending d4 -> d5 -> Const(true) makes it 5 hops -> blocked at MAX_INDIRECT_HOPS.
    resolver.insert(
        make_lock_ref("d4", Verb::Enter),
        LockExpr::Lock(make_lock_ref("d5", Verb::Enter)),
    );
    resolver.insert(make_lock_ref("d5", Verb::Enter), LockExpr::Const(true));
    let five_dec = evaluate(&four_hops, &facts, &resolver);
    assert!(!five_dec.admitted, "5th indirect hop must evaluate false");

    let five_with_sibling =
        LockExpr::AnyOf(vec![four_hops, LockExpr::Role(String::from("member"))]);
    let sibling_dec = evaluate(&five_with_sibling, &facts, &resolver);
    assert!(
        sibling_dec.admitted,
        "any-of sibling must still pass after hop-limit branch evaluates false"
    );
    assert_eq!(
        sibling_dec.deciding,
        Some(LockExpr::Role(String::from("member")))
    );
}

#[test]
fn parse_lock_doc_schema_rejection_all_five_verbs_and_references_ordering() {
    // Missing [lock] table, unknown top-level table, and multi-key expression fail with lock.parse.
    for bad_toml in [
        "",
        "[other]\nfoo = 1\n",
        "[lock.enter]\nrole = \"member\"\ntag = \"vip\"\n",
        "[lock.enter]\nconst = true\n\n[extra]\na = 1\n",
    ] {
        let res = parse_lock_doc(bad_toml);
        assert!(
            matches!(res, Err(LockError::Parse(_))),
            "expected LockError::Parse for {bad_toml:?}, got {res:?}"
        );
        if let Err(err) = res {
            assert_eq!(err.code(), "lock.parse");
        }
    }

    // All 5 verbs in one document with duplicate and out-of-order indirect references.
    let all_five = r#"
[lock.enter]
any-of = [
  { lock = { domain = "z_room", verb = "speak" } },
  { lock = { domain = "a_room", verb = "enter" } },
  { lock = { domain = "z_room", verb = "speak" } },
]

[lock.use]
scope = "input"

[lock.speak]
all-of = [{ role = "member" }, { not = { tag = "muted" } }]

[lock.build]
scope = "builder"

[lock.delegate]
const = false
"#;
    let parsed = parse_lock_doc(all_five);
    assert!(parsed.is_ok(), "all-five-verbs TOML must parse");
    if let Ok(locks) = parsed {
        assert_eq!(locks.len(), Verb::ALL.len());
        for verb in Verb::ALL {
            assert!(locks.contains_key(&verb), "missing verb {verb:?}");
        }
        if let Some(enter_lock) = locks.get(&Verb::Enter) {
            let refs: Vec<LockRef> = enter_lock.references().into_iter().collect();
            assert_eq!(
                refs,
                vec![
                    make_lock_ref("a_room", Verb::Enter),
                    make_lock_ref("z_room", Verb::Speak),
                ]
            );
        }
    }
}

proptest! {
    #[test]
    fn prop_empty_all_of_passes_empty_any_of_fails_and_not_inverts(
        has_role in any::<bool>(),
        has_tag in any::<bool>(),
    ) {
        let mut facts = AdmissionFacts::default();
        if has_role {
            facts.roles.insert(String::from("member"));
        }
        if has_tag {
            facts.tags.insert(String::from("muted"));
        }

        prop_assert!(evaluate(&LockExpr::AllOf(vec![]), &facts, &NoLocks).admitted);
        prop_assert!(!evaluate(&LockExpr::AnyOf(vec![]), &facts, &NoLocks).admitted);

        let expr = LockExpr::AllOf(vec![
            LockExpr::Role(String::from("member")),
            LockExpr::Not(Box::new(LockExpr::Tag(String::from("muted")))),
        ]);
        let dec = evaluate(&expr, &facts, &NoLocks);
        prop_assert_eq!(dec.admitted, has_role && !has_tag);
    }
}
