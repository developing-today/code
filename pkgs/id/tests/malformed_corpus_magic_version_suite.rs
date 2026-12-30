//! Malformed-input corpus: wrong magic/leading bytes, unsupported body
//! versions (`v != 1`), unknown `HashProfile` tokens, and unsupported
//! signature suites.
//!
//! Workstream: #20789 (Epic #20785; Refs #10192).
//! Contract:
//! - `pkgs/id/crates/id-core/src/admission_gate.rs:18-28, 352-357, 507, 548-550`
//! - `pkgs/id/crates/id-core/src/signed_envelope.rs:58-61, 350-353, 500-502, 679-685`

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::{Signer as _, SigningKey};
use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionRejection, GatePolicy, ScopeBindingAuthorizer,
    StaticSignerDirectory,
};
use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::id_shape::{HashProfile, IdShapeError};
use id_core::signed_envelope::{
    Body, Envelope, EnvelopeError, PayloadId, SUITE_ED25519, signature_preimage,
};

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

fn valid_wire(key: &SigningKey) -> Vec<u8> {
    let payload = b"magic-version-corpus".to_vec();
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
    Envelope::sign(body, payload, key)
        .unwrap()
        .canonical_bytes()
        .unwrap()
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

fn replace_entry(entries: &mut Vec<(Value, Value)>, name: &str, new_val: Value) {
    for (k, v) in entries.iter_mut() {
        if matches!(k, Value::Text(s) if s == name) {
            *v = new_val;
            return;
        }
    }
    entries.push((Value::Text(name.into()), new_val));
}

#[test]
fn corpus_wrong_magic_prefixes_reject_at_stage_1_as_malformed() {
    let alice = SigningKey::from_bytes(&[51; 32]);
    let gate = build_gate("alice", &alice);
    let wire = valid_wire(&alice);

    let prefixes: [(&str, &[u8]); 5] = [
        ("ascii_idv1_magic", b"IDV1"),
        ("png_file_magic", b"\x89PNG\r\n\x1a\n"),
        ("four_byte_length_prefix", b"\x00\x00\x00\x01"),
        ("cbor_self_describe_tag_55799", &[0xd9, 0xd9, 0xf7]),
        ("cbor_break_byte_0xff", &[0xff]),
    ];

    for (id, prefix) in prefixes {
        let mut mutated = Vec::with_capacity(prefix.len() + wire.len());
        mutated.extend_from_slice(prefix);
        mutated.extend_from_slice(&wire);
        let err = gate.admit_canonical(&mutated, &ctx("alice")).expect_err(id);
        assert_eq!(
            err.class(),
            "malformed",
            "{id} (admission_gate.rs:507; canonical_cbor.rs:356-370) got {err:?}"
        );
        assert!(matches!(err, AdmissionRejection::Malformed(_)));
    }
}

#[test]
fn corpus_wrong_body_version_bytes_reject_at_decode_stage() {
    let alice = SigningKey::from_bytes(&[52; 32]);
    let gate = build_gate("alice", &alice);
    let payload = b"version-corpus".to_vec();
    let sig = vec![0u8; 64];

    for bad_v in [0u64, 2, 3, 255, u64::MAX] {
        let mut body_entries = base_body_map(&alice, &payload);
        replace_entry(&mut body_entries, "v", Value::UInt(bad_v));
        let wire = encode_canonical(&Value::Map(vec![
            (Value::Text("body".into()), Value::Map(body_entries)),
            (Value::Text("payload".into()), Value::Bytes(payload.clone())),
            (Value::Text("signature".into()), Value::Bytes(sig.clone())),
        ]))
        .unwrap();

        // Envelope::decode returns UnsupportedVersion(bad_v) (signed_envelope.rs:350-353);
        // admit_canonical maps all decode errors to Malformed (admission_gate.rs:507).
        let err = gate.admit_canonical(&wire, &ctx("alice")).unwrap_err();
        assert_eq!(err.class(), "unsupported", "v={bad_v}");
        assert_eq!(
            err,
            AdmissionRejection::Unsupported(EnvelopeError::UnsupportedVersion(bad_v)),
            "v={bad_v}"
        );
    }

    // Wrong CBOR types for `v` (negative integer, text string, null).
    for (id, bad_val) in [
        ("version_negative_int", Value::Int(-1)),
        ("version_text_one", Value::Text("1".into())),
        ("version_null", Value::Null),
    ] {
        let mut body_entries = base_body_map(&alice, &payload);
        replace_entry(&mut body_entries, "v", bad_val);
        let wire = encode_canonical(&Value::Map(vec![
            (Value::Text("body".into()), Value::Map(body_entries)),
            (Value::Text("payload".into()), Value::Bytes(payload.clone())),
            (Value::Text("signature".into()), Value::Bytes(sig.clone())),
        ]))
        .unwrap();
        let err = gate.admit_canonical(&wire, &ctx("alice")).expect_err(id);
        assert_eq!(err.class(), "malformed", "{id}");
        assert!(matches!(
            err,
            AdmissionRejection::Malformed(EnvelopeError::Field { field: "v", .. })
        ));
    }
}

#[test]
fn corpus_unknown_hash_profile_tokens_reject_at_decode_stage() {
    let alice = SigningKey::from_bytes(&[53; 32]);
    let gate = build_gate("alice", &alice);
    let payload = b"profile-corpus".to_vec();
    let sig = vec![0u8; 64];

    for token in ["", "sha256", "blake3", "RAW-BLAKE3-256", "raw_blake3_256"] {
        let mut body_entries = base_body_map(&alice, &payload);
        replace_entry(
            &mut body_entries,
            "payload_id",
            Value::Map(vec![
                (Value::Text("digest".into()), Value::Bytes(vec![0x11; 32])),
                (Value::Text("profile".into()), Value::Text(token.into())),
            ]),
        );
        let wire = encode_canonical(&Value::Map(vec![
            (Value::Text("body".into()), Value::Map(body_entries)),
            (Value::Text("payload".into()), Value::Bytes(payload.clone())),
            (Value::Text("signature".into()), Value::Bytes(sig.clone())),
        ]))
        .unwrap();

        let err = gate.admit_canonical(&wire, &ctx("alice")).unwrap_err();
        assert_eq!(err.class(), "unsupported", "profile={token:?}");
        assert_eq!(
            err,
            AdmissionRejection::Unsupported(EnvelopeError::Id(IdShapeError::UnsupportedProfile {
                profile: token.to_string(),
            })),
            "profile={token:?} (signed_envelope.rs:501-502; admission_gate.rs)"
        );
    }
}

#[test]
fn corpus_unsupported_signature_suites_reject_at_stage_2_as_unsupported() {
    let alice = SigningKey::from_bytes(&[54; 32]);
    let gate = build_gate("alice", &alice);
    let payload = b"suite-corpus".to_vec();

    for bad_suite in ["", "ed448", "rsa-pss", "ED25519", "none"] {
        let body = Body {
            domain: DOMAIN.to_string(),
            context: TENANT.to_string(),
            subject: None,
            graph: None,
            predecessor: None,
            signer_id: "alice".to_string(),
            key: alice.verifying_key().to_bytes(),
            suite: bad_suite.to_string(),
            payload_id: PayloadId::of(RAW, &payload).unwrap(),
            payload_length: payload.len() as u64,
        };
        let sig = alice.sign(&signature_preimage(&body).unwrap()).to_bytes();
        let env = Envelope {
            body,
            payload: payload.clone(),
            signature: sig,
        };
        let wire = env.canonical_bytes().unwrap();

        let err = gate.admit_canonical(&wire, &ctx("alice")).unwrap_err();
        assert_eq!(
            err.class(),
            "unsupported",
            "suite={bad_suite:?} (signed_envelope.rs:679-685; admission_gate.rs:352-354)"
        );
        assert_eq!(
            err,
            AdmissionRejection::Unsupported(EnvelopeError::UnsupportedSuite(bad_suite.to_string())),
            "suite={bad_suite:?}"
        );
    }
}
