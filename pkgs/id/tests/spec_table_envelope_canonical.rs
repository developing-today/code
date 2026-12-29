//! Spec-derived test table: signed-envelope canonicalization (CBOR map key
//! ordering, optional-field omission/inclusion, signature preimage byte layout,
//! and four-identity separation).
//!
//! Workstream: #20793 (Epic #20785; Refs #10192).
//! Source contract: `pkgs/id/crates/id-core/src/signed_envelope.rs:7-36, 53-65, 276-315, 507-529, 572-587, 611-622`.
//!
//! Coverage statement:
//! - Covered: canonical CBOR key order for `Body` (minimal 8-key and full 11-key) and
//!   `Envelope` (3-key), optional-field omission vs inclusion, exact `signature_preimage`
//!   framing (`SIGNATURE_DOMAIN_PREFIX || u32_be(len(domain)) || domain || canonical_cbor(body)`),
//!   and `EnvelopeId` vs `PayloadId` / `Body` separation.
//! - Not covered: Ed25519 weak-key / small-order rejection (covered in verification tests).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::{Value, decode_canonical};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{
    Body, Envelope, EnvelopeId, LogicalGraphId, PayloadId, SIGNATURE_DOMAIN_PREFIX, SUITE_ED25519,
    signature_preimage,
};

const RAW: HashProfile = HashProfile::RawBlake3_256;

fn map_key_names(value: &Value) -> Vec<String> {
    let Value::Map(entries) = value else {
        panic!("expected CBOR map");
    };
    entries
        .iter()
        .map(|(k, _)| match k {
            Value::Text(s) => s.clone(),
            other => panic!("expected text key, got {other:?}"),
        })
        .collect()
}

fn make_body(
    key: &SigningKey,
    domain: &str,
    payload: &[u8],
    subject: Option<ContentId>,
    graph: Option<LogicalGraphId>,
    predecessor: Option<EnvelopeId>,
) -> Body {
    Body {
        domain: domain.to_string(),
        context: "tenant-a".to_string(),
        subject,
        graph,
        predecessor,
        signer_id: "alice".to_string(),
        key: key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_string(),
        payload_id: PayloadId::of(RAW, payload).unwrap(),
        payload_length: payload.len() as u64,
    }
}

#[test]
fn spec_table_body_and_envelope_canonical_key_order_and_optional_omission() {
    let alice = SigningKey::from_bytes(&[101; 32]);
    let payload = b"canonical-table".to_vec();
    let sub = Some(ContentId::new(RAW, [0x11; 32]));
    let grp = Some(LogicalGraphId::new([0x22; 32]));
    let pred = Some(EnvelopeId::from_content_id(ContentId::new(RAW, [0x33; 32])));

    // Canonical key order is shortest key first, then bytewise (signed_envelope.rs:278-283):
    // len 1: "v"
    // len 3: "key"
    // len 5: "graph", "suite"
    // len 6: "domain"
    // len 7: "context", "subject"
    // len 9: "signer_id"
    // len 10: "payload_id"
    // len 11: "predecessor"
    // len 14: "payload_length"
    let cases: [(
        &str,
        Option<ContentId>,
        Option<LogicalGraphId>,
        Option<EnvelopeId>,
        &[&str],
    ); 5] = [
        (
            "none_optional_fields_omitted",
            None,
            None,
            None,
            &[
                "v",
                "key",
                "suite",
                "domain",
                "context",
                "signer_id",
                "payload_id",
                "payload_length",
            ],
        ),
        (
            "only_subject_present",
            sub,
            None,
            None,
            &[
                "v",
                "key",
                "suite",
                "domain",
                "context",
                "subject",
                "signer_id",
                "payload_id",
                "payload_length",
            ],
        ),
        (
            "only_graph_present",
            None,
            grp,
            None,
            &[
                "v",
                "key",
                "graph",
                "suite",
                "domain",
                "context",
                "signer_id",
                "payload_id",
                "payload_length",
            ],
        ),
        (
            "only_predecessor_present",
            None,
            None,
            pred,
            &[
                "v",
                "key",
                "suite",
                "domain",
                "context",
                "signer_id",
                "payload_id",
                "predecessor",
                "payload_length",
            ],
        ),
        (
            "all_three_optional_fields_present",
            sub,
            grp,
            pred,
            &[
                "v",
                "key",
                "graph",
                "suite",
                "domain",
                "context",
                "subject",
                "signer_id",
                "payload_id",
                "predecessor",
                "payload_length",
            ],
        ),
    ];

    for (row_id, s, g, p, expected_keys) in cases {
        let body = make_body(&alice, "id/atlas", &payload, s, g, p);
        let wire = body.canonical_bytes().unwrap();
        let decoded = decode_canonical(&wire).unwrap();
        let got_keys = map_key_names(&decoded);
        let expected: Vec<String> = expected_keys.iter().map(|k| (*k).to_string()).collect();
        assert_eq!(
            got_keys, expected,
            "{row_id} (signed_envelope.rs:34-35, 278-315)"
        );

        // Envelope wrapper key order: len 4 "body", len 7 "payload", len 9 "signature".
        let env = Envelope::sign(body, payload.clone(), &alice).unwrap();
        let env_wire = env.canonical_bytes().unwrap();
        let env_decoded = decode_canonical(&env_wire).unwrap();
        assert_eq!(
            map_key_names(&env_decoded),
            vec!["body", "payload", "signature"],
            "{row_id} (signed_envelope.rs:572-578)"
        );
    }
}

#[test]
fn spec_table_signature_preimage_exact_byte_layout() {
    let alice = SigningKey::from_bytes(&[102; 32]);
    let payload = b"preimage-layout".to_vec();

    // Contract (signed_envelope.rs:55, 507-529):
    // preimage = b"id/signed-body/v1\0" || u32_be(len(domain)) || domain || canonical_cbor(body)
    assert_eq!(SIGNATURE_DOMAIN_PREFIX, b"id/signed-body/v1\0");

    for domain in ["a", "id/atlas", "id/sync/replication/v2"] {
        let body = make_body(&alice, domain, &payload, None, None, None);
        let body_cbor = body.canonical_bytes().unwrap();
        let mut expected = Vec::new();
        expected.extend_from_slice(b"id/signed-body/v1\0");
        expected.extend_from_slice(&(domain.len() as u32).to_be_bytes());
        expected.extend_from_slice(domain.as_bytes());
        expected.extend_from_slice(&body_cbor);

        let got = signature_preimage(&body).unwrap();
        assert_eq!(
            got, expected,
            "domain={domain:?} (signed_envelope.rs:507-529)"
        );
    }
}

#[test]
fn spec_table_identity_separation_signature_mutation_only_changes_envelope_id() {
    let alice = SigningKey::from_bytes(&[103; 32]);
    let payload = b"identity-separation".to_vec();
    let body = make_body(&alice, "id/atlas", &payload, None, None, None);
    let env_a = Envelope::sign(body, payload, &alice).unwrap();
    let mut env_b = env_a.clone();
    env_b.signature[63] ^= 0x01;

    // Contract (signed_envelope.rs:20-24): changing signature changes EnvelopeId
    // while Body canonical bytes and PayloadId stay identical.
    assert_eq!(
        env_a.body.canonical_bytes().unwrap(),
        env_b.body.canonical_bytes().unwrap()
    );
    assert_eq!(env_a.body.payload_id, env_b.body.payload_id);
    assert_ne!(env_a.id(RAW).unwrap(), env_b.id(RAW).unwrap());
}
