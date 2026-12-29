//! Defensive offline-replay integration tests for `id_core::graph::term`.
//!
//! Verifies strict canonical-CBOR bijectivity and fail-closed rejection across
//! unknown kinds/profiles, wrong digest lengths, `MAX_TERM_BYTES` bounds,
//! non-canonical CBOR and trailing bytes, Content vs. Envelope vs. Typed
//! domain separation, and positional triple validation.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::graph::term::{
    KIND_CONTENT, KIND_ENVELOPE, KIND_TYPED, MAX_TERM_BYTES, ObjectRef, Term, TermError, Triple,
};
use id_core::id_shape::{ContentId, DIGEST_BYTES, HashProfile};
use id_core::signed_envelope::EnvelopeId;

#[test]
fn offline_replay_term_rejects_unknown_kind_unknown_profile_and_wrong_digest_lengths() {
    let unknown_kind = Value::Array(vec![
        Value::UInt(3),
        Value::UInt(0),
        Value::Bytes(vec![0xAA]),
    ]);
    let err_kind = Term::from_value(&unknown_kind).expect_err("kind 3 must be rejected");
    assert_eq!(err_kind, TermError::UnknownKind(3));
    assert_eq!(err_kind.class(), "unsupported");

    for ref_kind in [KIND_CONTENT, KIND_ENVELOPE] {
        let unknown_profile = Value::Array(vec![
            Value::UInt(ref_kind),
            Value::Text("sha1-legacy".to_owned()),
            Value::Bytes(vec![0x11; DIGEST_BYTES]),
        ]);
        let err_prof =
            Term::from_value(&unknown_profile).expect_err("unknown hash profile must be rejected");
        assert_eq!(
            err_prof,
            TermError::UnknownProfile("sha1-legacy".to_owned())
        );
        assert_eq!(err_prof.class(), "unsupported");

        for bad_len in [DIGEST_BYTES - 1, DIGEST_BYTES + 1] {
            let bad_digest = Value::Array(vec![
                Value::UInt(ref_kind),
                Value::Text(HashProfile::RawBlake3_256.token().to_owned()),
                Value::Bytes(vec![0x22; bad_len]),
            ]);
            let err_len =
                Term::from_value(&bad_digest).expect_err("non-32-byte digest must be rejected");
            assert!(matches!(err_len, TermError::Malformed { .. }));
            assert_eq!(err_len.class(), "malformed");
        }
    }

    let non_text_profile = Value::Array(vec![
        Value::UInt(KIND_CONTENT),
        Value::UInt(1),
        Value::Bytes(vec![0x33; DIGEST_BYTES]),
    ]);
    assert!(matches!(
        Term::from_value(&non_text_profile),
        Err(TermError::Malformed { .. })
    ));

    let non_bytes_digest = Value::Array(vec![
        Value::UInt(KIND_ENVELOPE),
        Value::Text(HashProfile::RawBlake3_256.token().to_owned()),
        Value::Text("not-raw-bytes".to_owned()),
    ]);
    assert!(matches!(
        Term::from_value(&non_bytes_digest),
        Err(TermError::Malformed { .. })
    ));
}

#[test]
fn offline_replay_term_enforces_max_term_bytes_and_opaque_tag_preservation() {
    let at_limit = Term::typed(u64::MAX - 17, vec![0xAB; MAX_TERM_BYTES]);
    let encoded = at_limit
        .to_bytes()
        .expect("MAX_TERM_BYTES exact boundary should encode");
    let decoded = Term::from_bytes(&encoded).expect("MAX_TERM_BYTES boundary should decode");
    assert_eq!(decoded, at_limit);
    assert!(decoded.object_ref().is_none());

    let over_limit = Term::typed(42, vec![0xCD; MAX_TERM_BYTES + 1]);
    let err_encode = over_limit
        .to_bytes()
        .expect_err("bytes over MAX_TERM_BYTES must fail on encode");
    assert_eq!(
        err_encode,
        TermError::TooLarge {
            len: MAX_TERM_BYTES + 1
        }
    );
    assert_eq!(err_encode.class(), "resource_limit");

    let over_value = Value::Array(vec![
        Value::UInt(KIND_TYPED),
        Value::UInt(42),
        Value::Bytes(vec![0xCD; MAX_TERM_BYTES + 1]),
    ]);
    let err_decode =
        Term::from_value(&over_value).expect_err("bytes over MAX_TERM_BYTES must fail on decode");
    assert_eq!(
        err_decode,
        TermError::TooLarge {
            len: MAX_TERM_BYTES + 1
        }
    );
    assert_eq!(err_decode.class(), "resource_limit");

    // Unknown application type_tag and non-UTF-8 / IRI-like bytes stay opaque.
    let raw_bytes = b"https://example.invalid/\xFF\x00raw".to_vec();
    let opaque = Term::typed(999_999, raw_bytes.clone());
    let round_tripped = Term::from_bytes(&opaque.to_bytes().expect("opaque term should encode"))
        .expect("opaque term should decode");
    assert_eq!(
        round_tripped,
        Term::Typed {
            type_tag: 999_999,
            bytes: raw_bytes,
        }
    );
}

#[test]
fn offline_replay_term_and_triple_reject_non_canonical_cbor_and_trailing_bytes() {
    let term = Term::typed(7, b"canonical-payload".to_vec());
    let mut term_with_trailing = term.to_bytes().expect("term should encode");
    term_with_trailing.push(0x00);
    let err_trailing = Term::from_bytes(&term_with_trailing)
        .expect_err("trailing byte after canonical term must fail");
    assert!(matches!(err_trailing, TermError::Cbor(_)));
    assert_eq!(err_trailing.class(), "malformed");

    // Non-canonical CBOR encoding of [0, 1, h'aa']: uint 0 encoded as 2-byte 0x18 0x00.
    let non_canonical_zero: &[u8] = &[0x83, 0x18, 0x00, 0x01, 0x41, 0xAA];
    let err_non_canon = Term::from_bytes(non_canonical_zero)
        .expect_err("non-minimal uint encoding must be rejected");
    assert!(matches!(err_non_canon, TermError::Cbor(_)));
    assert_eq!(err_non_canon.class(), "malformed");

    // Wrong arity (2 items and 4 items) and non-array root values must fail as Malformed.
    let two_items = Value::Array(vec![Value::UInt(KIND_TYPED), Value::UInt(1)]);
    assert!(matches!(
        Term::from_value(&two_items),
        Err(TermError::Malformed { .. })
    ));
    let four_items = Value::Array(vec![
        Value::UInt(KIND_TYPED),
        Value::UInt(1),
        Value::Bytes(vec![0x01]),
        Value::UInt(0),
    ]);
    assert!(matches!(
        Term::from_value(&four_items),
        Err(TermError::Malformed { .. })
    ));
    assert!(matches!(
        Term::from_value(&Value::UInt(0)),
        Err(TermError::Malformed { .. })
    ));

    // Trailing byte on a Triple must also fail closed.
    let triple = Triple::new(term.clone(), term.clone(), term);
    let mut triple_with_trailing = triple.to_bytes().expect("triple should encode");
    triple_with_trailing.push(0x00);
    assert!(matches!(
        Triple::from_bytes(&triple_with_trailing),
        Err(TermError::Cbor(_))
    ));
}

#[test]
fn offline_replay_object_refs_stay_distinct_across_content_envelope_and_typed_bytes() {
    let digest = [0x5Au8; DIGEST_BYTES];
    let content_id = ContentId::new(HashProfile::RawBlake3_256, digest);
    let envelope_id = EnvelopeId::from_content_id(content_id);

    let content_term = Term::Object(ObjectRef::Content(content_id));
    let envelope_term = Term::Object(ObjectRef::Envelope(envelope_id));
    let typed_term = Term::typed(KIND_CONTENT, digest.to_vec());

    assert_ne!(content_term, envelope_term);
    assert_ne!(content_term, typed_term);
    assert_ne!(envelope_term, typed_term);

    let content_bytes = content_term.to_bytes().expect("content term should encode");
    let envelope_bytes = envelope_term
        .to_bytes()
        .expect("envelope term should encode");
    let typed_bytes = typed_term.to_bytes().expect("typed term should encode");

    assert_ne!(content_bytes, envelope_bytes);
    assert_ne!(content_bytes, typed_bytes);
    assert_ne!(envelope_bytes, typed_bytes);

    assert_eq!(
        Term::from_bytes(&content_bytes)
            .expect("content term should decode")
            .object_ref(),
        Some(&ObjectRef::Content(content_id))
    );
    assert_eq!(
        Term::from_bytes(&envelope_bytes)
            .expect("envelope term should decode")
            .object_ref(),
        Some(&ObjectRef::Envelope(envelope_id))
    );
    assert_eq!(
        Term::from_bytes(&typed_bytes)
            .expect("typed term should decode")
            .object_ref(),
        None
    );
}

#[test]
fn offline_replay_triple_round_trip_and_positional_rejection() {
    let subj_cid = ContentId::new(HashProfile::RawBlake3_256, [0x10u8; DIGEST_BYTES]);
    let obj_cid = ContentId::new(HashProfile::RawBlake3_256, [0x20u8; DIGEST_BYTES]);

    let subject = Term::Object(ObjectRef::Envelope(EnvelopeId::from_content_id(subj_cid)));
    let predicate = Term::typed(100, b"rel/depends-on".to_vec());
    let object = Term::Object(ObjectRef::Content(obj_cid));

    let triple = Triple::new(subject.clone(), predicate.clone(), object.clone());
    assert_eq!(triple.terms(), [&subject, &predicate, &object]);

    let encoded = triple.to_bytes().expect("valid triple should encode");
    let decoded = Triple::from_bytes(&encoded).expect("valid triple should decode");
    assert_eq!(decoded, triple);

    // Corrupting the predicate position inside a 3-term CBOR array must fail with UnknownKind.
    let bad_predicate_triple = Value::Array(vec![
        subject.to_value().expect("subject value"),
        Value::Array(vec![Value::UInt(9), Value::UInt(0), Value::Bytes(vec![])]),
        object.to_value().expect("object value"),
    ]);
    let bad_pred_bytes =
        encode_canonical(&bad_predicate_triple).expect("outer CBOR array should encode");
    assert_eq!(
        Triple::from_bytes(&bad_pred_bytes),
        Err(TermError::UnknownKind(9))
    );

    // Corrupting the object position with oversized bytes must fail with TooLarge.
    let bad_object_triple = Value::Array(vec![
        subject.to_value().expect("subject value"),
        predicate.to_value().expect("predicate value"),
        Value::Array(vec![
            Value::UInt(KIND_TYPED),
            Value::UInt(1),
            Value::Bytes(vec![0xEF; MAX_TERM_BYTES + 1]),
        ]),
    ]);
    assert_eq!(
        Triple::from_value(&bad_object_triple),
        Err(TermError::TooLarge {
            len: MAX_TERM_BYTES + 1
        })
    );

    // A 2-term triple array must fail as Malformed.
    let short_triple = Value::Array(vec![
        subject.to_value().expect("subject value"),
        predicate.to_value().expect("predicate value"),
    ]);
    assert!(matches!(
        Triple::from_value(&short_triple),
        Err(TermError::Malformed { .. })
    ));
}
