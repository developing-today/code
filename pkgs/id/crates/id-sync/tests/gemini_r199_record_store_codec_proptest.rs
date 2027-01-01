//! Property-based tests for `id_sync::federation::record_store` canonical
//! binary codecs (`encode_envelope`/`decode_envelope`, `VersionRecord`, and
//! `encode_stored_report`/`decode_stored_report`) (Run 199, Refs #12492, Refs #12232).

use id_sync::federation::record_store::{
    VersionRecord, decode_envelope, decode_stored_report, encode_envelope, encode_stored_report,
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

fn signature_strategy() -> impl Strategy<Value = Option<[u8; 64]>> {
    prop::option::of((any::<[u8; 32]>(), any::<[u8; 32]>()).prop_map(|(a, b)| {
        let mut sig = [0u8; 64];
        sig[..32].copy_from_slice(&a);
        sig[32..].copy_from_slice(&b);
        sig
    }))
}

fn envelope_strategy() -> impl Strategy<Value = Envelope> {
    (
        "[a-zA-Z0-9_-]{0,24}",
        any::<[u8; 32]>(),
        signature_strategy(),
        "[a-zA-Z0-9._/-]{0,24}",
        prop::collection::vec(any::<u8>(), 0..64),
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

fn report_status_strategy() -> impl Strategy<Value = ReportStatus> {
    prop_oneof![
        Just(ReportStatus::Open),
        (any::<[u8; 32]>(), any::<u64>()).prop_map(|(by, at)| ReportStatus::Resolved { by, at }),
        any::<[u8; 32]>().prop_map(|by| ReportStatus::Superseded { by }),
    ]
}

fn version_ref_strategy() -> impl Strategy<Value = VersionRef> {
    (
        any::<[u8; 32]>(),
        any::<[u8; 32]>(),
        prop::collection::vec(any::<[u8; 32]>(), 0..3),
        prop::option::of(any::<[u8; 32]>()),
        "[a-z0-9_-]{1,12}",
        any::<[u8; 32]>(),
        ingress_path_strategy(),
        "[a-z0-9_-]{1,12}",
        "[a-z0-9._-]{1,12}",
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

proptest! {
    #[test]
    fn envelope_codec_roundtrips_and_rejects_trailing_truncation_and_digest_tamper(
        env in envelope_strategy(),
        extra_byte in any::<u8>(),
    ) {
        let encoded = encode_envelope(&env);
        let decoded = decode_envelope(&encoded)
            .map_err(|e| TestCaseError::fail(format!("decode_envelope failed: {e}")))?;
        prop_assert_eq!(decoded, env);

        // Trailing bytes must be rejected.
        let mut with_trailing = encoded.clone();
        with_trailing.push(extra_byte);
        prop_assert!(decode_envelope(&with_trailing).is_err());

        // Truncated input must be rejected.
        if !encoded.is_empty() {
            prop_assert!(decode_envelope(&encoded[..encoded.len() - 1]).is_err());
        }

        // Wrong domain prefix must be rejected.
        let mut bad_domain = encoded.clone();
        bad_domain[0] ^= 0xFF;
        prop_assert!(decode_envelope(&bad_domain).is_err());

        // Tampered payload digest (last 40..72 bytes before event_id + issued_at) must fail digest check.
        let mut bad_digest = encoded;
        let digest_pos = bad_digest.len() - 8 - 32 - 1;
        bad_digest[digest_pos] ^= 0xFF;
        prop_assert!(decode_envelope(&bad_digest).is_err());
    }

    #[test]
    fn version_record_codec_roundtrips_and_rejects_corruption(
        envelope in envelope_strategy(),
        path in ingress_path_strategy(),
        source in "[a-zA-Z0-9._:-]{0,32}",
        admitted_at in any::<u64>(),
    ) {
        let record = VersionRecord {
            envelope,
            path,
            source,
            admitted_at,
        };
        let encoded = record.encode();
        let decoded = VersionRecord::decode(&encoded)
            .map_err(|e| TestCaseError::fail(format!("VersionRecord::decode failed: {e}")))?;
        prop_assert_eq!(decoded, record);

        // Truncated and extended encodings must be rejected.
        prop_assert!(VersionRecord::decode(&encoded[..encoded.len() - 1]).is_err());
        let mut extended = encoded.clone();
        extended.push(0);
        prop_assert!(VersionRecord::decode(&extended).is_err());

        // Corrupted domain byte must be rejected.
        let mut bad_domain = encoded;
        bad_domain[0] ^= 0x01;
        prop_assert!(VersionRecord::decode(&bad_domain).is_err());
    }

    #[test]
    fn stored_report_codec_roundtrips_across_all_statuses_and_rejects_corruption(
        status in report_status_strategy(),
        object_id in any::<[u8; 32]>(),
        versions in prop::collection::vec(version_ref_strategy(), 0..3),
        base in prop::collection::vec(any::<[u8; 32]>(), 0..3),
        scopes in prop::collection::vec("[a-z0-9._-]{1,12}", 0..3),
        policy_digest in any::<[u8; 32]>(),
        detected_at in any::<u64>(),
        expires_at in any::<u64>(),
        supersedes in prop::option::of(any::<[u8; 32]>()),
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
        let decoded = decode_stored_report(&encoded)
            .map_err(|e| TestCaseError::fail(format!("decode_stored_report failed: {e}")))?;
        prop_assert_eq!(decoded, stored);

        // Truncation, trailing bytes, and invalid status tag must be rejected.
        prop_assert!(decode_stored_report(&encoded[..encoded.len() - 1]).is_err());
        let mut extended = encoded.clone();
        extended.push(1);
        prop_assert!(decode_stored_report(&extended).is_err());

        // Domain prefix is "id-sync/record-store-report/v1" (30 bytes); byte 30 is the status tag.
        let mut bad_tag = encoded;
        bad_tag[30] = 99;
        prop_assert!(decode_stored_report(&bad_tag).is_err());
    }
}
