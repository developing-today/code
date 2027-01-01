//! Contract tests pinning `WANTS_PROTOCOL.md` Section 5 (lines 378-455):
//! `parse_lock_doc` TOML authoring and canonical kebab-case JSON expression
//! wire shape, `decode_key_hex` 64-hex case-insensitive validation (including
//! `0x`-prefix and length rejections), `LockExpr` depth/node_count/references
//! invariants, `admission_lock` vs `cap_expr` structural threshold separation,
//! and all 11 stable `LockError::code()` refusal strings.

use std::collections::BTreeSet;

use id_caps::admission_lock::{
    LockError, LockExpr, LockRef, MAX_INDIRECT_HOPS, MAX_LOCK_DEPTH, MAX_LOCK_DOC_BYTES,
    MAX_LOCK_NODES, MAX_NAME_BYTES, Verb, decode_key_hex, parse_lock_doc,
};
use id_caps::cap_expr::{
    CAP_EXPR_SCHEMA_VERSION, MAX_EXPR_DEPTH, MAX_EXPR_NODES, MAX_OPTIONAL_CLAUSES,
};

#[test]
fn section5_1_parse_lock_doc_and_json_wire_encoding_match_spec_example() {
    let toml_input = r#"
[lock.speak]
all-of = [{ role = "member" }, { not = { tag = "muted" } }]
"#;
    let parsed = parse_lock_doc(toml_input);
    let Ok(domain_locks) = parsed else {
        assert!(parsed.is_ok());
        return;
    };

    let expected = LockExpr::AllOf(vec![
        LockExpr::Role("member".to_owned()),
        LockExpr::Not(Box::new(LockExpr::Tag("muted".to_owned()))),
    ]);
    assert_eq!(domain_locks.get(&Verb::Speak), Some(&expected));
    assert_eq!(domain_locks.len(), 1);

    let encoded = serde_json::to_string(&expected);
    assert_eq!(
        encoded.ok().as_deref(),
        Some(r#"{"all-of":[{"role":"member"},{"not":{"tag":"muted"}}]}"#)
    );

    let round_trip: Result<LockExpr, _> =
        serde_json::from_str(r#"{"all-of":[{"role":"member"},{"not":{"tag":"muted"}}]}"#);
    assert_eq!(round_trip.ok(), Some(expected));

    // Unknown top-level TOML tables are rejected with lock.parse.
    let bad_doc = parse_lock_doc("[unknown]\nfoo = 1\n");
    assert_eq!(
        bad_doc.as_ref().err().map(LockError::code),
        Some("lock.parse")
    );

    // LockRef rejects unknown fields on JSON deserialization (#[serde(deny_unknown_fields)]).
    let bad_ref: Result<LockRef, _> =
        serde_json::from_str(r#"{"domain":"room:stage","verb":"speak","extra":true}"#);
    assert!(bad_ref.is_err());
}

#[test]
fn section5_1_decode_key_hex_requires_exact_64_case_insensitive_hex_chars() {
    let lower = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let upper = "0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF";
    let mixed = "0123456789AbCdEf0123456789aBcDeF0123456789ABCDEF0123456789abcdef";

    let decoded_lower = decode_key_hex(lower);
    assert!(decoded_lower.is_some());
    assert_eq!(decode_key_hex(upper), decoded_lower);
    assert_eq!(decode_key_hex(mixed), decoded_lower);

    // Rejects 0x prefix, wrong lengths, surrounding whitespace, and non-hex chars.
    assert_eq!(decode_key_hex(&format!("0x{lower}")), None);
    assert_eq!(decode_key_hex(&format!("0x{}", &lower[..62])), None);
    assert_eq!(decode_key_hex(&lower[..63]), None);
    assert_eq!(decode_key_hex(&format!("{lower}0")), None);
    assert_eq!(decode_key_hex(&format!(" {lower}")), None);
    assert_eq!(decode_key_hex(&format!("{lower} ")), None);
    assert_eq!(
        decode_key_hex("zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz"),
        None
    );
}

#[test]
fn section5_1_lock_expr_depth_node_count_and_references_invariants() {
    // Atom depth is 1; empty AllOf/AnyOf depth is 1 and node_count is 1.
    assert_eq!(LockExpr::Const(true).depth(), 1);
    assert_eq!(LockExpr::Const(true).node_count(), 1);
    assert_eq!(LockExpr::AllOf(Vec::new()).depth(), 1);
    assert_eq!(LockExpr::AllOf(Vec::new()).node_count(), 1);
    assert_eq!(LockExpr::AnyOf(Vec::new()).depth(), 1);
    assert_eq!(LockExpr::AnyOf(Vec::new()).node_count(), 1);

    let ref_a = LockRef {
        domain: "parcel:alpha".to_owned(),
        verb: Verb::Enter,
    };
    let ref_b = LockRef {
        domain: "room:stage".to_owned(),
        verb: Verb::Speak,
    };
    let expr = LockExpr::AllOf(vec![
        LockExpr::Lock(ref_b.clone()),
        LockExpr::AnyOf(vec![
            LockExpr::Lock(ref_a.clone()),
            LockExpr::Lock(ref_b.clone()),
            LockExpr::Not(Box::new(LockExpr::Tag("muted".to_owned()))),
        ]),
    ]);

    assert_eq!(expr.depth(), 4);
    assert_eq!(expr.node_count(), 7);

    let mut expected_refs = BTreeSet::new();
    expected_refs.insert(ref_a);
    expected_refs.insert(ref_b);
    assert_eq!(expr.references(), expected_refs);
}

#[test]
fn section5_1_structural_thresholds_and_cap_expr_separation() {
    assert_eq!(MAX_LOCK_DEPTH, 12);
    assert_eq!(MAX_LOCK_NODES, 128);
    assert_eq!(MAX_INDIRECT_HOPS, 4);
    assert_eq!(MAX_NAME_BYTES, 64);
    assert_eq!(MAX_LOCK_DOC_BYTES, 16_384);

    assert_eq!(CAP_EXPR_SCHEMA_VERSION, 1);
    assert_eq!(MAX_EXPR_DEPTH, 16);
    assert_eq!(MAX_EXPR_NODES, 256);
    assert_eq!(MAX_OPTIONAL_CLAUSES, 64);

    // Documented separation: cap_expr uses wider structural bounds than admission_lock.
    assert!(MAX_EXPR_DEPTH > MAX_LOCK_DEPTH);
    assert!(MAX_EXPR_NODES > MAX_LOCK_NODES);
}

#[test]
fn section5_2_all_eleven_stable_lock_error_codes() {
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
        (LockError::BadKey("short".to_owned()), "lock.bad_key"),
        (
            LockError::UnknownScope("admin".to_owned()),
            "lock.unknown_scope",
        ),
        (
            LockError::NegatedPresentedFact,
            "lock.negated_presented_fact",
        ),
        (
            LockError::Cycle(LockRef {
                domain: "world".to_owned(),
                verb: Verb::Enter,
            }),
            "lock.cycle",
        ),
        (LockError::TooManyHops, "lock.too_many_hops"),
    ];

    assert_eq!(cases.len(), 11);
    for (err, expected_code) in cases {
        assert_eq!(err.code(), expected_code);
    }
}
