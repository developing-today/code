//! Property-based tests for `id_sync::federation::record_store` wire codecs.
//!
//! Covers canonical `encode_envelope`/`decode_envelope` and
//! `encode_stored_report`/`decode_stored_report` round-trips, byte-for-byte
//! re-encoding determinism, strict truncation and trailing-byte rejection,
//! and panic-free decoding of arbitrary byte slices.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::federation::record_store::{
    RecordStoreError, decode_envelope, decode_stored_report, encode_envelope, encode_stored_report,
};
use id_sync::federation::slices::b07_conflict_report::{
    ConflictReport, ReportStatus, StoredReport, VersionRef,
};
use id_sync::federation::slices::b32_ingest_gate::{Envelope, IngressPath, payload_digest};
use proptest::prelude::*;

fn arb_id32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_opt_sig() -> impl Strategy<Value = Option<[u8; 64]>> {
    prop_oneof![
        Just(None),
        (arb_id32(), arb_id32()).prop_map(|(a, b)| {
            let mut s = [0u8; 64];
            s[..32].copy_from_slice(&a);
            s[32..].copy_from_slice(&b);
            Some(s)
        }),
    ]
}

fn arb_ingress() -> impl Strategy<Value = IngressPath> {
    prop_oneof![
        Just(IngressPath::Local),
        Just(IngressPath::Loopback),
        Just(IngressPath::Internal),
        Just(IngressPath::Hosted),
        Just(IngressPath::Remote),
    ]
}

fn arb_str() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._:/-]{0,20}"
}

fn arb_envelope() -> impl Strategy<Value = Envelope> {
    (
        arb_str(),
        arb_id32(),
        arb_opt_sig(),
        arb_str(),
        prop::collection::vec(any::<u8>(), 0..=96),
        arb_id32(),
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
        arb_id32(),
        arb_id32(),
        prop::collection::vec(arb_id32(), 0..=3),
        prop::option::of(arb_id32()),
        arb_str(),
        arb_id32(),
        arb_ingress(),
        arb_str(),
        arb_str(),
        any::<u64>(),
        arb_id32(),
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
        (arb_id32(), any::<u64>()).prop_map(|(by, at)| ReportStatus::Resolved { by, at }),
        arb_id32().prop_map(|by| ReportStatus::Superseded { by }),
    ]
}

fn arb_stored_report() -> impl Strategy<Value = StoredReport> {
    (
        arb_id32(),
        prop::collection::vec(arb_version_ref(), 0..=3),
        prop::collection::vec(arb_id32(), 0..=3),
        prop::collection::vec(arb_str(), 0..=3),
        arb_id32(),
        any::<u64>(),
        any::<u64>(),
        prop::option::of(arb_id32()),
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
    fn envelope_codec_round_trips_deterministically_and_rejects_framing_errors(
        env in arb_envelope(),
        suffix in prop::collection::vec(any::<u8>(), 1..=16),
        cut_pct in 0usize..100usize,
    ) {
        let encoded = encode_envelope(&env);
        let decoded = decode_envelope(&encoded).unwrap();
        prop_assert_eq!(&decoded, &env);
        prop_assert_eq!(encode_envelope(&decoded), encoded.clone());

        let cut = ((encoded.len() * cut_pct) / 100).min(encoded.len().saturating_sub(1));
        prop_assert!(matches!(
            decode_envelope(&encoded[..cut]),
            Err(RecordStoreError::Decode(_))
        ));

        let mut with_trailing = encoded;
        with_trailing.extend_from_slice(&suffix);
        prop_assert!(matches!(
            decode_envelope(&with_trailing),
            Err(RecordStoreError::Decode(_))
        ));
    }

    #[test]
    fn stored_report_codec_round_trips_deterministically_and_rejects_framing_errors(
        stored in arb_stored_report(),
        suffix in prop::collection::vec(any::<u8>(), 1..=16),
        cut_pct in 0usize..100usize,
    ) {
        let encoded = encode_stored_report(&stored);
        let decoded = decode_stored_report(&encoded).unwrap();
        prop_assert_eq!(&decoded, &stored);
        prop_assert_eq!(encode_stored_report(&decoded), encoded.clone());

        let cut = ((encoded.len() * cut_pct) / 100).min(encoded.len().saturating_sub(1));
        prop_assert!(matches!(
            decode_stored_report(&encoded[..cut]),
            Err(RecordStoreError::Decode(_))
        ));

        let mut with_trailing = encoded;
        with_trailing.extend_from_slice(&suffix);
        prop_assert!(matches!(
            decode_stored_report(&with_trailing),
            Err(RecordStoreError::Decode(_))
        ));
    }

    #[test]
    fn record_store_decoders_never_panic_on_arbitrary_bytes(
        raw in prop::collection::vec(any::<u8>(), 0..=512),
    ) {
        let _ = decode_envelope(&raw);
        let _ = decode_stored_report(&raw);
    }
}
