//! Property-based tests for `federation::record_join` D14 joined-record detection
//! and admission refusal precedence (`EventIdMismatch`, `BodyNotEnvelope`,
//! `ObjectMismatch`, `SignerMismatch`).
//!
//! Run 171 audit batch (`id-sync-audit-074136-record-join-v1`).
//!
//! ABI drift-audit scope (Run 219, 2026-12-31T08:32:16Z):
//! Pure Rust property-based test suite exercising `id_sync::federation::record_join`
//! joined-record detection and admission refusal precedence; defines no `extern "C"`
//! FFI exports, host shims, or Roc platform bindings. Audited against
//! `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`,
//! and `pkgs/id/examples/roc-stdio/platform.roc`: zero ABI drift observed.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::graph::record::GraphRecord;
use id_core::graph::term::{Term, Triple};
use id_core::signed_envelope::LogicalGraphId;
use id_sync::federation::record_join::{JoinRefusal, check_join, is_joined_record};
use proptest::prelude::*;

fn build_signed_bytes(
    sk_bytes: &[u8; 32],
    graph_bytes: [u8; 32],
    ns: &str,
    author: &str,
    subject: &str,
    value: &str,
) -> ([u8; 32], [u8; 32], Vec<u8>) {
    let key = SigningKey::from_bytes(sk_bytes);
    let record = GraphRecord::new(
        LogicalGraphId::new(graph_bytes),
        vec![Triple::new(
            Term::typed(1, subject.as_bytes().to_vec()),
            Term::typed(2, b"body".to_vec()),
            Term::typed(3, value.as_bytes().to_vec()),
        )],
    );
    let signed = record.sign(ns, author, &key).unwrap();
    let bytes = signed.envelope.canonical_bytes().unwrap();
    let event_id = *blake3::hash(&bytes).as_bytes();
    let vk = key.verifying_key().to_bytes();
    (event_id, vk, bytes)
}

proptest! {
    #[test]
    fn prop_valid_joined_record_is_detected_and_admitted(
        sk_bytes in any::<[u8; 32]>(),
        graph_bytes in any::<[u8; 32]>(),
        ns in "[a-z]{1,8}/[a-z]{1,8}",
        author in "[a-z0-9]{1,10}",
        subject in "urn:note:[a-z0-9]{1,8}",
        value in "[a-zA-Z0-9 ]{0,24}",
    ) {
        let (event_id, vk, bytes) =
            build_signed_bytes(&sk_bytes, graph_bytes, &ns, &author, &subject, &value);
        prop_assert!(is_joined_record(&event_id, &bytes));
        prop_assert_eq!(check_join(&event_id, &vk, &graph_bytes, &bytes), Ok(()));
    }

    #[test]
    fn prop_wrong_event_id_refused_as_event_id_mismatch(
        sk_bytes in any::<[u8; 32]>(),
        graph_bytes in any::<[u8; 32]>(),
        wrong_event_id in any::<[u8; 32]>(),
    ) {
        let (event_id, vk, bytes) = build_signed_bytes(
            &sk_bytes,
            graph_bytes,
            "ns/notes",
            "alice",
            "urn:note:1",
            "hello",
        );
        prop_assume!(wrong_event_id != event_id);
        // Body still decodes as a record envelope, so it claims the join
        prop_assert!(is_joined_record(&wrong_event_id, &bytes));
        prop_assert_eq!(
            check_join(&wrong_event_id, &vk, &graph_bytes, &bytes),
            Err(JoinRefusal::EventIdMismatch)
        );
    }

    #[test]
    fn prop_wrong_object_id_refused_as_object_mismatch(
        sk_bytes in any::<[u8; 32]>(),
        graph_bytes in any::<[u8; 32]>(),
        wrong_object_id in any::<[u8; 32]>(),
    ) {
        prop_assume!(wrong_object_id != graph_bytes);
        let (event_id, vk, bytes) = build_signed_bytes(
            &sk_bytes,
            graph_bytes,
            "ns/notes",
            "alice",
            "urn:note:2",
            "payload",
        );
        prop_assert_eq!(
            check_join(&event_id, &vk, &wrong_object_id, &bytes),
            Err(JoinRefusal::ObjectMismatch)
        );
    }

    #[test]
    fn prop_wrong_signer_refused_as_signer_mismatch(
        sk_bytes in any::<[u8; 32]>(),
        other_sk_bytes in any::<[u8; 32]>(),
        graph_bytes in any::<[u8; 32]>(),
    ) {
        let (event_id, vk, bytes) = build_signed_bytes(
            &sk_bytes,
            graph_bytes,
            "ns/notes",
            "alice",
            "urn:note:3",
            "signed",
        );
        let other_vk = SigningKey::from_bytes(&other_sk_bytes)
            .verifying_key()
            .to_bytes();
        prop_assume!(other_vk != vk);
        prop_assert_eq!(
            check_join(&event_id, &other_vk, &graph_bytes, &bytes),
            Err(JoinRefusal::SignerMismatch)
        );
    }

    #[test]
    fn prop_non_envelope_body_claims_only_via_digest_and_refuses_body_not_envelope(
        suffix in prop::collection::vec(any::<u8>(), 0..48),
        wrong_event_id in any::<[u8; 32]>(),
        vk in any::<[u8; 32]>(),
        graph_bytes in any::<[u8; 32]>(),
    ) {
        let mut body = b"NOT-A-RECORD-ENVELOPE:".to_vec();
        body.extend_from_slice(&suffix);
        let digest = *blake3::hash(&body).as_bytes();
        prop_assume!(wrong_event_id != digest);

        prop_assert!(is_joined_record(&digest, &body));
        prop_assert_eq!(
            check_join(&digest, &vk, &graph_bytes, &body),
            Err(JoinRefusal::BodyNotEnvelope)
        );

        prop_assert!(!is_joined_record(&wrong_event_id, &body));
        prop_assert_eq!(
            check_join(&wrong_event_id, &vk, &graph_bytes, &body),
            Err(JoinRefusal::EventIdMismatch)
        );
    }
}
