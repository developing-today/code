//! Malformed-input corpus: truncated canonical envelopes (every prefix length class).
//!
//! Workstream: #20789 (Epic #20785; Refs #10192).
//! Contract:
//! - `pkgs/id/crates/id-core/src/admission_gate.rs:18-23, 502-509` (Stage 1 semantic validation /
//!   `admit_canonical` maps `Envelope::decode` errors to `AdmissionRejection::Malformed`).
//! - `pkgs/id/crates/id-core/src/signed_envelope.rs:595-609` (`Envelope::decode` calls
//!   `decode_canonical` first).
//! - `pkgs/id/crates/id-core/src/canonical_cbor.rs:55-56, 208-210, 365-372` (`CborError::UnexpectedEof`
//!   when input ends before a complete item).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionRejection, GatePolicy, ScopeBindingAuthorizer,
    StaticSignerDirectory,
};
use id_core::canonical_cbor::CborError;
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, EnvelopeError, PayloadId, SUITE_ED25519};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const DOMAIN: &str = "id/atlas";
const TENANT: &str = "tenant-a";

struct TruncationCase {
    id: &'static str,
    prefix_len: usize,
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

fn valid_envelope(signer: &str, key: &SigningKey, payload: &[u8]) -> Envelope {
    let body = Body {
        domain: DOMAIN.to_string(),
        context: TENANT.to_string(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: signer.to_string(),
        key: key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_string(),
        payload_id: PayloadId::of(RAW, payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    Envelope::sign(body, payload.to_vec(), key).unwrap()
}

fn ctx(principal: &str) -> AdmissionContext {
    AdmissionContext::new(principal, TENANT, "admission:write").unwrap()
}

#[test]
fn corpus_truncation_named_prefix_classes_reject_as_malformed_eof() {
    let alice = SigningKey::from_bytes(&[11; 32]);
    let gate = build_gate("alice", &alice);
    let env = valid_envelope("alice", &alice, b"corpus-truncation-payload-0123456789");
    let wire = env.canonical_bytes().unwrap();
    let total = wire.len();

    // Positive control: full canonical envelope is admitted.
    assert!(gate.admit_canonical(&wire, &ctx("alice")).is_ok());

    let cases = [
        TruncationCase {
            id: "empty_zero_bytes",
            prefix_len: 0,
            contract_ref: "admission_gate.rs:507; canonical_cbor.rs:208-210",
        },
        TruncationCase {
            id: "envelope_map_header_only",
            prefix_len: 1,
            contract_ref: "admission_gate.rs:507; canonical_cbor.rs:320-326",
        },
        TruncationCase {
            id: "mid_first_key_body",
            prefix_len: 3,
            contract_ref: "admission_gate.rs:507; canonical_cbor.rs:298-300",
        },
        TruncationCase {
            id: "after_body_key_before_body_map",
            prefix_len: 6,
            contract_ref: "admission_gate.rs:507; canonical_cbor.rs:345",
        },
        TruncationCase {
            id: "early_body_fields_quarter",
            prefix_len: total / 4,
            contract_ref: "admission_gate.rs:507; signed_envelope.rs:596",
        },
        TruncationCase {
            id: "mid_body_key_or_payload_id_half",
            prefix_len: total / 2,
            contract_ref: "admission_gate.rs:507; signed_envelope.rs:596",
        },
        TruncationCase {
            id: "mid_payload_three_quarters",
            prefix_len: (total * 3) / 4,
            contract_ref: "admission_gate.rs:507; canonical_cbor.rs:293-295",
        },
        TruncationCase {
            id: "mid_signature_minus_32",
            prefix_len: total - 32,
            contract_ref: "admission_gate.rs:507; canonical_cbor.rs:293-295",
        },
        TruncationCase {
            id: "one_byte_short_of_complete",
            prefix_len: total - 1,
            contract_ref: "admission_gate.rs:507; canonical_cbor.rs:293-295",
        },
    ];

    for case in &cases {
        let err = gate
            .admit_canonical(&wire[..case.prefix_len], &ctx("alice"))
            .expect_err(case.id);
        assert_eq!(
            err.class(),
            "malformed",
            "case {} ({}) expected class malformed, got {:?}",
            case.id,
            case.contract_ref,
            err
        );
        assert!(
            matches!(
                err,
                AdmissionRejection::Malformed(EnvelopeError::Cbor(CborError::UnexpectedEof))
            ),
            "case {} ({}) expected Malformed(Cbor(UnexpectedEof)), got {:?}",
            case.id,
            case.contract_ref,
            err
        );
    }
}

#[test]
fn corpus_truncation_exhaustive_every_prefix_byte_offset() {
    let alice = SigningKey::from_bytes(&[12; 32]);
    let gate = build_gate("alice", &alice);
    let env = valid_envelope("alice", &alice, b"exhaustive-cut");
    let wire = env.canonical_bytes().unwrap();

    for cut in 0..wire.len() {
        let err = gate
            .admit_canonical(&wire[..cut], &ctx("alice"))
            .unwrap_err();
        assert_eq!(err.class(), "malformed", "cut={cut} must be malformed");
        assert!(
            matches!(
                err,
                AdmissionRejection::Malformed(EnvelopeError::Cbor(CborError::UnexpectedEof))
            ),
            "cut={cut} expected UnexpectedEof, got {err:?}"
        );
    }
}
