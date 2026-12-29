//! Spec-derived test table for `id_core::graph::record` (#20793, #20785).
//!
//! Covers schema constants, error class taxonomy, canonical payload round-trip
//! and reference ordering, malformed payload rejections, signing/opening,
//! wrong-domain and graph-mismatch rejections, and self-reference detection.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::{CborError, Value, encode_canonical};
use id_core::graph::record::{
    GRAPH_RECORD_DOMAIN, GraphRecord, MAX_TRIPLES, RECORD_ID_PROFILE, RecordError, SCHEMA_VERSION,
    open,
};
use id_core::graph::term::{ObjectRef, Term, Triple};
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{
    Body, Envelope, EnvelopeId, LogicalGraphId, PayloadId, SUITE_ED25519,
};

fn graph(seed: u8) -> LogicalGraphId {
    LogicalGraphId::new([seed; 32])
}

fn env_id(seed: u8) -> EnvelopeId {
    EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [seed; 32]))
}

fn content_id(seed: u8) -> ContentId {
    ContentId::new(HashProfile::RawBlake3_256, [seed; 32])
}

fn typed(tag: u64, text: &str) -> Term {
    Term::Typed {
        type_tag: tag,
        bytes: text.as_bytes().to_vec(),
    }
}

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

#[test]
fn record_constants_and_error_class_table() {
    assert_eq!(SCHEMA_VERSION, 1);
    assert_eq!(GRAPH_RECORD_DOMAIN, "id/graph-record");
    assert_eq!(RECORD_ID_PROFILE, HashProfile::RawBlake3_256);
    assert_eq!(MAX_TRIPLES, 4096);

    let cases: [(RecordError, &str); 6] = [
        (
            RecordError::Field {
                field: "v",
                problem: "is missing",
            },
            "malformed",
        ),
        (RecordError::WrongDomain("other".to_owned()), "malformed"),
        (RecordError::GraphMismatch, "malformed"),
        (RecordError::UnsupportedSchema(9), "unsupported"),
        (
            RecordError::TooManyTriples(MAX_TRIPLES + 1),
            "resource_limit",
        ),
        (RecordError::SelfReference, "self_reference"),
    ];
    for (err, expected) in cases {
        assert_eq!(err.class(), expected);
        assert!(!err.to_string().is_empty());
    }
}

#[test]
fn record_payload_round_trip_and_reference_order() {
    let g = graph(3);
    let src = env_id(10);
    let ref_content = content_id(20);
    let ref_env = env_id(30);
    let mut rec = GraphRecord::new(
        g,
        vec![Triple {
            subject: Term::Object(ObjectRef::Content(ref_content)),
            predicate: typed(2, "cites"),
            object: Term::Object(ObjectRef::Envelope(ref_env)),
        }],
    );
    rec.source_record = Some(src);

    let bytes = rec.payload_bytes().unwrap();
    let decoded = GraphRecord::from_payload(&bytes).unwrap();
    assert_eq!(decoded, rec);

    let refs: Vec<ObjectRef> = decoded.references().collect();
    assert_eq!(
        refs,
        vec![
            ObjectRef::Envelope(src),
            ObjectRef::Content(ref_content),
            ObjectRef::Envelope(ref_env),
        ]
    );
}

#[test]
fn record_payload_rejection_table() {
    let g_bytes = Value::Bytes(vec![1u8; 32]);

    let unknown_field = encode_canonical(&Value::Map(vec![
        (Value::Text("v".to_owned()), Value::UInt(1)),
        (Value::Text("extra".to_owned()), Value::UInt(0)),
        (Value::Text("graph".to_owned()), g_bytes.clone()),
        (Value::Text("triples".to_owned()), Value::Array(vec![])),
    ]))
    .unwrap();
    assert!(matches!(
        GraphRecord::from_payload(&unknown_field),
        Err(RecordError::Cbor(CborError::UnknownCriticalField { .. }))
    ));

    let bad_version = encode_canonical(&Value::Map(vec![
        (Value::Text("v".to_owned()), Value::UInt(2)),
        (Value::Text("graph".to_owned()), g_bytes.clone()),
        (Value::Text("triples".to_owned()), Value::Array(vec![])),
    ]))
    .unwrap();
    assert_eq!(
        GraphRecord::from_payload(&bad_version).unwrap_err(),
        RecordError::UnsupportedSchema(2)
    );

    let missing_v = encode_canonical(&Value::Map(vec![
        (Value::Text("graph".to_owned()), g_bytes.clone()),
        (Value::Text("triples".to_owned()), Value::Array(vec![])),
    ]))
    .unwrap();
    assert!(matches!(
        GraphRecord::from_payload(&missing_v),
        Err(RecordError::Field { field: "v", .. })
    ));

    let short_graph = encode_canonical(&Value::Map(vec![
        (Value::Text("v".to_owned()), Value::UInt(1)),
        (Value::Text("graph".to_owned()), Value::Bytes(vec![1u8; 31])),
        (Value::Text("triples".to_owned()), Value::Array(vec![])),
    ]))
    .unwrap();
    assert!(matches!(
        GraphRecord::from_payload(&short_graph),
        Err(RecordError::Field { field: "graph", .. })
    ));

    let missing_triples = encode_canonical(&Value::Map(vec![
        (Value::Text("v".to_owned()), Value::UInt(1)),
        (Value::Text("graph".to_owned()), g_bytes.clone()),
    ]))
    .unwrap();
    assert!(matches!(
        GraphRecord::from_payload(&missing_triples),
        Err(RecordError::Field {
            field: "triples",
            ..
        })
    ));

    let bad_source = encode_canonical(&Value::Map(vec![
        (Value::Text("v".to_owned()), Value::UInt(1)),
        (Value::Text("graph".to_owned()), g_bytes),
        (Value::Text("triples".to_owned()), Value::Array(vec![])),
        (
            Value::Text("source_record".to_owned()),
            typed(1, "not-an-envelope").to_value().unwrap(),
        ),
    ]))
    .unwrap();
    assert!(matches!(
        GraphRecord::from_payload(&bad_source),
        Err(RecordError::Field {
            field: "source_record",
            ..
        })
    ));
}

#[test]
fn record_sign_open_and_assertions_provenance() {
    let g = graph(5);
    let src = Some(env_id(55));
    let mut rec = GraphRecord::new(
        g,
        vec![
            Triple {
                subject: typed(1, "n1"),
                predicate: typed(2, "p1"),
                object: typed(1, "n2"),
            },
            Triple {
                subject: typed(1, "n2"),
                predicate: typed(2, "p2"),
                object: typed(1, "n3"),
            },
        ],
    );
    rec.source_record = src;

    let key = signing_key(7);
    let signed = rec.sign("ctx-1", "signer-1", &key).unwrap();
    let reopened = open(signed.envelope.clone(), &ProfileDispatch::default()).unwrap();
    assert_eq!(reopened.id, signed.id);
    assert_eq!(reopened.record, rec);

    let assertions: Vec<_> = reopened.assertions().collect();
    assert_eq!(assertions.len(), 2);
    assert_eq!(assertions[0].index, 0);
    assert_eq!(assertions[1].index, 1);
    assert_eq!(assertions[0].record, signed.id);
    assert_eq!(assertions[0].graph, g);
    assert_eq!(assertions[0].source_record, src);
}

#[test]
fn record_open_rejects_wrong_domain_and_graph_mismatch() {
    let g_payload = graph(11);
    let g_body = graph(22);
    let rec = GraphRecord::new(g_payload, vec![]);
    let payload = rec.payload_bytes().unwrap();
    let key = signing_key(9);

    let wrong_domain_body = Body {
        domain: "id/other-domain".to_owned(),
        context: "ctx".to_owned(),
        subject: None,
        graph: Some(g_payload),
        predecessor: None,
        signer_id: "s".to_owned(),
        key: key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id: PayloadId::of(RECORD_ID_PROFILE, &payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    let wrong_domain_env = Envelope::sign(wrong_domain_body, payload.clone(), &key).unwrap();
    assert_eq!(
        open(wrong_domain_env, &ProfileDispatch::default()).unwrap_err(),
        RecordError::WrongDomain("id/other-domain".to_owned())
    );

    let mismatch_body = Body {
        domain: GRAPH_RECORD_DOMAIN.to_owned(),
        context: "ctx".to_owned(),
        subject: None,
        graph: Some(g_body),
        predecessor: None,
        signer_id: "s".to_owned(),
        key: key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id: PayloadId::of(RECORD_ID_PROFILE, &payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    let mismatch_env = Envelope::sign(mismatch_body, payload, &key).unwrap();
    assert_eq!(
        open(mismatch_env, &ProfileDispatch::default()).unwrap_err(),
        RecordError::GraphMismatch
    );
}

#[test]
fn record_rejects_self_reference_to_own_envelope_or_payload() {
    let g = graph(4);
    let own_env = env_id(88);

    let mut env_self = GraphRecord::new(g, vec![]);
    env_self.source_record = Some(own_env);
    let env_payload = env_self.payload_bytes().unwrap();
    assert_eq!(
        env_self
            .check_not_self_referential(&own_env, &env_payload)
            .unwrap_err(),
        RecordError::SelfReference
    );

    let dummy_payload = b"payload-bytes-for-self-ref";
    let payload_cid = ContentId::of_bytes(RECORD_ID_PROFILE, dummy_payload).unwrap();
    let payload_self = GraphRecord::new(
        g,
        vec![Triple {
            subject: typed(1, "s"),
            predicate: typed(2, "p"),
            object: Term::Object(ObjectRef::Content(payload_cid)),
        }],
    );
    assert_eq!(
        payload_self
            .check_not_self_referential(&own_env, dummy_payload)
            .unwrap_err(),
        RecordError::SelfReference
    );
}
