#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::missing_panics_doc,
    missing_docs
)]
//! Property-based tests for `id_sync::federation::record_store` canonical binary
//! codecs: `encode_envelope`/`decode_envelope`, `VersionRecord::encode`/`decode`,
//! and `encode_stored_report`/`decode_stored_report`, including truncation,
//! trailing-byte, digest-mismatch, and domain-corruption error paths.

use id_sync::federation::record_store::{
    VersionRecord, decode_envelope, decode_stored_report, encode_envelope, encode_stored_report,
};
use id_sync::federation::slices::b07_conflict_report::{
    ConflictReport, ReportStatus, StoredReport, VersionRef,
};
use id_sync::federation::slices::b32_ingest_gate::{Envelope, IngressPath, payload_digest};
use proptest::prelude::*;

fn arb_sig64() -> impl Strategy<Value = [u8; 64]> {
    prop::collection::vec(any::<u8>(), 64).prop_map(|bytes| {
        let mut out = [0u8; 64];
        out.copy_from_slice(&bytes);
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

fn arb_valid_envelope() -> impl Strategy<Value = Envelope> {
    (
        r"[a-z0-9_\-]{0,24}",
        any::<[u8; 32]>(),
        prop::option::of(arb_sig64()),
        r"[a-z0-9:/_\-]{0,24}",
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

fn arb_version_ref() -> impl Strategy<Value = VersionRef> {
    (
        any::<[u8; 32]>(),
        any::<[u8; 32]>(),
        prop::collection::vec(any::<[u8; 32]>(), 0..=3),
        prop::option::of(any::<[u8; 32]>()),
        r"[a-z0-9_\-]{1,16}",
        any::<[u8; 32]>(),
        arb_ingress_path(),
        r"[a-z0-9_\-]{0,16}",
        r"[a-z0-9:/_\-]{1,16}",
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
        (any::<[u8; 32]>(), any::<u64>())
            .prop_map(|(by, at)| ReportStatus::Resolved { by, at }),
        any::<[u8; 32]>().prop_map(|by| ReportStatus::Superseded { by }),
    ]
}

fn arb_stored_report() -> impl Strategy<Value = StoredReport> {
    (
        any::<[u8; 32]>(),
        prop::collection::vec(arb_version_ref(), 0..=3),
        prop::collection::vec(any::<[u8; 32]>(), 0..=3),
        prop::collection::vec(r"[a-z0-9:/_\-]{1,16}", 0..=3),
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
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn envelope_codec_roundtrip_and_error_paths(
        env in arb_valid_envelope(),
        trailing in any::<u8>(),
        flip_byte in 0usize..32,
        flip_mask in 1u8..=255,
    ) {
        let encoded = encode_envelope(&env);
        let decoded = decode_envelope(&encoded)
            .map_err(|err| TestCaseError::fail(format!("decode_envelope failed: {err}")))?;
        prop_assert_eq!(decoded, env.clone());

        // Trailing bytes are rejected by Cursor::finish.
        let mut with_trailing = encoded.clone();
        with_trailing.push(trailing);
        prop_assert!(decode_envelope(&with_trailing).is_err());

        // Truncated buffer is rejected.
        let truncated = &encoded[..encoded.len().saturating_sub(1)];
        prop_assert!(decode_envelope(truncated).is_err());

        // Corrupted domain prefix is rejected.
        let mut bad_domain = encoded;
        bad_domain[0] ^= 0xff;
        prop_assert!(decode_envelope(&bad_domain).is_err());

        // Mismatched payload_digest is rejected on decode.
        let mut tampered_env = env;
        tampered_env.payload_digest[flip_byte] ^= flip_mask;
        let bad_digest_bytes = encode_envelope(&tampered_env);
        prop_assert!(decode_envelope(&bad_digest_bytes).is_err());
    }

    #[test]
    fn version_record_roundtrip_and_corruption_rejected(
        envelope in arb_valid_envelope(),
        path in arb_ingress_path(),
        source in r"[a-z0-9_\-]{0,24}",
        admitted_at in any::<u64>(),
        trailing in any::<u8>(),
    ) {
        let record = VersionRecord {
            envelope,
            path,
            source,
            admitted_at,
        };
        let encoded = record.encode();
        let decoded = VersionRecord::decode(&encoded)
            .map_err(|err| TestCaseError::fail(format!("VersionRecord::decode failed: {err}")))?;
        prop_assert_eq!(decoded, record);

        // Trailing bytes are rejected.
        let mut with_trailing = encoded.clone();
        with_trailing.push(trailing);
        prop_assert!(VersionRecord::decode(&with_trailing).is_err());

        // Truncated buffer is rejected.
        let truncated = &encoded[..encoded.len().saturating_sub(1)];
        prop_assert!(VersionRecord::decode(truncated).is_err());

        // Corrupted domain prefix is rejected.
        let mut bad_domain = encoded;
        bad_domain[0] ^= 0x55;
        prop_assert!(VersionRecord::decode(&bad_domain).is_err());
    }

    #[test]
    fn stored_report_roundtrip_and_corruption_rejected(
        stored in arb_stored_report(),
        trailing in any::<u8>(),
        bad_status_tag in 3u8..=255,
    ) {
        let encoded = encode_stored_report(&stored);
        let decoded = decode_stored_report(&encoded)
            .map_err(|err| TestCaseError::fail(format!("decode_stored_report failed: {err}")))?;
        prop_assert_eq!(decoded, stored);

        // Trailing bytes are rejected.
        let mut with_trailing = encoded.clone();
        with_trailing.push(trailing);
        prop_assert!(decode_stored_report(&with_trailing).is_err());

        // Truncated buffer is rejected.
        let truncated = &encoded[..encoded.len().saturating_sub(1)];
        prop_assert!(decode_stored_report(truncated).is_err());

        // Invalid status tag immediately after the report-record domain prefix is rejected.
        let domain_len = b"id-sync/record-store-report/v1".len();
        if encoded.len() > domain_len {
            let mut bad_tag = encoded;
            bad_tag[domain_len] = bad_status_tag;
            prop_assert!(decode_stored_report(&bad_tag).is_err());
        }
    }
}
