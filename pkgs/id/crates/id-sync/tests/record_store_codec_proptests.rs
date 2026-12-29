//! Property-based tests for [`id_sync::federation::record_store`] canonical
//! binary codecs.
//!
//! Covers `encode_envelope`/`decode_envelope`, `VersionRecord::encode`/`decode`,
//! and `encode_stored_report`/`decode_stored_report` round-trips, payload digest
//! verification, truncation refusal, trailing-byte refusal, and single-bit
//! tamper rejection.
//!
//! ABI drift audit (2026-12-26): pure Rust canonical binary codec property
//! tests for `id_sync::federation::record_store` with no FFI exports or Roc
//! platform ABI surface (verified against `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, and
//! `pkgs/id/examples/roc-stdio/platform.roc`).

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
        any::<String>(),
        any::<[u8; 32]>(),
        prop::option::of(prop::array::uniform32(any::<u8>())),
        prop::option::of(prop::array::uniform32(any::<u8>())),
        any::<String>(),
        prop::collection::vec(any::<u8>(), 0..128),
        any::<[u8; 32]>(),
        any::<u64>(),
    )
        .prop_map(
            |(signer, verifying_key, sig_hi, sig_lo, scope, payload, event_id, issued_at)| {
                let signature = match (sig_hi, sig_lo) {
                    (Some(hi), Some(lo)) => {
                        let mut sig = [0u8; 64];
                        sig[..32].copy_from_slice(&hi);
                        sig[32..].copy_from_slice(&lo);
                        Some(sig)
                    }
                    _ => None,
                };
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
        any::<String>(),
        any::<[u8; 32]>(),
        arb_ingress_path(),
        any::<String>(),
        any::<String>(),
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

fn arb_stored_report() -> impl Strategy<Value = StoredReport> {
    (
        any::<[u8; 32]>(),
        prop::collection::vec(arb_version_ref(), 0..3),
        prop::collection::vec(any::<[u8; 32]>(), 0..3),
        prop::collection::vec(any::<String>(), 0..3),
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
        env in arb_envelope(),
        extra in prop::collection::vec(any::<u8>(), 1..=12),
        trunc_pick in any::<usize>(),
    ) {
        let bytes = encode_envelope(&env);
        let decoded = decode_envelope(&bytes).expect("encoded envelope must decode");
        prop_assert_eq!(&decoded, &env);

        // Trailing bytes must be rejected.
        let mut with_extra = bytes.clone();
        with_extra.extend_from_slice(&extra);
        prop_assert!(matches!(
            decode_envelope(&with_extra),
            Err(RecordStoreError::Decode(_))
        ));

        // Any strict prefix (truncation) must be rejected.
        let cut = trunc_pick % bytes.len();
        prop_assert!(matches!(
            decode_envelope(&bytes[..cut]),
            Err(RecordStoreError::Decode(_))
        ));

        // Tampering with declared payload digest must fail digest check.
        let mut bad_digest = env.clone();
        bad_digest.payload_digest[0] ^= 0xFF;
        let bad_bytes = encode_envelope(&bad_digest);
        prop_assert!(matches!(
            decode_envelope(&bad_bytes),
            Err(RecordStoreError::Decode(_))
        ));
    }

    #[test]
    fn version_record_codec_roundtrip_and_refusals(
        env in arb_envelope(),
        path in arb_ingress_path(),
        source in any::<String>(),
        admitted_at in any::<u64>(),
        extra in prop::collection::vec(any::<u8>(), 1..=8),
    ) {
        let rec = VersionRecord {
            envelope: env,
            path,
            source,
            admitted_at,
        };
        let bytes = rec.encode();
        let decoded = VersionRecord::decode(&bytes).expect("encoded version record must decode");
        prop_assert_eq!(&decoded, &rec);

        // Trailing bytes must fail decode.
        let mut with_extra = bytes.clone();
        with_extra.extend_from_slice(&extra);
        prop_assert!(matches!(
            VersionRecord::decode(&with_extra),
            Err(RecordStoreError::Decode(_))
        ));

        // Domain corruption must fail decode.
        let mut bad_domain = bytes;
        bad_domain[0] ^= 0x01;
        prop_assert!(matches!(
            VersionRecord::decode(&bad_domain),
            Err(RecordStoreError::Decode(_))
        ));
    }

    #[test]
    fn stored_report_codec_roundtrip_and_refusals(
        stored in arb_stored_report(),
        extra in prop::collection::vec(any::<u8>(), 1..=8),
        trunc_pick in any::<usize>(),
    ) {
        let bytes = encode_stored_report(&stored);
        let decoded = decode_stored_report(&bytes).expect("encoded stored report must decode");
        prop_assert_eq!(&decoded, &stored);

        // Trailing bytes must be rejected.
        let mut with_extra = bytes.clone();
        with_extra.extend_from_slice(&extra);
        prop_assert!(matches!(
            decode_stored_report(&with_extra),
            Err(RecordStoreError::Decode(_))
        ));

        // Truncated bytes must be rejected.
        let cut = trunc_pick % bytes.len();
        prop_assert!(matches!(
            decode_stored_report(&bytes[..cut]),
            Err(RecordStoreError::Decode(_))
        ));
    }
}
