//! Property-based audit tests for `id_sync::federation::record_store` (Run 197).
//!
//! Covers canonical `Envelope`, `VersionRecord`, and `StoredReport` encoding
//! and decoding round-trips, payload-digest integrity verification, domain
//! separation, truncation/trailing-byte refusal, and invalid tag rejection
//! (Refs #12232, #12492, #4406, #25105).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::federation::record_store::{
    RecordStoreError, VersionRecord, decode_envelope, decode_stored_report, encode_envelope,
    encode_stored_report,
};
use id_sync::federation::slices::b07_conflict_report::{
    ConflictReport, ReportStatus, StoredReport, VersionRef,
};
use id_sync::federation::slices::b32_ingest_gate::{Envelope, IngressPath, payload_digest};
use proptest::prelude::*;

fn ingress_path_strategy() -> impl Strategy<Value = IngressPath> {
    prop_oneof![
        Just(IngressPath::Local),
        Just(IngressPath::Loopback),
        Just(IngressPath::Internal),
        Just(IngressPath::Hosted),
        Just(IngressPath::Remote),
    ]
}

fn envelope_strategy() -> impl Strategy<Value = Envelope> {
    (
        "[a-z0-9._-]{1,20}",
        any::<[u8; 32]>(),
        prop::option::of(any::<[u8; 64]>()),
        "[a-z0-9:/_-]{1,24}",
        prop::collection::vec(any::<u8>(), 0..=64),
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

fn version_ref_strategy() -> impl Strategy<Value = VersionRef> {
    (
        any::<[u8; 32]>(),
        any::<[u8; 32]>(),
        prop::collection::vec(any::<[u8; 32]>(), 0..=3),
        prop::option::of(any::<[u8; 32]>()),
        "[a-z0-9_-]{1,16}",
        any::<[u8; 32]>(),
        ingress_path_strategy(),
        "[a-z0-9_-]{1,16}",
        "[a-z0-9:/_-]{1,16}",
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

fn report_status_strategy() -> impl Strategy<Value = ReportStatus> {
    prop_oneof![
        Just(ReportStatus::Open),
        (any::<[u8; 32]>(), any::<u64>()).prop_map(|(by, at)| ReportStatus::Resolved { by, at }),
        any::<[u8; 32]>().prop_map(|by| ReportStatus::Superseded { by }),
    ]
}

fn stored_report_strategy() -> impl Strategy<Value = StoredReport> {
    (
        any::<[u8; 32]>(),
        prop::collection::vec(version_ref_strategy(), 1..=3),
        prop::collection::vec(any::<[u8; 32]>(), 0..=2),
        prop::collection::vec("[a-z0-9_-]{1,12}", 0..=3),
        any::<[u8; 32]>(),
        any::<u64>(),
        any::<u64>(),
        prop::option::of(any::<[u8; 32]>()),
        report_status_strategy(),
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
    #![proptest_config(ProptestConfig { cases: 96, ..ProptestConfig::default() })]

    #[test]
    fn prop_envelope_encode_decode_roundtrip_and_tamper_rejection(
        env in envelope_strategy(),
        trailing in prop::collection::vec(any::<u8>(), 1..=8),
    ) {
        let encoded = encode_envelope(&env);
        let decoded = decode_envelope(&encoded).expect("valid envelope decodes");
        prop_assert_eq!(&decoded, &env);

        // Trailing bytes are rejected.
        let mut trailed = encoded.clone();
        trailed.extend_from_slice(&trailing);
        prop_assert!(matches!(
            decode_envelope(&trailed),
            Err(RecordStoreError::Decode("envelope"))
        ));

        // Truncated bytes are rejected.
        let truncated = &encoded[..encoded.len() - 1];
        prop_assert!(matches!(
            decode_envelope(truncated),
            Err(RecordStoreError::Decode("envelope"))
        ));

        // Mismatched payload_digest is rejected even if wire framing is valid.
        let mut bad_digest_env = env;
        bad_digest_env.payload_digest[0] ^= 0xFF;
        let bad_bytes = encode_envelope(&bad_digest_env);
        prop_assert!(matches!(
            decode_envelope(&bad_bytes),
            Err(RecordStoreError::Decode("envelope payload digest"))
        ));
    }

    #[test]
    fn prop_version_record_roundtrip_domain_isolation_and_truncation(
        envelope in envelope_strategy(),
        path in ingress_path_strategy(),
        source in "[a-z0-9._-]{1,24}",
        admitted_at in any::<u64>(),
    ) {
        let record = VersionRecord {
            envelope,
            path,
            source,
            admitted_at,
        };
        let encoded = record.encode();
        let decoded = VersionRecord::decode(&encoded).expect("valid version record decodes");
        prop_assert_eq!(&decoded, &record);

        // Cross-domain: raw envelope bytes never decode as a VersionRecord.
        let raw_env = encode_envelope(&record.envelope);
        prop_assert!(matches!(
            VersionRecord::decode(&raw_env),
            Err(RecordStoreError::Decode("version record"))
        ));

        // Trailing byte rejected.
        let mut trailed = encoded.clone();
        trailed.push(0x00);
        prop_assert!(matches!(
            VersionRecord::decode(&trailed),
            Err(RecordStoreError::Decode("version record"))
        ));

        // Truncated byte rejected.
        prop_assert!(matches!(
            VersionRecord::decode(&encoded[..encoded.len() - 1]),
            Err(RecordStoreError::Decode("version record"))
        ));
    }

    #[test]
    fn prop_stored_report_encode_decode_roundtrip_and_invalid_status_tag(
        stored in stored_report_strategy(),
        bad_tag in 3u8..=255u8,
    ) {
        let encoded = encode_stored_report(&stored);
        let decoded = decode_stored_report(&encoded).expect("valid stored report decodes");
        prop_assert_eq!(&decoded, &stored);

        // Trailing byte rejected.
        let mut trailed = encoded.clone();
        trailed.push(0x42);
        prop_assert!(matches!(
            decode_stored_report(&trailed),
            Err(RecordStoreError::Decode("report record"))
        ));

        // Truncated bytes rejected.
        prop_assert!(matches!(
            decode_stored_report(&encoded[..encoded.len() - 1]),
            Err(RecordStoreError::Decode(_))
        ));

        // Corrupting the status tag right after the 29-byte REPORT_RECORD_DOMAIN prefix.
        let domain_len = b"id-sync/record-store-report/v1".len();
        let mut bad_status = encoded;
        bad_status[domain_len] = bad_tag;
        prop_assert!(matches!(
            decode_stored_report(&bad_status),
            Err(RecordStoreError::Decode("report record"))
        ));
    }
}
