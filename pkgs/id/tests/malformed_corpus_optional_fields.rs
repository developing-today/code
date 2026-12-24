//! Malformed-input corpus: mutated optional-field encodings (`subject`,
//! `graph`, `predecessor`) — explicit CBOR `null`, wrong types, wrong byte
//! lengths, missing subfields, unknown critical subfields, and unknown profiles.
//!
//! Workstream: #20789 (Epic #20785; Refs #10192).
//! Contract:
//! - `pkgs/id/crates/id-core/src/admission_gate.rs:18-23, 507`
//! - `pkgs/id/crates/id-core/src/signed_envelope.rs:34-35, 361-372, 480-505`

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionRejection, GatePolicy, ScopeBindingAuthorizer,
    StaticSignerDirectory,
};
use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{
    Body, Envelope, EnvelopeId, LogicalGraphId, PayloadId, SUITE_ED25519,
};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const DOMAIN: &str = "id/atlas";
const TENANT: &str = "tenant-a";

struct OptionalFieldCase {
    id: &'static str,
    field: &'static str,
    value: Value,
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
fn corpus_positive_control_all_three_optional_fields_present_admits() {
    let alice = SigningKey::from_bytes(&[61; 32]);
    let gate = build_gate("alice", &alice);
    let payload = b"optional-fields-valid".to_vec();
    let body = Body {
        domain: DOMAIN.to_string(),
        context: TENANT.to_string(),
        subject: Some(ContentId::new(RAW, [0x11; 32])),
        graph: Some(LogicalGraphId::new([0x22; 32])),
        predecessor: Some(EnvelopeId::from_content_id(ContentId::new(RAW, [0x33; 32]))),
        signer_id: "alice".to_string(),
        key: alice.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_string(),
        payload_id: PayloadId::of(RAW, &payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    let wire = Envelope::sign(body, payload, &alice)
        .unwrap()
        .canonical_bytes()
        .unwrap();
    assert!(gate.admit_canonical(&wire, &ctx("alice")).is_ok());
}

#[test]
fn corpus_mutated_optional_fields_reject_at_stage_1_as_malformed() {
    let alice = SigningKey::from_bytes(&[62; 32]);
    let gate = build_gate("alice", &alice);
    let payload = b"optional-fields-mutated".to_vec();
    let sig = vec![0u8; 64];

    let valid_digest = Value::Bytes(vec![0xaa; 32]);
    let valid_profile = Value::Text(RAW.token().into());

    let cases = [
        // Explicit CBOR null for absent optional fields (forbidden by signed_envelope.rs:34-35).
        OptionalFieldCase {
            id: "subject_encoded_as_null",
            field: "subject",
            value: Value::Null,
            contract_ref: "signed_envelope.rs:34-35, 361-364; admission_gate.rs:507",
        },
        OptionalFieldCase {
            id: "graph_encoded_as_null",
            field: "graph",
            value: Value::Null,
            contract_ref: "signed_envelope.rs:34-35, 365-368; admission_gate.rs:507",
        },
        OptionalFieldCase {
            id: "predecessor_encoded_as_null",
            field: "predecessor",
            value: Value::Null,
            contract_ref: "signed_envelope.rs:34-35, 369-372; admission_gate.rs:507",
        },
        // Wrong top-level CBOR types for optional fields.
        OptionalFieldCase {
            id: "subject_raw_bytes_instead_of_map",
            field: "subject",
            value: Value::Bytes(vec![0xaa; 32]),
            contract_ref: "signed_envelope.rs:498-499; admission_gate.rs:507",
        },
        OptionalFieldCase {
            id: "graph_text_instead_of_bytes",
            field: "graph",
            value: Value::Text("graph-id".into()),
            contract_ref: "signed_envelope.rs:480-496; admission_gate.rs:507",
        },
        OptionalFieldCase {
            id: "graph_map_instead_of_bytes",
            field: "graph",
            value: Value::Map(vec![
                (Value::Text("digest".into()), valid_digest.clone()),
                (Value::Text("profile".into()), valid_profile.clone()),
            ]),
            contract_ref: "signed_envelope.rs:365-368, 480-496; admission_gate.rs:507",
        },
        OptionalFieldCase {
            id: "predecessor_raw_bytes_instead_of_map",
            field: "predecessor",
            value: Value::Bytes(vec![0xbb; 32]),
            contract_ref: "signed_envelope.rs:498-499; admission_gate.rs:507",
        },
        // Graph fixed byte length mutations (must be 32).
        OptionalFieldCase {
            id: "graph_empty_bytes",
            field: "graph",
            value: Value::Bytes(Vec::new()),
            contract_ref: "signed_envelope.rs:367, 485-490; admission_gate.rs:507",
        },
        OptionalFieldCase {
            id: "graph_short_31_bytes",
            field: "graph",
            value: Value::Bytes(vec![0x22; 31]),
            contract_ref: "signed_envelope.rs:367, 485-490; admission_gate.rs:507",
        },
        OptionalFieldCase {
            id: "graph_long_33_bytes",
            field: "graph",
            value: Value::Bytes(vec![0x22; 33]),
            contract_ref: "signed_envelope.rs:367, 485-490; admission_gate.rs:507",
        },
        // Subject ContentId internal mutations.
        OptionalFieldCase {
            id: "subject_missing_digest",
            field: "subject",
            value: Value::Map(vec![(Value::Text("profile".into()), valid_profile.clone())]),
            contract_ref: "signed_envelope.rs:498-504; admission_gate.rs:507",
        },
        OptionalFieldCase {
            id: "subject_missing_profile",
            field: "subject",
            value: Value::Map(vec![(Value::Text("digest".into()), valid_digest.clone())]),
            contract_ref: "signed_envelope.rs:498-504; admission_gate.rs:507",
        },
        OptionalFieldCase {
            id: "subject_digest_31_bytes",
            field: "subject",
            value: Value::Map(vec![
                (Value::Text("digest".into()), Value::Bytes(vec![0x11; 31])),
                (Value::Text("profile".into()), valid_profile.clone()),
            ]),
            contract_ref: "signed_envelope.rs:503, 485-490; admission_gate.rs:507",
        },
        OptionalFieldCase {
            id: "subject_unknown_critical_subfield",
            field: "subject",
            value: Value::Map(vec![
                (Value::Text("digest".into()), valid_digest.clone()),
                (Value::Text("profile".into()), valid_profile.clone()),
                (Value::Text("extra".into()), Value::UInt(1)),
            ]),
            contract_ref: "signed_envelope.rs:425-430, 499; admission_gate.rs:507",
        },
        OptionalFieldCase {
            id: "subject_unknown_profile_token",
            field: "subject",
            value: Value::Map(vec![
                (Value::Text("digest".into()), valid_digest.clone()),
                (Value::Text("profile".into()), Value::Text("sha256".into())),
            ]),
            contract_ref: "signed_envelope.rs:501-502; admission_gate.rs:507",
        },
        // Predecessor ContentId internal mutations.
        OptionalFieldCase {
            id: "predecessor_missing_digest",
            field: "predecessor",
            value: Value::Map(vec![(Value::Text("profile".into()), valid_profile.clone())]),
            contract_ref: "signed_envelope.rs:498-504; admission_gate.rs:507",
        },
        OptionalFieldCase {
            id: "predecessor_digest_33_bytes",
            field: "predecessor",
            value: Value::Map(vec![
                (Value::Text("digest".into()), Value::Bytes(vec![0x33; 33])),
                (Value::Text("profile".into()), valid_profile.clone()),
            ]),
            contract_ref: "signed_envelope.rs:503, 485-490; admission_gate.rs:507",
        },
        OptionalFieldCase {
            id: "predecessor_unknown_critical_subfield",
            field: "predecessor",
            value: Value::Map(vec![
                (Value::Text("digest".into()), valid_digest),
                (Value::Text("profile".into()), valid_profile),
                (Value::Text("extra".into()), Value::Bool(false)),
            ]),
            contract_ref: "signed_envelope.rs:425-430, 499; admission_gate.rs:507",
        },
    ];

    for case in &cases {
        let mut body_entries = base_body_map(&alice, &payload);
        body_entries.push((Value::Text(case.field.into()), case.value.clone()));
        let wire = encode_canonical(&Value::Map(vec![
            (Value::Text("body".into()), Value::Map(body_entries)),
            (Value::Text("payload".into()), Value::Bytes(payload.clone())),
            (Value::Text("signature".into()), Value::Bytes(sig.clone())),
        ]))
        .unwrap();

        let err = gate
            .admit_canonical(&wire, &ctx("alice"))
            .expect_err(case.id);
        if case.id.contains("unknown_profile") || case.id.contains("unsupported") {
            assert_eq!(
                err.class(),
                "unsupported",
                "{} ({}) got {err:?}",
                case.id,
                case.contract_ref
            );
            assert!(matches!(err, AdmissionRejection::Unsupported(_)));
        } else {
            assert_eq!(
                err.class(),
                "malformed",
                "{} ({}) got {err:?}",
                case.id,
                case.contract_ref
            );
            assert!(matches!(err, AdmissionRejection::Malformed(_)));
        }
    }
}
