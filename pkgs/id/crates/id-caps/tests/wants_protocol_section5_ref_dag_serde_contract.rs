//! Contract tests pinning `WANTS_PROTOCOL.md` Section 5 (`## 5. Admission locks`)
//! diamond DAG reference validation and evaluation (`MAX_INDIRECT_HOPS = 4`),
//! in-place lock replacement cycle breaking, `decode_key_hex` edge cases,
//! `LockExpr` kebab-case JSON round-trips for all 10 Section 5.1 keys, and
//! exhaustive 5-verb scope/name bijectivity.

use std::collections::BTreeMap;

use id_caps::admission_lock::{
    AdmissionFacts, LockError, LockExpr, LockRef, MAX_INDIRECT_HOPS, Verb, decode_key_hex,
    evaluate, validate_references,
};
use id_caps::world_scopes::WorldScopes;

fn lock_ref(domain: &str, verb: Verb) -> LockRef {
    LockRef {
        domain: domain.to_owned(),
        verb,
    }
}

#[test]
fn section_5_2_diamond_dag_passes_validate_references_and_enforces_exact_hop_limit() {
    assert_eq!(MAX_INDIRECT_HOPS, 4);

    // Build a 4-hop diamond DAG:
    //   world:enter -> AllOf([parcel:left:enter, parcel:right:enter]) (hop 1)
    //   parcel:left:enter  -> room:mid:enter                          (hop 2)
    //   parcel:right:enter -> room:mid:enter                          (hop 2)
    //   room:mid:enter     -> room:inner:enter                        (hop 3)
    //   room:inner:enter   -> room:leaf:enter                         (hop 4)
    //   room:leaf:enter    -> Const(true)
    let mut resolver: BTreeMap<LockRef, LockExpr> = BTreeMap::new();
    resolver.insert(
        lock_ref("parcel:left", Verb::Enter),
        LockExpr::Lock(lock_ref("room:mid", Verb::Enter)),
    );
    resolver.insert(
        lock_ref("parcel:right", Verb::Enter),
        LockExpr::Lock(lock_ref("room:mid", Verb::Enter)),
    );
    resolver.insert(
        lock_ref("room:mid", Verb::Enter),
        LockExpr::Lock(lock_ref("room:inner", Verb::Enter)),
    );
    resolver.insert(
        lock_ref("room:inner", Verb::Enter),
        LockExpr::Lock(lock_ref("room:leaf", Verb::Enter)),
    );
    resolver.insert(lock_ref("room:leaf", Verb::Enter), LockExpr::Const(true));

    let root_ref = lock_ref("world", Verb::Enter);
    let root_expr = LockExpr::AllOf(vec![
        LockExpr::Lock(lock_ref("parcel:left", Verb::Enter)),
        LockExpr::Lock(lock_ref("parcel:right", Verb::Enter)),
    ]);

    // Shared diamond target `room:mid` is not a cycle, and 4 hops is legal.
    assert_eq!(
        validate_references(&root_ref, &root_expr, &resolver),
        Ok(())
    );
    let decision = evaluate(&root_expr, &AdmissionFacts::default(), &resolver);
    assert!(decision.admitted);

    // Extending the leaf by 1 more hop (hop 5) exceeds MAX_INDIRECT_HOPS.
    resolver.insert(
        lock_ref("room:leaf", Verb::Enter),
        LockExpr::Lock(lock_ref("room:too_far", Verb::Enter)),
    );
    let err = validate_references(&root_ref, &root_expr, &resolver);
    assert_eq!(err, Err(LockError::TooManyHops));
    assert_eq!(LockError::TooManyHops.code(), "lock.too_many_hops");
}

#[test]
fn section_5_2_in_place_replacement_breaks_cycle_and_self_ref_fails_with_lock_cycle() {
    let a = lock_ref("room:a", Verb::Speak);
    let b = lock_ref("room:b", Verb::Speak);

    // Direct self-reference always fails with lock.cycle naming itself.
    let self_ref_expr = LockExpr::Lock(a.clone());
    let empty: BTreeMap<LockRef, LockExpr> = BTreeMap::new();
    assert_eq!(
        validate_references(&a, &self_ref_expr, &empty),
        Err(LockError::Cycle(a.clone()))
    );
    assert_eq!(LockError::Cycle(a.clone()).code(), "lock.cycle");

    // Resolver currently has a -> b and b -> a.
    // Saving a -> b sees the cycle back to a.
    let mut resolver: BTreeMap<LockRef, LockExpr> = BTreeMap::new();
    resolver.insert(a.clone(), LockExpr::Lock(b.clone()));
    resolver.insert(b.clone(), LockExpr::Lock(a.clone()));
    assert_eq!(
        validate_references(&a, &LockExpr::Lock(b.clone()), &resolver),
        Err(LockError::Cycle(a.clone()))
    );

    // Saving a replacement for `b` that drops its reference to `a` (e.g. Const(true))
    // must succeed: validate_references evaluates the new candidate for `b`, not the
    // stale entry stored in `resolver`.
    assert_eq!(
        validate_references(&b, &LockExpr::Const(true), &resolver),
        Ok(())
    );
}

#[test]
fn section_5_1_decode_key_hex_is_case_insensitive_and_rejects_malformed_inputs() {
    let lower = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let upper = "0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF";
    let mixed = "0123456789aBcDeF0123456789AbCdEf0123456789aBcDeF0123456789AbCdEf";

    let expected = [
        0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef, 0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd,
        0xef, 0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef, 0x01, 0x23, 0x45, 0x67, 0x89, 0xab,
        0xcd, 0xef,
    ];
    assert_eq!(decode_key_hex(lower), Some(expected));
    assert_eq!(decode_key_hex(upper), Some(expected));
    assert_eq!(decode_key_hex(mixed), Some(expected));

    // Wrong length (63 and 65), 0x prefix, non-hex char, and surrounding whitespace fail.
    assert_eq!(decode_key_hex(&lower[..63]), None);
    assert_eq!(decode_key_hex(&format!("{lower}0")), None);
    assert_eq!(decode_key_hex(&format!("0x{}", &lower[..62])), None);
    assert_eq!(decode_key_hex(&format!("{}g", &lower[..63])), None);
    assert_eq!(decode_key_hex(&format!(" {lower}")), None);
    assert_eq!(decode_key_hex(&format!("{lower} ")), None);
}

#[test]
fn section_5_1_lock_expr_kebab_case_json_round_trips_for_all_ten_keys() -> Result<(), String> {
    let hex = "aa".repeat(32);
    let cases = [
        (LockExpr::AllOf(vec![]), r#"{"all-of":[]}"#.to_owned()),
        (LockExpr::AnyOf(vec![]), r#"{"any-of":[]}"#.to_owned()),
        (
            LockExpr::Not(Box::new(LockExpr::Tag("muted".to_owned()))),
            r#"{"not":{"tag":"muted"}}"#.to_owned(),
        ),
        (LockExpr::Key(hex.clone()), format!(r#"{{"key":"{hex}"}}"#)),
        (
            LockExpr::Member(hex.clone()),
            format!(r#"{{"member":"{hex}"}}"#),
        ),
        (
            LockExpr::Role("member".to_owned()),
            r#"{"role":"member"}"#.to_owned(),
        ),
        (
            LockExpr::Tag("vip".to_owned()),
            r#"{"tag":"vip"}"#.to_owned(),
        ),
        (
            LockExpr::Scope("chat".to_owned()),
            r#"{"scope":"chat"}"#.to_owned(),
        ),
        (
            LockExpr::Lock(lock_ref("room:stage", Verb::Speak)),
            r#"{"lock":{"domain":"room:stage","verb":"speak"}}"#.to_owned(),
        ),
        (LockExpr::Const(true), r#"{"const":true}"#.to_owned()),
    ];

    for (expr, expected_json) in cases {
        let encoded = serde_json::to_string(&expr).map_err(|err| err.to_string())?;
        assert_eq!(encoded, expected_json);
        let decoded: LockExpr = serde_json::from_str(&encoded).map_err(|err| err.to_string())?;
        assert_eq!(decoded, expr);
    }

    Ok(())
}

#[test]
fn section_5_verb_table_is_exhaustive_and_bijective_with_world_scopes() {
    let expected = [
        (Verb::Enter, "enter", WorldScopes::JOIN),
        (Verb::Use, "use", WorldScopes::INPUT),
        (Verb::Speak, "speak", WorldScopes::CHAT),
        (Verb::Build, "build", WorldScopes::BUILDER),
        (Verb::Delegate, "delegate", WorldScopes::DELEGATE),
    ];

    assert_eq!(Verb::ALL.len(), expected.len());
    for (verb, name, scope) in expected {
        assert!(Verb::ALL.contains(&verb));
        assert_eq!(verb.name(), name);
        assert_eq!(Verb::from_name(name), Some(verb));
        assert_eq!(verb.scope(), scope);
    }

    for invalid in ["Enter", "SPEAK", " speak", "use ", "admin", ""] {
        assert_eq!(Verb::from_name(invalid), None);
    }
}
