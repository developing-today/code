//! Defensive offline-replay and adversarial boundary tests for
//! [`id_core::graph::record`].
//!
//! Covers canonical signing and opening, wrong-domain and body-vs-payload
//! graph-mismatch rejection, signature and payload tampering detection,
//! strict CBOR schema/critical-field/triple-limit enforcement, and
//! self-referential envelope/payload rejection (Refs #10196).

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::{CborError, Value, encode_canonical};
use id_core::graph::record::{
    GRAPH_RECORD_DOMAIN, GraphRecord, MAX_TRIPLES, RECORD_ID_PROFILE, RecordError, SCHEMA_VERSION,
    open,
};
use id_core::graph::term::{ObjectRef, Term, Triple};
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::ContentId;
use id_core::signed_envelope::{Body, Envelope, LogicalGraphId, PayloadId, SUITE_ED25519};

const GRAPH_A: [u8; 32] = [0x11; 32];
const GRAPH_B: [u8; 32] = [0x22; 32];

fn sample_triple(tag: u8) -> Triple {
    Triple::new(
        Term::typed(1, format!("urn:audit:subj:{tag}").into_bytes()),
        Term::typed(2, b"urn:audit:pred".to_vec()),
        Term::typed(3, format!("val-{tag}").into_bytes()),
    )
}

#[test]
fn signed_record_opens_cleanly_and_assertions_preserve_signed_order_and_provenance()
-> Result<(), String> {
    let key = SigningKey::from_bytes(&[0x07; 32]);
    let record = GraphRecord::new(
        LogicalGraphId::new(GRAPH_A),
        vec![sample_triple(1), sample_triple(2)],
    );
    let signed = record
        .sign("ns/audit", "auditor", &key)
        .map_err(|err| format!("sign failed: {err}"))?;

    let dispatch = ProfileDispatch::default();
    let opened =
        open(signed.envelope.clone(), &dispatch).map_err(|err| format!("open failed: {err}"))?;
    assert_eq!(opened.id, signed.id);
    assert_eq!(opened.record, record);

    let assertions: Vec<_> = opened.assertions().collect();
    assert_eq!(assertions.len(), 2);
    assert_eq!(assertions[0].index, 0);
    assert_eq!(assertions[0].record, opened.id);
    assert_eq!(assertions[0].graph, LogicalGraphId::new(GRAPH_A));
    assert_eq!(assertions[0].source_record, None);
    assert_eq!(assertions[1].index, 1);
    Ok(())
}

#[test]
fn wrong_domain_and_graph_mismatch_are_rejected_at_open() -> Result<(), String> {
    let key = SigningKey::from_bytes(&[0x08; 32]);
    let record = GraphRecord::new(LogicalGraphId::new(GRAPH_A), vec![sample_triple(1)]);
    let payload = record
        .payload_bytes()
        .map_err(|err| format!("payload_bytes failed: {err}"))?;
    let payload_id = PayloadId::of(RECORD_ID_PROFILE, &payload)
        .map_err(|err| format!("payload_id failed: {err}"))?;
    let dispatch = ProfileDispatch::default();

    // 1. Envelope signed for a different domain is rejected as WrongDomain.
    let wrong_domain_body = Body {
        domain: "id/other-domain".to_owned(),
        context: "ns/audit".to_owned(),
        subject: None,
        graph: Some(LogicalGraphId::new(GRAPH_A)),
        predecessor: None,
        signer_id: "auditor".to_owned(),
        key: key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id,
        payload_length: payload.len() as u64,
    };
    let wrong_domain_env = Envelope::sign(wrong_domain_body, payload.clone(), &key)
        .map_err(|err| format!("Envelope::sign failed: {err}"))?;
    let err = open(wrong_domain_env, &dispatch);
    assert!(matches!(err, Err(RecordError::WrongDomain(ref d)) if d == "id/other-domain"));

    // 2. Envelope body commits GRAPH_B while payload commits GRAPH_A -> GraphMismatch.
    let mismatched_graph_body = Body {
        domain: GRAPH_RECORD_DOMAIN.to_owned(),
        context: "ns/audit".to_owned(),
        subject: None,
        graph: Some(LogicalGraphId::new(GRAPH_B)),
        predecessor: None,
        signer_id: "auditor".to_owned(),
        key: key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id,
        payload_length: payload.len() as u64,
    };
    let mismatched_graph_env = Envelope::sign(mismatched_graph_body, payload, &key)
        .map_err(|err| format!("Envelope::sign failed: {err}"))?;
    assert_eq!(
        open(mismatched_graph_env, &dispatch),
        Err(RecordError::GraphMismatch)
    );
    Ok(())
}

#[test]
fn tampered_signature_or_payload_bytes_are_rejected_at_open() -> Result<(), String> {
    let key = SigningKey::from_bytes(&[0x09; 32]);
    let record = GraphRecord::new(LogicalGraphId::new(GRAPH_A), vec![sample_triple(1)]);
    let signed = record
        .sign("ns/audit", "auditor", &key)
        .map_err(|err| format!("sign failed: {err}"))?;
    let dispatch = ProfileDispatch::default();

    let mut bad_sig = signed.envelope.clone();
    bad_sig.signature[0] ^= 0xFF;
    assert!(matches!(
        open(bad_sig, &dispatch),
        Err(RecordError::Envelope(_))
    ));

    let mut bad_payload = signed.envelope;
    if let Some(first) = bad_payload.payload.first_mut() {
        *first ^= 0xFF;
    }
    assert!(matches!(
        open(bad_payload, &dispatch),
        Err(RecordError::Envelope(_))
    ));
    Ok(())
}

#[test]
fn from_payload_rejects_unknown_critical_field_unsupported_schema_and_over_limit_triples()
-> Result<(), String> {
    // 1. Unknown critical field rejected.
    let unknown_field_val = Value::Map(vec![
        (Value::Text("v".to_owned()), Value::UInt(SCHEMA_VERSION)),
        (
            Value::Text("graph".to_owned()),
            Value::Bytes(GRAPH_A.to_vec()),
        ),
        (Value::Text("triples".to_owned()), Value::Array(Vec::new())),
        (Value::Text("smuggled".to_owned()), Value::UInt(1)),
    ]);
    let unknown_bytes = encode_canonical(&unknown_field_val)
        .map_err(|err| format!("encode unknown failed: {err}"))?;
    assert!(matches!(
        GraphRecord::from_payload(&unknown_bytes),
        Err(RecordError::Cbor(CborError::UnknownCriticalField { ref field })) if field == "smuggled"
    ));

    // 2. Unsupported schema version rejected with class "unsupported".
    let future_schema_val = Value::Map(vec![
        (Value::Text("v".to_owned()), Value::UInt(SCHEMA_VERSION + 1)),
        (
            Value::Text("graph".to_owned()),
            Value::Bytes(GRAPH_A.to_vec()),
        ),
        (Value::Text("triples".to_owned()), Value::Array(Vec::new())),
    ]);
    let future_bytes = encode_canonical(&future_schema_val)
        .map_err(|err| format!("encode future failed: {err}"))?;
    let schema_err = GraphRecord::from_payload(&future_bytes);
    assert_eq!(
        schema_err,
        Err(RecordError::UnsupportedSchema(SCHEMA_VERSION + 1))
    );
    if let Err(err) = schema_err {
        assert_eq!(err.class(), "unsupported");
    }

    // 3. Over-limit triple count rejected before decoding with class "resource_limit".
    let oversized = GraphRecord::new(
        LogicalGraphId::new(GRAPH_A),
        vec![sample_triple(0); MAX_TRIPLES + 1],
    );
    let over_err = oversized.to_value();
    assert_eq!(over_err, Err(RecordError::TooManyTriples(MAX_TRIPLES + 1)));
    if let Err(err) = over_err {
        assert_eq!(err.class(), "resource_limit");
    }
    Ok(())
}

#[test]
fn self_referential_source_record_and_payload_reference_are_rejected() -> Result<(), String> {
    let key = SigningKey::from_bytes(&[0x0A; 32]);
    let base = GraphRecord::new(LogicalGraphId::new(GRAPH_A), vec![sample_triple(1)]);
    let opened = base
        .sign("ns/audit", "auditor", &key)
        .map_err(|err| format!("sign failed: {err}"))?;

    // 1. source_record naming the record's own EnvelopeId is SelfReference.
    let mut self_source = base.clone();
    self_source.source_record = Some(opened.id);
    let err = self_source.check_not_self_referential(&opened.id, &opened.envelope.payload);
    assert_eq!(err, Err(RecordError::SelfReference));
    if let Err(e) = err {
        assert_eq!(e.class(), "self_reference");
    }

    // 2. Triple referencing the record's own payload ContentId is SelfReference.
    let own_payload_id = ContentId::of_bytes(RECORD_ID_PROFILE, &opened.envelope.payload)
        .map_err(|e| format!("ContentId failed: {e}"))?;
    let self_payload_ref = GraphRecord::new(
        LogicalGraphId::new(GRAPH_A),
        vec![Triple::new(
            Term::typed(1, b"urn:audit:subj".to_vec()),
            Term::typed(2, b"urn:audit:cites".to_vec()),
            Term::Object(ObjectRef::Content(own_payload_id)),
        )],
    );
    assert_eq!(
        self_payload_ref.check_not_self_referential(&opened.id, &opened.envelope.payload),
        Err(RecordError::SelfReference)
    );
    Ok(())
}
