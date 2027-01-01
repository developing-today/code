//! Property-based tests for `id_sync::federation::record_store` canonical
//! codecs (`encode_envelope`/`decode_envelope`, `VersionRecord`, and
//! `encode_stored_report`/`decode_stored_report`) and tamper/truncation rejection.
//!
//! Producer batch: `gemini-id-sync-audit-r183` (`Refs #12492, #12232`).

use id_sync::federation::record_store::{
    VersionRecord, decode_envelope, decode_stored_report, encode_envelope, encode_stored_report,
};
use id_sync::federation::slices::b07_conflict_report::{
    ConflictReport, ReportStatus, StoredReport, VersionRef,
};
use id_sync::federation::slices::b32_ingest_gate::{Envelope, IngressPath, payload_digest};
use proptest::prelude::*;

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
        "[a-zA-Z0-9._:-]{0,32}",
        any::<[u8; 32]>(),
        prop::option::of(any::<[u8; 64]>()),
        "[a-zA-Z0-9._/-]{0,32}",
        prop::collection::vec(any::<u8>(), 0..=128),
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

fn arb_version_record() -> impl Strategy<Value = VersionRecord> {
    (
        arb_envelope(),
        arb_ingress_path(),
        "[a-zA-Z0-9._:-]{0,32}",
        any::<u64>(),
    )
        .prop_map(|(envelope, path, source, admitted_at)| VersionRecord {
            envelope,
            path,
            source,
            admitted_at,
        })
}

fn arb_version_ref() -> impl Strategy<Value = VersionRef> {
    (
        any::<[u8; 32]>(),
        any::<[u8; 32]>(),
        prop::collection::vec(any::<[u8; 32]>(), 0..=3),
        prop::option::of(any::<[u8; 32]>()),
        "[a-zA-Z0-9._:-]{0,24}",
        any::<[u8; 32]>(),
        arb_ingress_path(),
        "[a-zA-Z0-9._:-]{0,24}",
        "[a-zA-Z0-9._/-]{0,24}",
        any::<u64>(),
        any::<[u8; 32]>(),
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

fn arb_report_status() -> impl Strategy<Value = ReportStatus> {
    prop_oneof![
        Just(ReportStatus::Open),
        (any::<[u8; 32]>(), any::<u64>()).prop_map(|(by, at)| ReportStatus::Resolved { by, at }),
        any::<[u8; 32]>().prop_map(|by| ReportStatus::Superseded { by }),
    ]
}

fn arb_stored_report() -> impl Strategy<Value = StoredReport> {
    (
        any::<[u8; 32]>(),
        prop::collection::vec(arb_version_ref(), 0..=3),
        prop::collection::vec(any::<[u8; 32]>(), 0..=3),
        prop::collection::vec("[a-zA-Z0-9._/-]{1,16}", 0..=3),
        any::<[u8; 32]>(),
        any::<u64>(),
        any::<u64>(),
        prop::option::of(any::<[u8; 32]>()),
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
    #[test]
    fn envelope_encode_decode_roundtrip_and_determinism(
        env in arb_envelope(),
    ) {
        let encoded1 = encode_envelope(&env);
        let encoded2 = encode_envelope(&env);
        prop_assert_eq!(&encoded1, &encoded2);

        let Ok(decoded) = decode_envelope(&encoded1) else {
            return Err(TestCaseError::fail("valid encoded envelope failed to decode"));
        };
        prop_assert_eq!(decoded, env);
    }

    #[test]
    fn envelope_decode_rejects_mismatched_digest_truncation_and_trailing(
        mut env in arb_envelope(),
        extra_byte in any::<u8>(),
        flip_mask in 1u8..=u8::MAX,
    ) {
        let valid_bytes = encode_envelope(&env);

        let mut trailing = valid_bytes.clone();
        trailing.push(extra_byte);
        prop_assert!(decode_envelope(&trailing).is_err());

        let truncated = &valid_bytes[..valid_bytes.len() - 1];
        prop_assert!(decode_envelope(truncated).is_err());

        let mut bad_domain = valid_bytes;
        bad_domain[0] ^= flip_mask;
        prop_assert!(decode_envelope(&bad_domain).is_err());

        env.payload_digest[0] ^= flip_mask;
        let mismatched = encode_envelope(&env);
        prop_assert!(decode_envelope(&mismatched).is_err());
    }

    #[test]
    fn version_record_encode_decode_roundtrip_and_tamper_rejection(
        record in arb_version_record(),
        extra_byte in any::<u8>(),
        flip_mask in 1u8..=u8::MAX,
    ) {
        let bytes = record.encode();
        let Ok(decoded) = VersionRecord::decode(&bytes) else {
            return Err(TestCaseError::fail("valid VersionRecord failed to decode"));
        };
        prop_assert_eq!(decoded, record);

        let mut trailing = bytes.clone();
        trailing.push(extra_byte);
        prop_assert!(VersionRecord::decode(&trailing).is_err());

        prop_assert!(VersionRecord::decode(&bytes[..bytes.len() - 1]).is_err());

        let mut bad_domain = bytes;
        bad_domain[0] ^= flip_mask;
        prop_assert!(VersionRecord::decode(&bad_domain).is_err());
    }

    #[test]
    fn stored_report_encode_decode_roundtrip_all_statuses(
        stored in arb_stored_report(),
    ) {
        let bytes1 = encode_stored_report(&stored);
        let bytes2 = encode_stored_report(&stored);
        prop_assert_eq!(&bytes1, &bytes2);

        let Ok(decoded) = decode_stored_report(&bytes1) else {
            return Err(TestCaseError::fail("valid StoredReport failed to decode"));
        };
        prop_assert_eq!(decoded, stored);
    }

    #[test]
    fn stored_report_decode_rejects_truncation_trailing_and_bad_domain(
        stored in arb_stored_report(),
        extra_byte in any::<u8>(),
        flip_mask in 1u8..=u8::MAX,
    ) {
        let bytes = encode_stored_report(&stored);

        let mut trailing = bytes.clone();
        trailing.push(extra_byte);
        prop_assert!(decode_stored_report(&trailing).is_err());

        prop_assert!(decode_stored_report(&bytes[..bytes.len() - 1]).is_err());

        let mut bad_domain = bytes;
        bad_domain[0] ^= flip_mask;
        prop_assert!(decode_stored_report(&bad_domain).is_err());
    }
}
