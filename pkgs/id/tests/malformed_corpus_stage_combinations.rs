//! Malformed-input corpus: cross-stage combination cases — valid signature
//! over semantically-invalid bodies, invalid signature over semantically-valid
//! bodies with downstream failures, and local vs wire Stage-1 parity.
//!
//! Workstream: #20789 (Epic #20785; Refs #10192).
//! Contract:
//! - `pkgs/id/crates/id-core/src/admission_gate.rs:16-40, 502-595` (strict 5-stage order:
//!   1. Semantic validation, 2. Signature/payload verification, 3. Signer binding,
//!   4. Authorization, 5. Policy).
//! - `pkgs/id/crates/id-core/src/signed_envelope.rs:634-676` (`verify` checks suite,
//!   payload length/digest, key validity, then Ed25519 signature).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::{Signer as _, SigningKey};
use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionRejection, GatePolicy, ScopeBindingAuthorizer,
    StaticSignerDirectory,
};
use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{
    Body, Envelope, EnvelopeError, MAX_LABEL_BYTES, PayloadId, SIGNATURE_DOMAIN_PREFIX,
    SUITE_ED25519,
};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const DOMAIN: &str = "id/atlas";
const TENANT: &str = "tenant-a";

fn build_gate(signer: &str, key: &SigningKey, max_payload: u64) -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register(signer, key.verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([DOMAIN.to_string()]).with_max_payload_bytes(max_payload),
        dir,
        ScopeBindingAuthorizer,
    )
}

fn ctx(principal: &str, tenant: &str) -> AdmissionContext {
    AdmissionContext::new(principal, tenant, "admission:write").unwrap()
}

fn sign_raw_body_value(key: &SigningKey, domain: &str, body_val: &Value) -> [u8; 64] {
    let encoded = encode_canonical(body_val).unwrap();
    let mut preimage = Vec::new();
    preimage.extend_from_slice(SIGNATURE_DOMAIN_PREFIX);
    preimage.extend_from_slice(&(domain.len() as u32).to_be_bytes());
    preimage.extend_from_slice(domain.as_bytes());
    preimage.extend_from_slice(&encoded);
    key.sign(&preimage).to_bytes()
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
fn corpus_valid_signature_over_semantically_invalid_body_fails_at_stage_1() {
    let alice = SigningKey::from_bytes(&[71; 32]);
    let gate = build_gate("alice", &alice, 1024);
    let payload = b"valid-sig-invalid-body".to_vec();

    // Case A: valid Ed25519 signature over body with unknown critical field.
    let mut extra_body = base_body_map(&alice, &payload);
    extra_body.push((Value::Text("rogue_crit".into()), Value::UInt(7)));
    let extra_val = Value::Map(extra_body);
    let extra_sig = sign_raw_body_value(&alice, DOMAIN, &extra_val);
    let extra_wire = encode_canonical(&Value::Map(vec![
        (Value::Text("body".into()), extra_val),
        (Value::Text("payload".into()), Value::Bytes(payload.clone())),
        (
            Value::Text("signature".into()),
            Value::Bytes(extra_sig.to_vec()),
        ),
    ]))
    .unwrap();

    // Case B: valid Ed25519 signature over body with empty domain.
    let mut empty_dom_body = base_body_map(&alice, &payload);
    for (k, v) in &mut empty_dom_body {
        if matches!(k, Value::Text(s) if s == "domain") {
            *v = Value::Text(String::new());
        }
    }
    let empty_dom_val = Value::Map(empty_dom_body);
    let empty_dom_sig = sign_raw_body_value(&alice, "", &empty_dom_val);
    let empty_dom_wire = encode_canonical(&Value::Map(vec![
        (Value::Text("body".into()), empty_dom_val),
        (Value::Text("payload".into()), Value::Bytes(payload.clone())),
        (
            Value::Text("signature".into()),
            Value::Bytes(empty_dom_sig.to_vec()),
        ),
    ]))
    .unwrap();

    // Case C: valid Ed25519 signature over body with explicit `subject: null`.
    let mut null_sub_body = base_body_map(&alice, &payload);
    null_sub_body.push((Value::Text("subject".into()), Value::Null));
    let null_sub_val = Value::Map(null_sub_body);
    let null_sub_sig = sign_raw_body_value(&alice, DOMAIN, &null_sub_val);
    let null_sub_wire = encode_canonical(&Value::Map(vec![
        (Value::Text("body".into()), null_sub_val),
        (Value::Text("payload".into()), Value::Bytes(payload)),
        (
            Value::Text("signature".into()),
            Value::Bytes(null_sub_sig.to_vec()),
        ),
    ]))
    .unwrap();

    for (id, wire) in [
        ("valid_sig_plus_unknown_critical_field", extra_wire),
        ("valid_sig_plus_empty_domain", empty_dom_wire),
        ("valid_sig_plus_null_subject", null_sub_wire),
    ] {
        // Even with an unauthorized tenant context, Stage 1 must beat Stage 4.
        let err = gate
            .admit_canonical(&wire, &ctx("alice", "wrong-tenant"))
            .expect_err(id);
        assert_eq!(
            err.class(),
            "malformed",
            "{id} (admission_gate.rs:18-23, 507) must reject at Stage 1, got {err:?}"
        );
        assert!(matches!(err, AdmissionRejection::Malformed(_)));
    }
}

#[test]
fn corpus_invalid_signature_over_semantically_valid_body_respects_stage_order() {
    let alice = SigningKey::from_bytes(&[72; 32]);
    let bob = SigningKey::from_bytes(&[73; 32]);
    // Restrictive policy (max 4 bytes, only DOMAIN) so Stage 5 would also refuse.
    let gate = build_gate("alice", &alice, 4);
    let payload = b"exceeds-policy-budget".to_vec();

    // 1. Semantically valid body, forged signature + unregistered signer + wrong tenant +
    //    unadmitted domain + oversized payload -> Stage 2 BadSignature beats Stages 3, 4, 5.
    let mut forged = Envelope::sign(
        Body {
            domain: "id/unadmitted".to_string(),
            context: "wrong-tenant".to_string(),
            subject: None,
            graph: None,
            predecessor: None,
            signer_id: "unregistered".to_string(),
            key: bob.verifying_key().to_bytes(),
            suite: SUITE_ED25519.to_string(),
            payload_id: PayloadId::of(RAW, &payload).unwrap(),
            payload_length: payload.len() as u64,
        },
        payload.clone(),
        &bob,
    )
    .unwrap();
    forged.signature[0] ^= 0xff;
    let forged_wire = forged.canonical_bytes().unwrap();
    let err = gate
        .admit_canonical(&forged_wire, &ctx("alice", TENANT))
        .unwrap_err();
    assert_eq!(err.class(), "bad_signature", "Stage 2 must beat Stages 3-5");
    assert_eq!(err, AdmissionRejection::BadSignature);

    // 2. Payload length mismatch + forged signature -> PayloadLength beats BadSignature
    //    (signed_envelope.rs:660 runs verify_metadata_and_payload before verify_strict).
    let mut len_and_sig = forged.clone();
    len_and_sig.body.payload_length = 999;
    let err = gate
        .admit_canonical(
            &len_and_sig.canonical_bytes().unwrap(),
            &ctx("alice", TENANT),
        )
        .unwrap_err();
    assert_eq!(
        err.class(),
        "payload",
        "PayloadLength must beat BadSignature"
    );
    assert!(matches!(
        err,
        AdmissionRejection::Payload(EnvelopeError::PayloadLength { .. })
    ));

    // 3. Unsupported suite + payload length mismatch + forged signature -> UnsupportedSuite
    //    beats PayloadLength and BadSignature (signed_envelope.rs:638-639).
    let mut suite_len_sig = len_and_sig;
    suite_len_sig.body.suite = "unknown-suite".to_string();
    let err = gate
        .admit_canonical(
            &suite_len_sig.canonical_bytes().unwrap(),
            &ctx("alice", TENANT),
        )
        .unwrap_err();
    assert_eq!(
        err.class(),
        "unsupported",
        "UnsupportedSuite must beat PayloadLength and BadSignature"
    );
    assert!(matches!(
        err,
        AdmissionRejection::Unsupported(EnvelopeError::UnsupportedSuite(_))
    ));
}

#[test]
fn corpus_local_admit_matches_wire_stage_1_for_semantically_invalid_bodies() {
    let alice = SigningKey::from_bytes(&[74; 32]);
    let gate = build_gate("alice", &alice, 1024);
    let payload = b"local-parity".to_vec();

    // Constructed envelope with oversized context (257 bytes) — local admit() must
    // reject at Stage 1 before signature verification (admission_gate.rs:533).
    let invalid_env = Envelope {
        body: Body {
            domain: DOMAIN.to_string(),
            context: "x".repeat(MAX_LABEL_BYTES + 1),
            subject: None,
            graph: None,
            predecessor: None,
            signer_id: "alice".to_string(),
            key: alice.verifying_key().to_bytes(),
            suite: SUITE_ED25519.to_string(),
            payload_id: PayloadId::of(RAW, &payload).unwrap(),
            payload_length: payload.len() as u64,
        },
        payload,
        signature: [0u8; 64],
    };

    let err = gate.admit(&invalid_env, &ctx("alice", TENANT)).unwrap_err();
    assert_eq!(
        err.class(),
        "malformed",
        "local admit Stage 1 must beat Stage 2"
    );
    assert!(matches!(
        err,
        AdmissionRejection::Malformed(EnvelopeError::Field {
            field: "context",
            problem: "is too long"
        })
    ));
}
