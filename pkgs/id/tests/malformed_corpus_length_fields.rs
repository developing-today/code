//! Malformed-input corpus: oversized length fields, fixed-byte length errors,
//! label bounds, and payload-length mismatches.
//!
//! Workstream: #20789 (Epic #20785; Refs #10192).
//! Contract:
//! - `pkgs/id/crates/id-core/src/admission_gate.rs:18-28, 358, 507, 548-550`
//! - `pkgs/id/crates/id-core/src/signed_envelope.rs:64, 385-399, 480-496, 602-607, 687-701`
//! - `pkgs/id/crates/id-core/src/canonical_cbor.rs:292-326`

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::{Signer as _, SigningKey};
use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionRejection, GatePolicy, ScopeBindingAuthorizer,
    StaticSignerDirectory,
};
use id_core::canonical_cbor::{CborError, Value, encode_canonical};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{
    Body, Envelope, EnvelopeError, MAX_LABEL_BYTES, PayloadId, SUITE_ED25519, signature_preimage,
};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const DOMAIN: &str = "id/atlas";
const TENANT: &str = "tenant-a";

struct LengthCase {
    id: &'static str,
    wire: Vec<u8>,
    expected_class: &'static str,
    contract_ref: &'static str,
}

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

fn base_body_entries(key: &SigningKey, payload: &[u8]) -> Vec<(Value, Value)> {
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

fn replace_entry(entries: &mut Vec<(Value, Value)>, name: &str, new_val: Value) {
    for (k, v) in entries.iter_mut() {
        if matches!(k, Value::Text(s) if s == name) {
            *v = new_val;
            return;
        }
    }
    entries.push((Value::Text(name.into()), new_val));
}

fn wrap_envelope_wire(body_val: Value, payload: Vec<u8>, sig: Vec<u8>) -> Vec<u8> {
    encode_canonical(&Value::Map(vec![
        (Value::Text("body".into()), body_val),
        (Value::Text("payload".into()), Value::Bytes(payload)),
        (Value::Text("signature".into()), Value::Bytes(sig)),
    ]))
    .unwrap()
}

#[test]
fn corpus_oversized_cbor_declared_lengths_reject_without_oom() {
    let alice = SigningKey::from_bytes(&[21; 32]);
    let gate = build_gate("alice", &alice);

    // Raw CBOR headers claiming huge lengths with almost no trailing bytes.
    let cases = [
        LengthCase {
            id: "cbor_map_declared_u32_max",
            wire: vec![0xba, 0xff, 0xff, 0xff, 0xff],
            expected_class: "malformed",
            contract_ref: "canonical_cbor.rs:320-326; admission_gate.rs:507",
        },
        LengthCase {
            id: "cbor_map_declared_u64_max",
            wire: vec![0xbb, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff],
            expected_class: "malformed",
            contract_ref: "canonical_cbor.rs:320-326; admission_gate.rs:507",
        },
        LengthCase {
            id: "cbor_array_declared_u32_max",
            wire: vec![0x9a, 0xff, 0xff, 0xff, 0xff],
            expected_class: "malformed",
            contract_ref: "canonical_cbor.rs:305-312; admission_gate.rs:507",
        },
        LengthCase {
            id: "cbor_bytes_declared_1_mib_with_4_bytes",
            wire: vec![0x5a, 0x00, 0x10, 0x00, 0x00, 0xde, 0xad, 0xbe, 0xef],
            expected_class: "malformed",
            contract_ref: "canonical_cbor.rs:292-295; admission_gate.rs:507",
        },
        LengthCase {
            id: "cbor_text_declared_65536_with_3_bytes",
            wire: vec![0x7a, 0x00, 0x01, 0x00, 0x00, b'a', b'b', b'c'],
            expected_class: "malformed",
            contract_ref: "canonical_cbor.rs:297-300; admission_gate.rs:507",
        },
    ];

    for case in &cases {
        let err = gate
            .admit_canonical(&case.wire, &ctx("alice"))
            .expect_err(case.id);
        assert_eq!(
            err.class(),
            case.expected_class,
            "{} ({})",
            case.id,
            case.contract_ref
        );
        assert!(
            matches!(
                err,
                AdmissionRejection::Malformed(EnvelopeError::Cbor(CborError::UnexpectedEof))
            ),
            "{} expected UnexpectedEof, got {err:?}",
            case.id
        );
    }
}

#[test]
fn corpus_label_and_fixed_field_length_bounds_reject_at_stage_1() {
    let alice = SigningKey::from_bytes(&[22; 32]);
    let gate = build_gate("alice", &alice);
    let payload = b"len-bounds".to_vec();
    let dummy_sig = vec![0u8; 64];

    let mut cases: Vec<LengthCase> = Vec::new();

    // Label bounds: empty and MAX_LABEL_BYTES + 1 for domain and context.
    for (field, label) in [
        ("domain", String::new()),
        ("domain", "a".repeat(MAX_LABEL_BYTES + 1)),
        ("domain", "d".repeat(512)),
        ("context", String::new()),
        ("context", "c".repeat(MAX_LABEL_BYTES + 1)),
    ] {
        let mut entries = base_body_entries(&alice, &payload);
        replace_entry(&mut entries, field, Value::Text(label));
        cases.push(LengthCase {
            id: if field == "domain" {
                "domain_label_bound"
            } else {
                "context_label_bound"
            },
            wire: wrap_envelope_wire(Value::Map(entries), payload.clone(), dummy_sig.clone()),
            expected_class: "malformed",
            contract_ref: "signed_envelope.rs:64, 385-399; admission_gate.rs:507",
        });
    }

    // Fixed-byte key lengths (must be 32).
    for bad_len in [0usize, 16, 31, 33, 64] {
        let mut entries = base_body_entries(&alice, &payload);
        replace_entry(&mut entries, "key", Value::Bytes(vec![0x42; bad_len]));
        cases.push(LengthCase {
            id: "key_wrong_byte_length",
            wire: wrap_envelope_wire(Value::Map(entries), payload.clone(), dummy_sig.clone()),
            expected_class: "malformed",
            contract_ref: "signed_envelope.rs:374, 480-496; admission_gate.rs:507",
        });
    }

    // Fixed-byte signature lengths (must be 64).
    for bad_len in [0usize, 32, 63, 65, 128] {
        let entries = base_body_entries(&alice, &payload);
        cases.push(LengthCase {
            id: "signature_wrong_byte_length",
            wire: wrap_envelope_wire(Value::Map(entries), payload.clone(), vec![0x11; bad_len]),
            expected_class: "malformed",
            contract_ref: "signed_envelope.rs:602-607; admission_gate.rs:507",
        });
    }

    // Fixed-byte payload_id.digest lengths (must be 32).
    for bad_len in [0usize, 16, 31, 33] {
        let mut entries = base_body_entries(&alice, &payload);
        replace_entry(
            &mut entries,
            "payload_id",
            Value::Map(vec![
                (
                    Value::Text("digest".into()),
                    Value::Bytes(vec![0xaa; bad_len]),
                ),
                (
                    Value::Text("profile".into()),
                    Value::Text(RAW.token().into()),
                ),
            ]),
        );
        cases.push(LengthCase {
            id: "payload_id_digest_wrong_length",
            wire: wrap_envelope_wire(Value::Map(entries), payload.clone(), dummy_sig.clone()),
            expected_class: "malformed",
            contract_ref: "signed_envelope.rs:503, 480-496; admission_gate.rs:507",
        });
    }

    for (idx, case) in cases.iter().enumerate() {
        let err = gate.admit_canonical(&case.wire, &ctx("alice")).unwrap_err();
        assert_eq!(
            err.class(),
            case.expected_class,
            "case #{idx} {} ({}) got {err:?}",
            case.id,
            case.contract_ref
        );
        assert!(
            matches!(
                err,
                AdmissionRejection::Malformed(EnvelopeError::Field { .. })
            ),
            "case #{idx} {} expected Malformed(Field), got {err:?}",
            case.id
        );
    }
}

#[test]
fn corpus_payload_length_mismatches_reject_at_stage_2_as_payload() {
    let alice = SigningKey::from_bytes(&[23; 32]);
    let gate = build_gate("alice", &alice);

    let scenarios: [(&str, Vec<u8>, u64); 5] = [
        ("declared_less_than_actual", b"abcdef".to_vec(), 5),
        ("declared_greater_than_actual", b"abcdef".to_vec(), 7),
        ("declared_zero_with_nonempty", b"nonempty".to_vec(), 0),
        ("declared_one_with_empty", Vec::new(), 1),
        ("declared_u64_max", b"small".to_vec(), u64::MAX),
    ];

    for (id, payload, declared) in scenarios {
        let body = Body {
            domain: DOMAIN.to_string(),
            context: TENANT.to_string(),
            subject: None,
            graph: None,
            predecessor: None,
            signer_id: "alice".to_string(),
            key: alice.verifying_key().to_bytes(),
            suite: SUITE_ED25519.to_string(),
            payload_id: PayloadId::of(RAW, &payload).unwrap(),
            payload_length: declared,
        };
        let sig = alice.sign(&signature_preimage(&body).unwrap()).to_bytes();
        let env = Envelope {
            body,
            payload: payload.clone(),
            signature: sig,
        };
        let wire = env.canonical_bytes().unwrap();

        let err = gate.admit_canonical(&wire, &ctx("alice")).expect_err(id);
        assert_eq!(
            err.class(),
            "payload",
            "{id} (admission_gate.rs:358, 548-550; signed_envelope.rs:693-697) got {err:?}"
        );
        assert!(
            matches!(
                err,
                AdmissionRejection::Payload(EnvelopeError::PayloadLength {
                    declared: d,
                    actual: a
                }) if d == declared && a == payload.len() as u64
            ),
            "{id} expected Payload(PayloadLength {{ declared: {declared}, actual: {} }}), got {err:?}",
            payload.len()
        );
    }
}
