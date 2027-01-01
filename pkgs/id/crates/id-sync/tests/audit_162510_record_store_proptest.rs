//! Property-based audit tests for `id_sync::federation::record_store` codecs.
//!
//! Produced by Run 204 (`Gemini 22:47:44 id-sync audit`, seed `4a9114c60457a244`).
//! Refs #12492, Refs #12232, Refs #4406, Refs #25105.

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

fn bytes32_strategy() -> impl Strategy<Value = [u8; 32]> {
    any::<u8>().prop_map(|b| [b; 32])
}

fn bytes64_strategy() -> impl Strategy<Value = [u8; 64]> {
    any::<u8>().prop_map(|b| [b; 64])
}

fn ingress_path_strategy() -> impl Strategy<Value = IngressPath> {
    prop_oneof![
        Just(IngressPath::Local),
        Just(IngressPath::Loopback),
        Just(IngressPath::Internal),
        Just(IngressPath::Hosted),
        Just(IngressPath::Remote),
    ]
}

fn short_string_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9._/-]{0,24}"
}

fn envelope_strategy() -> impl Strategy<Value = Envelope> {
    (
        short_string_strategy(),
        bytes32_strategy(),
        prop::option::of(bytes64_strategy()),
        short_string_strategy(),
        prop::collection::vec(any::<u8>(), 0..64),
        bytes32_strategy(),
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
        bytes32_strategy(),
        bytes32_strategy(),
        prop::collection::vec(bytes32_strategy(), 0..3),
        prop::option::of(bytes32_strategy()),
        short_string_strategy(),
        bytes32_strategy(),
        ingress_path_strategy(),
        short_string_strategy(),
        short_string_strategy(),
        any::<u64>(),
        bytes32_strategy(),
        any::<u64>(),
    )
        .prop_map(
            |(
                event_id,
                object_id,
                mut parents,
                resolves,
                signer,
                verifying_key,
                path,
                source,
                scope,
                issued_at,
                body_digest,
                body_len,
            )| {
                parents.sort_unstable();
                parents.dedup();
                VersionRef {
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
                }
            },
        )
}

fn report_status_strategy() -> impl Strategy<Value = ReportStatus> {
    prop_oneof![
        Just(ReportStatus::Open),
        (bytes32_strategy(), any::<u64>()).prop_map(|(by, at)| ReportStatus::Resolved { by, at }),
        bytes32_strategy().prop_map(|by| ReportStatus::Superseded { by }),
    ]
}

fn stored_report_strategy() -> impl Strategy<Value = StoredReport> {
    (
        bytes32_strategy(),
        prop::collection::vec(version_ref_strategy(), 0..3),
        prop::collection::vec(bytes32_strategy(), 0..3),
        prop::collection::vec(short_string_strategy(), 0..3),
        bytes32_strategy(),
        any::<u64>(),
        any::<u64>(),
        prop::option::of(bytes32_strategy()),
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
    #[test]
    fn prop_envelope_encode_decode_roundtrip_and_tamper_rejected(
        env in envelope_strategy(),
        trailing in prop::collection::vec(any::<u8>(), 1..8),
    ) {
        let encoded = encode_envelope(&env);
        let decoded = decode_envelope(&encoded).unwrap();
        prop_assert_eq!(&decoded, &env);

        // Trailing bytes are rejected.
        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&trailing);
        prop_assert!(matches!(
            decode_envelope(&with_trailing),
            Err(RecordStoreError::Decode(_))
        ));

        // Truncated bytes are rejected.
        prop_assert!(matches!(
            decode_envelope(&encoded[..encoded.len() - 1]),
            Err(RecordStoreError::Decode(_))
        ));

        // Corrupted domain prefix is rejected.
        let mut bad_domain = encoded.clone();
        bad_domain[0] ^= 0xff;
        prop_assert!(matches!(
            decode_envelope(&bad_domain),
            Err(RecordStoreError::Decode(_))
        ));

        // Corrupted declared payload digest is rejected.
        let mut bad_env = env;
        bad_env.payload_digest[0] ^= 0x01;
        let bad_encoded = encode_envelope(&bad_env);
        prop_assert!(matches!(
            decode_envelope(&bad_encoded),
            Err(RecordStoreError::Decode("envelope payload digest"))
        ));
    }

    #[test]
    fn prop_version_record_encode_decode_roundtrip_and_corruption_rejected(
        envelope in envelope_strategy(),
        path in ingress_path_strategy(),
        source in short_string_strategy(),
        admitted_at in any::<u64>(),
        extra_byte in any::<u8>(),
    ) {
        let record = VersionRecord {
            envelope,
            path,
            source,
            admitted_at,
        };
        let encoded = record.encode();
        let decoded = VersionRecord::decode(&encoded).unwrap();
        prop_assert_eq!(&decoded, &record);

        let mut with_extra = encoded.clone();
        with_extra.push(extra_byte);
        prop_assert!(matches!(
            VersionRecord::decode(&with_extra),
            Err(RecordStoreError::Decode(_))
        ));

        prop_assert!(matches!(
            VersionRecord::decode(&encoded[..encoded.len() - 1]),
            Err(RecordStoreError::Decode(_))
        ));

        let mut bad_domain = encoded;
        bad_domain[0] ^= 0xaa;
        prop_assert!(matches!(
            VersionRecord::decode(&bad_domain),
            Err(RecordStoreError::Decode(_))
        ));
    }

    #[test]
    fn prop_stored_report_encode_decode_roundtrip_across_all_statuses(
        stored in stored_report_strategy(),
        extra_byte in any::<u8>(),
    ) {
        let encoded = encode_stored_report(&stored);
        let decoded = decode_stored_report(&encoded).unwrap();
        prop_assert_eq!(&decoded, &stored);

        let mut with_extra = encoded.clone();
        with_extra.push(extra_byte);
        prop_assert!(matches!(
            decode_stored_report(&with_extra),
            Err(RecordStoreError::Decode(_))
        ));

        prop_assert!(matches!(
            decode_stored_report(&encoded[..encoded.len() - 1]),
            Err(RecordStoreError::Decode(_))
        ));
    }

    #[test]
    fn prop_arbitrary_bytes_never_panic_record_store_decoders(
        raw in prop::collection::vec(any::<u8>(), 0..256),
    ) {
        let _ = decode_envelope(&raw);
        let _ = VersionRecord::decode(&raw);
        let _ = decode_stored_report(&raw);
    }
}
