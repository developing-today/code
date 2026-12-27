//! Property-based audit suite for `id_sync::federation::record_store` codecs
//! (Refs #4406, #25105).
//!
//! Covers canonical encode/decode round-trips and fail-closed rejection for
//! `encode_envelope`/`decode_envelope`, `VersionRecord::encode`/`decode`, and
//! `encode_stored_report`/`decode_stored_report` across all `IngressPath` and
//! `ReportStatus` variants.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::federation::record_store::{
    RecordStoreError, VersionRecord, decode_envelope, decode_stored_report, encode_envelope,
    encode_stored_report,
};
use id_sync::federation::slices::b07_conflict_report::{
    ConflictReport, ReportStatus, StoredReport, VersionRef,
};
use id_sync::federation::slices::b32_ingest_gate::{Envelope, IngressPath, payload_digest};
use proptest::prelude::*;

fn arb_ingress_path() -> impl Strategy<Value = IngressPath> {
    prop::sample::select(IngressPath::ALL.to_vec())
}

fn arb_sig64() -> impl Strategy<Value = [u8; 64]> {
    (any::<[u8; 32]>(), any::<[u8; 32]>()).prop_map(|(a, b)| {
        let mut out = [0_u8; 64];
        out[..32].copy_from_slice(&a);
        out[32..].copy_from_slice(&b);
        out
    })
}

fn arb_envelope() -> impl Strategy<Value = Envelope> {
    (
        "[a-z0-9._-]{0,20}",
        any::<[u8; 32]>(),
        prop::option::of(arb_sig64()),
        "[a-z0-9._/-]{0,24}",
        prop::collection::vec(any::<u8>(), 0..=96),
        any::<[u8; 32]>(),
        any::<u64>(),
    )
        .prop_map(
            |(signer, verifying_key, signature, scope, payload, event_id, issued_at)| {
                let digest = payload_digest(&payload);
                Envelope {
                    signer,
                    verifying_key,
                    signature,
                    scope,
                    payload,
                    payload_digest: digest,
                    event_id,
                    issued_at,
                }
            },
        )
}

fn arb_version_ref() -> impl Strategy<Value = VersionRef> {
    (
        any::<[u8; 32]>(),
        any::<[u8; 32]>(),
        prop::collection::vec(any::<[u8; 32]>(), 0..4),
        prop::option::of(any::<[u8; 32]>()),
        "[a-z0-9._-]{1,16}",
        any::<[u8; 32]>(),
        arb_ingress_path(),
        "[a-z0-9._-]{1,16}",
        "[a-z0-9._/-]{1,16}",
        any::<u64>(),
        any::<[u8; 32]>(),
        any::<u64>(),
    )
        .prop_map(
            |(
                event_id,
                object_id,
                parents,
                resolves,
                signer,
                verifying_key,
                path,
                source,
                scope,
                issued_at,
                body_digest,
                body_len,
            )| VersionRef {
                event_id,
                object_id,
                parents,
                resolves,
                signer,
                verifying_key,
                path,
                source,
                scope,
                issued_at,
                body_digest,
                body_len,
            },
        )
}

fn arb_report_status() -> impl Strategy<Value = ReportStatus> {
    prop_oneof![
        Just(ReportStatus::Open),
        (any::<[u8; 32]>(), any::<u64>()).prop_map(|(by, at)| ReportStatus::Resolved { by, at }),
        any::<[u8; 32]>().prop_map(|by| ReportStatus::Superseded { by }),
    ]
}

proptest! {
    #[test]
    fn envelope_encode_decode_roundtrip_and_fail_closed_checks(
        envelope in arb_envelope(),
        extra in prop::collection::vec(any::<u8>(), 1..6),
        xor_mask in 1_u8..=u8::MAX,
    ) {
        let encoded = encode_envelope(&envelope);
        let decoded = decode_envelope(&encoded).expect("canonical envelope decodes");
        prop_assert_eq!(decoded, envelope.clone());

        // Trailing bytes rejected.
        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&extra);
        prop_assert!(matches!(
            decode_envelope(&with_trailing),
            Err(RecordStoreError::Decode(_))
        ));

        // Truncated bytes rejected.
        prop_assert!(matches!(
            decode_envelope(&encoded[..encoded.len() - 1]),
            Err(RecordStoreError::Decode(_))
        ));

        // Corrupted domain prefix rejected.
        let mut bad_domain = encoded;
        bad_domain[0] ^= xor_mask;
        prop_assert!(matches!(
            decode_envelope(&bad_domain),
            Err(RecordStoreError::Decode(_))
        ));

        // Mismatched declared payload digest rejected.
        let mut bad_digest_env = envelope;
        bad_digest_env.payload_digest[0] ^= xor_mask;
        let bad_digest_wire = encode_envelope(&bad_digest_env);
        prop_assert!(matches!(
            decode_envelope(&bad_digest_wire),
            Err(RecordStoreError::Decode("envelope payload digest"))
        ));
    }

    #[test]
    fn version_record_encode_decode_roundtrip_and_fail_closed_checks(
        envelope in arb_envelope(),
        path in arb_ingress_path(),
        source in "[a-z0-9._-]{0,24}",
        admitted_at in any::<u64>(),
        extra in prop::collection::vec(any::<u8>(), 1..6),
        xor_mask in 1_u8..=u8::MAX,
    ) {
        let record = VersionRecord {
            envelope,
            path,
            source,
            admitted_at,
        };
        let encoded = record.encode();
        let decoded = VersionRecord::decode(&encoded).expect("canonical version record decodes");
        prop_assert_eq!(decoded, record);

        // Trailing bytes rejected.
        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&extra);
        prop_assert!(matches!(
            VersionRecord::decode(&with_trailing),
            Err(RecordStoreError::Decode(_))
        ));

        // Truncated buffer rejected.
        prop_assert!(matches!(
            VersionRecord::decode(&encoded[..encoded.len() - 1]),
            Err(RecordStoreError::Decode(_))
        ));

        // Corrupted domain prefix rejected.
        let mut bad_domain = encoded;
        bad_domain[0] ^= xor_mask;
        prop_assert!(matches!(
            VersionRecord::decode(&bad_domain),
            Err(RecordStoreError::Decode(_))
        ));
    }

    #[test]
    fn stored_report_encode_decode_roundtrip_across_statuses(
        object_id in any::<[u8; 32]>(),
        versions in prop::collection::vec(arb_version_ref(), 0..4),
        base in prop::collection::vec(any::<[u8; 32]>(), 0..4),
        scopes in prop::collection::vec("[a-z0-9._/-]{1,16}", 0..4),
        policy_digest in any::<[u8; 32]>(),
        detected_at in any::<u64>(),
        expires_at in any::<u64>(),
        supersedes in prop::option::of(any::<[u8; 32]>()),
        status in arb_report_status(),
        extra in prop::collection::vec(any::<u8>(), 1..6),
        bad_status in 3_u8..=u8::MAX,
    ) {
        let stored = StoredReport {
            report: ConflictReport {
                object_id,
                versions,
                base,
                scopes,
                policy_digest,
                detected_at,
                expires_at,
                supersedes,
            },
            status,
        };
        let encoded = encode_stored_report(&stored);
        let decoded = decode_stored_report(&encoded).expect("canonical stored report decodes");
        prop_assert_eq!(decoded, stored);

        // Trailing bytes rejected.
        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&extra);
        prop_assert!(matches!(
            decode_stored_report(&with_trailing),
            Err(RecordStoreError::Decode(_))
        ));

        // Truncated buffer rejected.
        prop_assert!(matches!(
            decode_stored_report(&encoded[..encoded.len() - 1]),
            Err(RecordStoreError::Decode(_))
        ));

        // Invalid status tag right after REPORT_RECORD_DOMAIN rejected.
        let domain_len = b"id-sync/record-store-report/v1".len();
        let mut bad_tag = encoded;
        bad_tag[domain_len] = bad_status;
        prop_assert!(matches!(
            decode_stored_report(&bad_tag),
            Err(RecordStoreError::Decode("report record"))
        ));
    }
}
