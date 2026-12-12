//! Malformed-input corpus: trailing garbage bytes, non-map wrappers,
//! non-text map keys, unknown critical fields, missing required fields, and
//! wrong field types at envelope and body levels.
//!
//! Workstream: #20789 (Epic #20785; Refs #10192).
//! Contract:
//! - `pkgs/id/crates/id-core/src/admission_gate.rs:18-23, 507`
//! - `pkgs/id/crates/id-core/src/signed_envelope.rs:30-35, 332-382, 407-478, 595-609`
//! - `pkgs/id/crates/id-core/src/canonical_cbor.rs:365-372`

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionRejection, GatePolicy, ScopeBindingAuthorizer,
    StaticSignerDirectory,
};
use id_core::canonical_cbor::{CborError, Value, encode_canonical};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, EnvelopeError, PayloadId, SUITE_ED25519};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const DOMAIN: &str = "id/atlas";
const TENANT: &str = "tenant-a";

fn build_gate(signer: &str, key: &SigningKey) -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register(signer, key.verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    )
}

fn ctx(principal: &str) -> AdmissionContext {
    AdmissionContext::new(principal, TENANT, "admission:write").unwrap()
}

fn valid_envelope(key: &SigningKey) -> Envelope {
    let payload = b"structure-corpus".to_vec();
    let body = Body {
        domain: DOMAIN.to_string(),
        context: TENANT.to_string(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: "alice".to_string(),
        key: key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_string(),
        payload_id: PayloadId::of(RAW, &payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    Envelope::sign(body, payload, key).unwrap()
}

fn base_body_map(key: &SigningKey, payload: &[u8]) -> Vec<(Value, Value)> {
    let pid = PayloadId::of(RAW, payload).unwrap();
    vec![
        (Value::Text("v".into()), Value::UInt(1)),
        (Value::Text("domain".into()), Value::Text(DOMAIN.into())),
        (Value::Text("context".into()), Value::Text(TENANT.into())),
        (Value::Text("signer_id".into()), Value::Text("alice".into())),
        (
            Value::Text("key".into()),
            Value::Bytes(key.verifying_key().to_bytes().to_vec()),
        ),
        (
            Value::Text("suite".into()),
            Value::Text(SUITE_ED25519.into()),
        ),
        (
            Value::Text("payload_id".into()),
            Value::Map(vec![
                (
                    Value::Text("digest".into()),
                    Value::Bytes(pid.content_id().digest().to_vec()),
                ),
                (
                    Value::Text("profile".into()),
                    Value::Text(pid.content_id().profile().token().into()),
                ),
            ]),
        ),
        (
            Value::Text("payload_length".into()),
            Value::UInt(payload.len() as u64),
        ),
    ]
}

#[test]
fn corpus_trailing_garbage_after_valid_envelope_rejects_with_trailing_bytes() {
    let alice = SigningKey::from_bytes(&[41; 32]);
    let gate = build_gate("alice", &alice);
    let wire = valid_envelope(&alice).canonical_bytes().unwrap();

    let suffixes: [(&str, &[u8]); 5] = [
        ("single_zero_byte", &[0x00]),
        ("single_0xff_byte", &[0xff]),
        ("second_empty_map", &[0xa0]),
        ("ascii_garbage", b"trailing-garbage"),
        ("concatenated_duplicate_envelope", &wire),
    ];

    for (id, suffix) in suffixes {
        let mut mutated = wire.clone();
        mutated.extend_from_slice(suffix);
        let err = gate.admit_canonical(&mutated, &ctx("alice")).expect_err(id);
        assert_eq!(err.class(), "malformed", "{id} (canonical_cbor.rs:368-370)");
        assert_eq!(
            err,
            AdmissionRejection::Malformed(EnvelopeError::Cbor(CborError::TrailingBytes)),
            "{id} expected TrailingBytes"
        );
    }
}

#[test]
fn corpus_non_map_wrappers_and_non_text_keys_reject_with_field_error() {
    let alice = SigningKey::from_bytes(&[42; 32]);
    let gate = build_gate("alice", &alice);

    let top_level_values: [(&str, Value); 7] = [
        ("top_level_null", Value::Null),
        ("top_level_bool", Value::Bool(true)),
        ("top_level_uint", Value::UInt(1)),
        ("top_level_bytes", Value::Bytes(vec![1, 2, 3])),
        ("top_level_text", Value::Text("envelope".into())),
        ("top_level_array", Value::Array(vec![Value::UInt(1)])),
        (
            "top_level_integer_map_key",
            Value::Map(vec![(Value::UInt(0), Value::Text("body".into()))]),
        ),
    ];

    for (id, val) in top_level_values {
        let wire = encode_canonical(&val).unwrap();
        let err = gate.admit_canonical(&wire, &ctx("alice")).expect_err(id);
        assert_eq!(
            err.class(),
            "malformed",
            "{id} (signed_envelope.rs:412-424)"
        );
        assert!(
            matches!(
                err,
                AdmissionRejection::Malformed(EnvelopeError::Field {
                    field: "envelope",
                    ..
                })
            ),
            "{id} expected Malformed(Field {{ field: \"envelope\" }}), got {err:?}"
        );
    }
}

#[test]
fn corpus_unknown_critical_fields_reject_at_envelope_body_and_content_id() {
    let alice = SigningKey::from_bytes(&[43; 32]);
    let gate = build_gate("alice", &alice);
    let payload = b"unknown-crit".to_vec();
    let sig = vec![0u8; 64];

    // 1. Unknown critical field at envelope level.
    let env_unknown = encode_canonical(&Value::Map(vec![
        (
            Value::Text("body".into()),
            Value::Map(base_body_map(&alice, &payload)),
        ),
        (Value::Text("payload".into()), Value::Bytes(payload.clone())),
        (Value::Text("signature".into()), Value::Bytes(sig.clone())),
        (Value::Text("extra_envelope_key".into()), Value::Bool(true)),
    ]))
    .unwrap();

    // 2. Unknown critical field at body level.
    let mut body_with_extra = base_body_map(&alice, &payload);
    body_with_extra.push((Value::Text("extra_body_key".into()), Value::UInt(99)));
    let body_unknown = encode_canonical(&Value::Map(vec![
        (Value::Text("body".into()), Value::Map(body_with_extra)),
        (Value::Text("payload".into()), Value::Bytes(payload.clone())),
        (Value::Text("signature".into()), Value::Bytes(sig.clone())),
    ]))
    .unwrap();

    // 3. Unknown critical field inside payload_id ContentId map.
    let mut body_pid_extra = base_body_map(&alice, &payload);
    for (k, v) in &mut body_pid_extra {
        if matches!(k, Value::Text(s) if s == "payload_id") {
            if let Value::Map(pid_entries) = v {
                pid_entries.push((Value::Text("extra_pid_key".into()), Value::UInt(1)));
            }
        }
    }
    let pid_unknown = encode_canonical(&Value::Map(vec![
        (Value::Text("body".into()), Value::Map(body_pid_extra)),
        (Value::Text("payload".into()), Value::Bytes(payload)),
        (Value::Text("signature".into()), Value::Bytes(sig)),
    ]))
    .unwrap();

    for (id, wire, field_name) in [
        (
            "envelope_unknown_critical",
            env_unknown,
            "extra_envelope_key",
        ),
        ("body_unknown_critical", body_unknown, "extra_body_key"),
        ("payload_id_unknown_critical", pid_unknown, "extra_pid_key"),
    ] {
        let err = gate.admit_canonical(&wire, &ctx("alice")).expect_err(id);
        assert_eq!(
            err.class(),
            "malformed",
            "{id} (signed_envelope.rs:425-430)"
        );
        assert_eq!(
            err,
            AdmissionRejection::Malformed(EnvelopeError::Cbor(CborError::UnknownCriticalField {
                field: field_name.to_string(),
            })),
            "{id}"
        );
    }
}

#[test]
fn corpus_missing_required_fields_at_envelope_and_body_reject_at_stage_1() {
    let alice = SigningKey::from_bytes(&[44; 32]);
    let gate = build_gate("alice", &alice);
    let payload = b"missing-field".to_vec();
    let sig = vec![0u8; 64];

    // Missing each top-level envelope field.
    for omit in ["body", "payload", "signature"] {
        let mut env_entries = vec![
            (
                Value::Text("body".into()),
                Value::Map(base_body_map(&alice, &payload)),
            ),
            (Value::Text("payload".into()), Value::Bytes(payload.clone())),
            (Value::Text("signature".into()), Value::Bytes(sig.clone())),
        ];
        env_entries.retain(|(k, _)| !matches!(k, Value::Text(s) if s == omit));
        let wire = encode_canonical(&Value::Map(env_entries)).unwrap();
        let err = gate.admit_canonical(&wire, &ctx("alice")).expect_err(omit);
        assert_eq!(err.class(), "malformed", "missing envelope.{omit}");
        assert!(
            matches!(
                err,
                AdmissionRejection::Malformed(EnvelopeError::Field {
                    field,
                    problem: "is missing"
                }) if field == omit
            ),
            "missing envelope.{omit} got {err:?}"
        );
    }

    // Missing each required body field.
    for omit in [
        "v",
        "domain",
        "context",
        "signer_id",
        "key",
        "suite",
        "payload_id",
        "payload_length",
    ] {
        let mut body_entries = base_body_map(&alice, &payload);
        body_entries.retain(|(k, _)| !matches!(k, Value::Text(s) if s == omit));
        let wire = encode_canonical(&Value::Map(vec![
            (Value::Text("body".into()), Value::Map(body_entries)),
            (Value::Text("payload".into()), Value::Bytes(payload.clone())),
            (Value::Text("signature".into()), Value::Bytes(sig.clone())),
        ]))
        .unwrap();
        let err = gate.admit_canonical(&wire, &ctx("alice")).expect_err(omit);
        assert_eq!(err.class(), "malformed", "missing body.{omit}");
        assert!(
            matches!(
                err,
                AdmissionRejection::Malformed(EnvelopeError::Field {
                    field,
                    problem: "is missing"
                }) if field == omit
            ),
            "missing body.{omit} got {err:?}"
        );
    }
}
