#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for `id_sync::federation::record_store` codecs (Run 109).
//!
//! Covers canonical binary round-trips for `encode_envelope`/`decode_envelope`,
//! `VersionRecord::encode`/`decode`, and `encode_stored_report`/`decode_stored_report`,
//! strict payload-digest mismatch rejection, invalid tag / truncation / trailing-byte
//! / domain corruption refusal, and panic-freedom on arbitrary fuzz byte slices.

use id_sync::federation::record_store::{
    RecordStoreError, VersionRecord, decode_envelope, decode_stored_report, encode_envelope,
    encode_stored_report,
};
use id_sync::federation::slices::b07_conflict_report::{
    ConflictReport, ReportStatus, StoredReport, VersionRef,
};
use id_sync::federation::slices::b32_ingest_gate::{Envelope, IngressPath, payload_digest};
use proptest::prelude::*;

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_bytes64() -> impl Strategy<Value = [u8; 64]> {
    (
        prop::array::uniform32(any::<u8>()),
        prop::array::uniform32(any::<u8>()),
    )
        .prop_map(|(lo, hi)| {
            let mut out = [0u8; 64];
            out[..32].copy_from_slice(&lo);
            out[32..].copy_from_slice(&hi);
            out
        })
}

fn arb_ingress_path() -> impl Strategy<Value = IngressPath> {
    prop_oneof![
        Just(IngressPath::Local),
        Just(IngressPath::Loopback),
        Just(IngressPath::Internal),
        Just(IngressPath::Hosted),
        Just(IngressPath::Remote),
    ]
}

fn arb_envelope() -> impl Strategy<Value = Envelope> {
    (
        ".{0,32}",
        arb_bytes32(),
        prop::option::of(arb_bytes64()),
        ".{0,32}",
        prop::collection::vec(any::<u8>(), 0..96),
        arb_bytes32(),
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
        arb_bytes32(),
        arb_bytes32(),
        prop::collection::vec(arb_bytes32(), 0..4),
        prop::option::of(arb_bytes32()),
        ".{0,24}",
        arb_bytes32(),
        arb_ingress_path(),
        ".{0,24}",
        ".{0,24}",
        any::<u64>(),
        arb_bytes32(),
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
        (arb_bytes32(), any::<u64>()).prop_map(|(by, at)| ReportStatus::Resolved { by, at }),
        arb_bytes32().prop_map(|by| ReportStatus::Superseded { by }),
    ]
}

fn arb_stored_report() -> impl Strategy<Value = StoredReport> {
    (
        arb_bytes32(),
        prop::collection::vec(arb_version_ref(), 0..3),
        prop::collection::vec(arb_bytes32(), 0..3),
        prop::collection::vec(".{0,24}", 0..3),
        arb_bytes32(),
        any::<u64>(),
        any::<u64>(),
        prop::option::of(arb_bytes32()),
        arb_report_status(),
    )
        .prop_map(
            |(
                object_id,
                versions,
                base,
                scopes,
                policy_digest,
                detected_at,
                expires_at,
                supersedes,
                status,
            )| StoredReport {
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
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn envelope_codec_roundtrip_and_tamper_rejection(
        envelope in arb_envelope(),
        trailing in prop::collection::vec(any::<u8>(), 1..16),
        flip_mask in 1u8..=u8::MAX,
    ) {
        let encoded = encode_envelope(&envelope);
        let decoded = decode_envelope(&encoded).unwrap();
        prop_assert_eq!(decoded, envelope.clone());

        // Trailing bytes rejected
        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&trailing);
        prop_assert!(matches!(
            decode_envelope(&with_trailing),
            Err(RecordStoreError::Decode(_))
        ));

        // Truncation rejected
        for cut in [0usize, 1, encoded.len() / 2, encoded.len() - 1] {
            prop_assert!(matches!(
                decode_envelope(&encoded[..cut]),
                Err(RecordStoreError::Decode(_))
            ));
        }

        // Domain corruption rejected
        let mut bad_domain = encoded.clone();
        bad_domain[0] ^= flip_mask;
        prop_assert!(matches!(
            decode_envelope(&bad_domain),
            Err(RecordStoreError::Decode(_))
        ));

        // Payload digest mismatch rejected with exact diagnostic label
        let mut mismatched = envelope;
        mismatched.payload_digest[0] ^= flip_mask;
        let bad_digest_bytes = encode_envelope(&mismatched);
        prop_assert!(matches!(
            decode_envelope(&bad_digest_bytes),
            Err(RecordStoreError::Decode("envelope payload digest"))
        ));
    }

    #[test]
    fn version_record_codec_roundtrip_and_corruption_rejection(
        envelope in arb_envelope(),
        path in arb_ingress_path(),
        source in ".{0,32}",
        admitted_at in any::<u64>(),
        trailing in prop::collection::vec(any::<u8>(), 1..16),
        flip_mask in 1u8..=u8::MAX,
    ) {
        let record = VersionRecord {
            envelope,
            path,
            source,
            admitted_at,
        };
        let encoded = record.encode();
        let decoded = VersionRecord::decode(&encoded).unwrap();
        prop_assert_eq!(decoded, record);

        // Trailing bytes rejected
        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&trailing);
        prop_assert!(matches!(
            VersionRecord::decode(&with_trailing),
            Err(RecordStoreError::Decode(_))
        ));

        // Truncation rejected
        for cut in [0usize, encoded.len() / 2, encoded.len() - 1] {
            prop_assert!(matches!(
                VersionRecord::decode(&encoded[..cut]),
                Err(RecordStoreError::Decode(_))
            ));
        }

        // Domain corruption rejected
        let mut bad_domain = encoded;
        bad_domain[0] ^= flip_mask;
        prop_assert!(matches!(
            VersionRecord::decode(&bad_domain),
            Err(RecordStoreError::Decode(_))
        ));
    }

    #[test]
    fn stored_report_codec_roundtrip_and_corruption_rejection(
        stored in arb_stored_report(),
        trailing in prop::collection::vec(any::<u8>(), 1..16),
        bad_status_tag in 3u8..=u8::MAX,
    ) {
        let encoded = encode_stored_report(&stored);
        let decoded = decode_stored_report(&encoded).unwrap();
        prop_assert_eq!(decoded, stored);

        // Trailing bytes rejected
        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&trailing);
        prop_assert!(matches!(
            decode_stored_report(&with_trailing),
            Err(RecordStoreError::Decode(_))
        ));

        // Truncation rejected
        for cut in [0usize, encoded.len() / 2, encoded.len() - 1] {
            prop_assert!(matches!(
                decode_stored_report(&encoded[..cut]),
                Err(RecordStoreError::Decode(_))
            ));
        }

        // Invalid status tag immediately after 31-byte REPORT_RECORD_DOMAIN rejected
        let status_offset = b"id-sync/record-store-report/v1".len();
        let mut bad_status = encoded;
        bad_status[status_offset] = bad_status_tag;
        prop_assert!(matches!(
            decode_stored_report(&bad_status),
            Err(RecordStoreError::Decode(_))
        ));
    }

    #[test]
    fn arbitrary_bytes_never_panic_any_record_store_decoder(
        raw in prop::collection::vec(any::<u8>(), 0..256),
    ) {
        let _ = decode_envelope(&raw);
        let _ = VersionRecord::decode(&raw);
        let _ = decode_stored_report(&raw);
    }
}
