//! Cross-module property tests for `id_sync::federation::record_store` canonical
//! persistence codecs (`Envelope`, `VersionRecord`, `StoredReport`)
//! (run 20261226-130522, Refs #12492, Refs #12232).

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
        "[a-z0-9._-]{0,32}",
        any::<[u8; 32]>(),
        prop::option::of(prop::collection::vec(any::<u8>(), 64..=64)),
        "[a-z0-9._:/-]{0,32}",
        prop::collection::vec(any::<u8>(), 0..=96),
        any::<[u8; 32]>(),
        any::<u64>(),
    )
        .prop_map(
            |(signer, verifying_key, sig_vec, scope, payload, event_id, issued_at)| {
                let signature = sig_vec.map(|v| {
                    let mut arr = [0_u8; 64];
                    arr.copy_from_slice(&v);
                    arr
                });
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
        "[a-z0-9._-]{0,24}",
        any::<[u8; 32]>(),
        ingress_path_strategy(),
        "[a-z0-9._-]{0,24}",
        "[a-z0-9._:/-]{0,24}",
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
        prop::collection::vec(version_ref_strategy(), 0..=3),
        prop::collection::vec(any::<[u8; 32]>(), 0..=3),
        prop::collection::vec("[a-z0-9._:/-]{0,20}", 0..=3),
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
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_envelope_encode_decode_roundtrip_and_determinism(
        env in envelope_strategy(),
    ) {
        let bytes_a = encode_envelope(&env);
        let bytes_b = encode_envelope(&env);
        prop_assert_eq!(&bytes_a, &bytes_b);

        let decoded = decode_envelope(&bytes_a).unwrap();
        prop_assert_eq!(decoded, env);
    }

    #[test]
    fn prop_envelope_decode_rejects_truncation_trailing_and_digest_tamper(
        env in envelope_strategy(),
        cut in 1_usize..=16_usize,
        trailing in prop::collection::vec(any::<u8>(), 1..=8),
        digest_byte_idx in 0_usize..32_usize,
    ) {
        let encoded = encode_envelope(&env);
        let cut_len = encoded.len().saturating_sub(cut);
        prop_assert!(matches!(
            decode_envelope(&encoded[..cut_len]),
            Err(RecordStoreError::Decode(_))
        ));

        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&trailing);
        prop_assert!(matches!(
            decode_envelope(&with_trailing),
            Err(RecordStoreError::Decode(_))
        ));

        // The last 72 bytes of an encoded envelope are:
        // payload_digest (32) || event_id (32) || issued_at (8).
        let digest_start = encoded.len() - 72;
        let mut tampered = encoded;
        tampered[digest_start + digest_byte_idx] ^= 0x01;
        prop_assert!(matches!(
            decode_envelope(&tampered),
            Err(RecordStoreError::Decode("envelope payload digest"))
        ));
    }

    #[test]
    fn prop_version_record_encode_decode_roundtrip_all_ingress_paths(
        envelope in envelope_strategy(),
        path in ingress_path_strategy(),
        source in "[a-z0-9._:/-]{0,40}",
        admitted_at in any::<u64>(),
    ) {
        let record = VersionRecord {
            envelope,
            path,
            source,
            admitted_at,
        };
        let bytes_a = record.encode();
        let bytes_b = record.encode();
        prop_assert_eq!(&bytes_a, &bytes_b);

        let decoded = VersionRecord::decode(&bytes_a).unwrap();
        prop_assert_eq!(decoded, record);
    }

    #[test]
    fn prop_version_record_rejects_cross_domain_and_corrupt_bytes(
        envelope in envelope_strategy(),
        path in ingress_path_strategy(),
        source in "[a-z0-9._-]{0,24}",
        admitted_at in any::<u64>(),
        trailing in prop::collection::vec(any::<u8>(), 1..=6),
    ) {
        let env_bytes = encode_envelope(&envelope);
        prop_assert!(matches!(
            VersionRecord::decode(&env_bytes),
            Err(RecordStoreError::Decode("version record"))
        ));

        let record = VersionRecord {
            envelope,
            path,
            source,
            admitted_at,
        };
        let mut extended = record.encode();
        extended.extend_from_slice(&trailing);
        prop_assert!(matches!(
            VersionRecord::decode(&extended),
            Err(RecordStoreError::Decode(_))
        ));
    }

    #[test]
    fn prop_stored_report_encode_decode_roundtrip_all_statuses(
        stored in stored_report_strategy(),
    ) {
        let bytes_a = encode_stored_report(&stored);
        let bytes_b = encode_stored_report(&stored);
        prop_assert_eq!(&bytes_a, &bytes_b);

        let decoded = decode_stored_report(&bytes_a).unwrap();
        prop_assert_eq!(decoded, stored);
    }

    #[test]
    fn prop_stored_report_rejects_truncation_trailing_and_domain_mismatch(
        stored in stored_report_strategy(),
        cut in 1_usize..=16_usize,
        trailing in prop::collection::vec(any::<u8>(), 1..=8),
    ) {
        let encoded = encode_stored_report(&stored);
        let cut_len = encoded.len().saturating_sub(cut);
        prop_assert!(matches!(
            decode_stored_report(&encoded[..cut_len]),
            Err(RecordStoreError::Decode(_))
        ));

        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&trailing);
        prop_assert!(matches!(
            decode_stored_report(&with_trailing),
            Err(RecordStoreError::Decode(_))
        ));

        let mut wrong_domain = encoded;
        wrong_domain[0] ^= 0xFF;
        prop_assert!(matches!(
            decode_stored_report(&wrong_domain),
            Err(RecordStoreError::Decode("report record"))
        ));
    }

    #[test]
    fn prop_arbitrary_fuzz_bytes_never_panic_on_any_record_store_decoder(
        raw in prop::collection::vec(any::<u8>(), 0..=256),
    ) {
        prop_assert!(matches!(
            decode_envelope(&raw),
            Err(RecordStoreError::Decode(_))
        ));
        prop_assert!(matches!(
            VersionRecord::decode(&raw),
            Err(RecordStoreError::Decode(_))
        ));
        prop_assert!(matches!(
            decode_stored_report(&raw),
            Err(RecordStoreError::Decode(_))
        ));
    }
}
