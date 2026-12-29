//! Spec-derived test table for `id_core::graph::term` (#20793, #20785).
//!
//! Covers wire kind tags, byte ceiling, error classes, canonical CBOR round-trip
//! of typed/content/envelope terms and triples, exact byte preservation without
//! normalization, and fail-closed rejections of malformed or oversized inputs.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::graph::term::{
    KIND_CONTENT, KIND_ENVELOPE, KIND_TYPED, MAX_TERM_BYTES, ObjectRef, Term, TermError, Triple,
};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::EnvelopeId;

fn content_id(seed: u8) -> ContentId {
    ContentId::new(HashProfile::RawBlake3_256, [seed; 32])
}

fn env_id(seed: u8) -> EnvelopeId {
    EnvelopeId::from_content_id(content_id(seed))
}

#[test]
fn term_constants_and_error_class_table() {
    assert_eq!(KIND_TYPED, 0);
    assert_eq!(KIND_CONTENT, 1);
    assert_eq!(KIND_ENVELOPE, 2);
    assert_eq!(MAX_TERM_BYTES, 64 * 1024);

    let cases: [(TermError, &str); 4] = [
        (
            TermError::Malformed {
                what: "term",
                problem: "must be an array",
            },
            "malformed",
        ),
        (TermError::UnknownKind(9), "unsupported"),
        (TermError::UnknownProfile("bad".to_owned()), "unsupported"),
        (
            TermError::TooLarge {
                len: MAX_TERM_BYTES + 1,
            },
            "resource_limit",
        ),
    ];
    for (err, expected) in cases {
        assert_eq!(err.class(), expected);
        assert!(!err.to_string().is_empty());
    }
}

#[test]
fn term_round_trip_and_object_ref_table() {
    let cid = content_id(1);
    let eid = env_id(2);
    let cases: [(Term, Option<ObjectRef>); 4] = [
        (Term::typed(1, b"https://Example.COM/Path".to_vec()), None),
        (Term::typed(999_999, vec![0x00, 0xff, 0x10]), None),
        (
            Term::Object(ObjectRef::Content(cid)),
            Some(ObjectRef::Content(cid)),
        ),
        (
            Term::Object(ObjectRef::Envelope(eid)),
            Some(ObjectRef::Envelope(eid)),
        ),
    ];

    for (term, expected_ref) in cases {
        assert_eq!(term.object_ref(), expected_ref.as_ref());
        let bytes = term.to_bytes().unwrap();
        let decoded = Term::from_bytes(&bytes).unwrap();
        assert_eq!(decoded, term);
    }
}

#[test]
fn term_rejection_table() {
    let over = Term::typed(1, vec![0x42; MAX_TERM_BYTES + 1]);
    assert_eq!(
        over.to_bytes().unwrap_err(),
        TermError::TooLarge {
            len: MAX_TERM_BYTES + 1,
        }
    );

    let unknown_kind = encode_canonical(&Value::Array(vec![
        Value::UInt(99),
        Value::UInt(0),
        Value::Bytes(vec![]),
    ]))
    .unwrap();
    assert_eq!(
        Term::from_bytes(&unknown_kind).unwrap_err(),
        TermError::UnknownKind(99)
    );

    let unknown_profile = encode_canonical(&Value::Array(vec![
        Value::UInt(KIND_CONTENT),
        Value::Text("no-such-profile".to_owned()),
        Value::Bytes(vec![1u8; 32]),
    ]))
    .unwrap();
    assert_eq!(
        Term::from_bytes(&unknown_profile).unwrap_err(),
        TermError::UnknownProfile("no-such-profile".to_owned())
    );

    let short_digest = encode_canonical(&Value::Array(vec![
        Value::UInt(KIND_ENVELOPE),
        Value::Text(HashProfile::RawBlake3_256.token().to_owned()),
        Value::Bytes(vec![1u8; 31]),
    ]))
    .unwrap();
    assert!(matches!(
        Term::from_bytes(&short_digest),
        Err(TermError::Malformed { .. })
    ));

    let wrong_arity =
        encode_canonical(&Value::Array(vec![Value::UInt(0), Value::UInt(1)])).unwrap();
    assert!(matches!(
        Term::from_bytes(&wrong_arity),
        Err(TermError::Malformed { .. })
    ));

    let not_array = encode_canonical(&Value::UInt(7)).unwrap();
    assert!(matches!(
        Term::from_bytes(&not_array),
        Err(TermError::Malformed { .. })
    ));
}

#[test]
fn triple_round_trip_terms_order_and_malformed_rejection() {
    let s = Term::Object(ObjectRef::Envelope(env_id(10)));
    let p = Term::typed(1, b"id/succeeds".to_vec());
    let o = Term::Object(ObjectRef::Content(content_id(20)));
    let triple = Triple::new(s.clone(), p.clone(), o.clone());

    assert_eq!(triple.terms(), [&s, &p, &o]);
    let bytes = triple.to_bytes().unwrap();
    assert_eq!(Triple::from_bytes(&bytes).unwrap(), triple);

    let bad_triple = encode_canonical(&Value::Array(vec![
        s.to_value().unwrap(),
        p.to_value().unwrap(),
    ]))
    .unwrap();
    assert!(matches!(
        Triple::from_bytes(&bad_triple),
        Err(TermError::Malformed { what: "triple", .. })
    ));
}
