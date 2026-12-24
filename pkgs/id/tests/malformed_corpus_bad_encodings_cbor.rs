//! Malformed-input corpus: invalid UTF-8, non-canonical CBOR integer/length
//! encodings (varints), indefinite lengths, duplicate/out-of-order keys,
//! unsupported CBOR types, and integer overflow.
//!
//! Workstream: #20789 (Epic #20785; Refs #10192).
//! Contract:
//! - `pkgs/id/crates/id-core/src/admission_gate.rs:18-23, 507`
//! - `pkgs/id/crates/id-core/src/canonical_cbor.rs:9-19, 53-86, 232-360`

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

struct EncodingCase {
    id: &'static str,
    wire: Vec<u8>,
    expected_cbor: CborError,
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

fn valid_wire(key: &SigningKey) -> Vec<u8> {
    let payload = b"cbor-encoding-corpus".to_vec();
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

fn splice_subslice(haystack: &[u8], needle: &[u8], replacement: &[u8]) -> Vec<u8> {
    let pos = haystack
        .windows(needle.len())
        .position(|w| w == needle)
        .expect("needle must appear in canonical wire");
    let mut out = Vec::with_capacity(haystack.len() - needle.len() + replacement.len());
    out.extend_from_slice(&haystack[..pos]);
    out.extend_from_slice(replacement);
    out.extend_from_slice(&haystack[pos + needle.len()..]);
    out
}

#[test]
fn corpus_invalid_utf8_in_text_fields_rejects_with_invalid_utf8() {
    let alice = SigningKey::from_bytes(&[31; 32]);
    let gate = build_gate("alice", &alice);
    let base = valid_wire(&alice);

    // Replace valid ASCII text bytes of equal length with invalid UTF-8 sequences.
    let cases = [
        EncodingCase {
            id: "domain_lone_continuation_0x80",
            wire: splice_subslice(&base, b"id/atlas", b"id/\x80tlas"),
            expected_cbor: CborError::InvalidUtf8,
            contract_ref: "canonical_cbor.rs:301; admission_gate.rs:507",
        },
        EncodingCase {
            id: "domain_overlong_two_byte_c0_af",
            wire: splice_subslice(&base, b"id/atlas", b"id\xc0\xaftlas"),
            expected_cbor: CborError::InvalidUtf8,
            contract_ref: "canonical_cbor.rs:301; admission_gate.rs:507",
        },
        EncodingCase {
            id: "context_utf16_surrogate_ed_a0_80",
            wire: splice_subslice(&base, b"tenant-a", b"ten\xed\xa0\x80-a"),
            expected_cbor: CborError::InvalidUtf8,
            contract_ref: "canonical_cbor.rs:301; admission_gate.rs:507",
        },
        EncodingCase {
            id: "signer_id_invalid_0xff_byte",
            wire: splice_subslice(&base, b"alice", b"ali\xff!"),
            expected_cbor: CborError::InvalidUtf8,
            contract_ref: "canonical_cbor.rs:301; admission_gate.rs:507",
        },
        EncodingCase {
            id: "suite_truncated_3byte_utf8",
            wire: splice_subslice(&base, b"ed25519", b"ed25\xe2\x82!"),
            expected_cbor: CborError::InvalidUtf8,
            contract_ref: "canonical_cbor.rs:301; admission_gate.rs:507",
        },
        EncodingCase {
            id: "map_key_invalid_utf8",
            wire: vec![0xa1, 0x62, 0xff, 0xfe, 0x01],
            expected_cbor: CborError::InvalidUtf8,
            contract_ref: "canonical_cbor.rs:301; admission_gate.rs:507",
        },
    ];

    for case in &cases {
        let err = gate
            .admit_canonical(&case.wire, &ctx("alice"))
            .expect_err(case.id);
        assert_eq!(
            err.class(),
            "malformed",
            "{} ({})",
            case.id,
            case.contract_ref
        );
        assert_eq!(
            err,
            AdmissionRejection::Malformed(EnvelopeError::Cbor(case.expected_cbor.clone())),
            "{} ({})",
            case.id,
            case.contract_ref
        );
    }
}

#[test]
fn corpus_non_canonical_varints_indefinite_and_map_order_reject_at_stage_1() {
    let alice = SigningKey::from_bytes(&[32; 32]);
    let gate = build_gate("alice", &alice);
    let base = valid_wire(&alice);

    // Top-level envelope map has 3 entries: canonical header is 0xa3.
    let mut non_shortest_map_u8 = vec![0xb8, 0x03];
    non_shortest_map_u8.extend_from_slice(&base[1..]);

    let mut non_shortest_map_u16 = vec![0xb9, 0x00, 0x03];
    non_shortest_map_u16.extend_from_slice(&base[1..]);

    // Indefinite-length top-level map: 0xbf ... 0xff.
    let mut indefinite_map = vec![0xbf];
    indefinite_map.extend_from_slice(&base[1..]);
    indefinite_map.push(0xff);

    // Replace canonical key "v" + UInt(1) ([0x61, b'v', 0x01]) with non-shortest UInt forms.
    let v_non_shortest_u8 = splice_subslice(&base, &[0x61, b'v', 0x01], &[0x61, b'v', 0x18, 0x01]);
    let v_non_shortest_u16 =
        splice_subslice(&base, &[0x61, b'v', 0x01], &[0x61, b'v', 0x19, 0x00, 0x01]);
    let v_non_shortest_u32 = splice_subslice(
        &base,
        &[0x61, b'v', 0x01],
        &[0x61, b'v', 0x1a, 0x00, 0x00, 0x00, 0x01],
    );
    let v_non_shortest_u64 = splice_subslice(
        &base,
        &[0x61, b'v', 0x01],
        &[
            0x61, b'v', 0x1b, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01,
        ],
    );

    // Replace canonical text header for "body" ([0x64, b'b', b'o', b'd', b'y']) with 1-byte length form.
    let text_len_non_shortest = splice_subslice(&base, b"\x64body", b"\x78\x04body");

    let cases = [
        EncodingCase {
            id: "non_shortest_map_header_u8",
            wire: non_shortest_map_u8,
            expected_cbor: CborError::NonShortestForm,
            contract_ref: "canonical_cbor.rs:232-266; admission_gate.rs:507",
        },
        EncodingCase {
            id: "non_shortest_map_header_u16",
            wire: non_shortest_map_u16,
            expected_cbor: CborError::NonShortestForm,
            contract_ref: "canonical_cbor.rs:240-245; admission_gate.rs:507",
        },
        EncodingCase {
            id: "non_shortest_version_uint_u8",
            wire: v_non_shortest_u8,
            expected_cbor: CborError::NonShortestForm,
            contract_ref: "canonical_cbor.rs:234-239; admission_gate.rs:507",
        },
        EncodingCase {
            id: "non_shortest_version_uint_u16",
            wire: v_non_shortest_u16,
            expected_cbor: CborError::NonShortestForm,
            contract_ref: "canonical_cbor.rs:240-245; admission_gate.rs:507",
        },
        EncodingCase {
            id: "non_shortest_version_uint_u32",
            wire: v_non_shortest_u32,
            expected_cbor: CborError::NonShortestForm,
            contract_ref: "canonical_cbor.rs:246-254; admission_gate.rs:507",
        },
        EncodingCase {
            id: "non_shortest_version_uint_u64",
            wire: v_non_shortest_u64,
            expected_cbor: CborError::NonShortestForm,
            contract_ref: "canonical_cbor.rs:256-265; admission_gate.rs:507",
        },
        EncodingCase {
            id: "non_shortest_text_key_length",
            wire: text_len_non_shortest,
            expected_cbor: CborError::NonShortestForm,
            contract_ref: "canonical_cbor.rs:234-239; admission_gate.rs:507",
        },
        EncodingCase {
            id: "indefinite_length_envelope_map",
            wire: indefinite_map,
            expected_cbor: CborError::IndefiniteLength,
            contract_ref: "canonical_cbor.rs:267; admission_gate.rs:507",
        },
        EncodingCase {
            id: "indefinite_length_byte_string",
            wire: vec![0x5f, 0x41, 0x00, 0xff],
            expected_cbor: CborError::IndefiniteLength,
            contract_ref: "canonical_cbor.rs:267; admission_gate.rs:507",
        },
        EncodingCase {
            id: "indefinite_length_text_string",
            wire: vec![0x7f, 0x61, b'a', 0xff],
            expected_cbor: CborError::IndefiniteLength,
            contract_ref: "canonical_cbor.rs:267; admission_gate.rs:507",
        },
        EncodingCase {
            id: "duplicate_map_keys",
            wire: vec![0xa2, 0x61, b'a', 0x01, 0x61, b'a', 0x02],
            expected_cbor: CborError::DuplicateKey,
            contract_ref: "canonical_cbor.rs:337-339; admission_gate.rs:507",
        },
        EncodingCase {
            id: "out_of_order_map_keys",
            wire: vec![0xa2, 0x61, b'b', 0x01, 0x61, b'a', 0x02],
            expected_cbor: CborError::KeysOutOfOrder,
            contract_ref: "canonical_cbor.rs:340-342; admission_gate.rs:507",
        },
        EncodingCase {
            id: "unsupported_cbor_tag_major_6",
            wire: vec![0xc0, 0x60],
            expected_cbor: CborError::UnsupportedType { byte: 0xc0 },
            contract_ref: "canonical_cbor.rs:356-358; admission_gate.rs:507",
        },
        EncodingCase {
            id: "unsupported_cbor_float16",
            wire: vec![0xf9, 0x3c, 0x00],
            expected_cbor: CborError::UnsupportedType { byte: 0xf9 },
            contract_ref: "canonical_cbor.rs:350-355; admission_gate.rs:507",
        },
        EncodingCase {
            id: "unsupported_cbor_undefined_simple",
            wire: vec![0xf7],
            expected_cbor: CborError::UnsupportedType { byte: 0xf7 },
            contract_ref: "canonical_cbor.rs:350-355; admission_gate.rs:507",
        },
        EncodingCase {
            id: "negative_int_below_i64_min_overflow",
            wire: vec![0x3b, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff],
            expected_cbor: CborError::Overflow,
            contract_ref: "canonical_cbor.rs:285-290; admission_gate.rs:507",
        },
    ];

    for case in &cases {
        let err = gate
            .admit_canonical(&case.wire, &ctx("alice"))
            .expect_err(case.id);
        assert_eq!(
            err.class(),
            "malformed",
            "{} ({})",
            case.id,
            case.contract_ref
        );
        assert_eq!(
            err,
            AdmissionRejection::Malformed(EnvelopeError::Cbor(case.expected_cbor.clone())),
            "{} ({})",
            case.id,
            case.contract_ref
        );
    }
}
