//! Property-based tests for [`id_sync::federation::record_store`] codecs
//! (Run 216 audit, Refs #12492 #12232).
//!
//! Covers:
//! - [`encode_envelope`] / [`decode_envelope`] exact round-trip across signed
//!   and unsigned envelopes, arbitrary UTF-8 strings, and arbitrary payloads;
//! - Digest tamper rejection, truncation rejection, trailing-byte rejection,
//!   and domain-prefix corruption rejection in [`decode_envelope`];
//! - [`VersionRecord::encode`] / [`VersionRecord::decode`] exact round-trip
//!   across all five [`IngressPath`] variants, plus truncation and trailing-byte
//!   rejection;
//! - [`encode_stored_report`] / [`decode_stored_report`] exact round-trip
//!   across [`ReportStatus::Open`], [`ReportStatus::Resolved`], and
//!   [`ReportStatus::Superseded`], arbitrary [`ConflictReport`] payloads, and
//!   truncation/trailing-byte rejection.

use id_sync::federation::record_store::{
    RecordStoreError, VersionRecord, decode_envelope, decode_stored_report, encode_envelope,
    encode_stored_report,
};
use id_sync::federation::slices::b07_conflict_report::{
    ConflictReport, ReportStatus, StoredReport, VersionRef,
};
use id_sync::federation::slices::b32_ingest_gate::{Envelope, IngressPath, payload_digest};
use proptest::prelude::*;

fn sig64_strategy() -> impl Strategy<Value = [u8; 64]> {
    (any::<[u8; 32]>(), any::<[u8; 32]>()).prop_map(|(hi, lo)| {
        let mut out = [0u8; 64];
        out[..32].copy_from_slice(&hi);
        out[32..].copy_from_slice(&lo);
        out
    })
}

fn ingress_path_strategy() -> impl Strategy<Value = IngressPath> {
    prop::sample::select(&IngressPath::ALL[..])
}

fn envelope_strategy() -> impl Strategy<Value = Envelope> {
    (
        "[a-zA-Z0-9._-]{0,24}",
        any::<[u8; 32]>(),
        prop::option::of(sig64_strategy()),
        "[a-zA-Z0-9/:._-]{0,24}",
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
        (
            any::<[u8; 32]>(),
            any::<[u8; 32]>(),
            prop::collection::vec(any::<[u8; 32]>(), 0..=3),
            prop::option::of(any::<[u8; 32]>()),
            "[a-z0-9_-]{0,16}",
            any::<[u8; 32]>(),
        ),
        (
            ingress_path_strategy(),
            "[a-z0-9_-]{0,16}",
            "[a-z0-9/:_-]{0,16}",
            any::<u64>(),
            any::<[u8; 32]>(),
            any::<u64>(),
        ),
    )
        .prop_map(
            |(
                (event_id, object_id, parents, resolves, signer, verifying_key),
                (path, source, scope, issued_at, body_digest, body_len),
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
        prop::collection::vec("[a-z0-9/:_-]{0,16}", 0..=3),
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
    #![proptest_config(ProptestConfig { cases: 128, ..ProptestConfig::default() })]

    /// `encode_envelope` and `decode_envelope` round-trip losslessly, and any
    /// truncation, trailing byte, or domain-byte flip returns `RecordStoreError::Decode`.
    #[test]
    fn envelope_codec_round_trips_and_rejects_corruption(
        env in envelope_strategy(),
        trailing in prop::collection::vec(any::<u8>(), 1..=8),
    ) {
        let encoded = encode_envelope(&env);
        let Ok(decoded) = decode_envelope(&encoded) else {
            return Err(TestCaseError::fail("valid encoded envelope failed to decode"));
        };
        prop_assert_eq!(decoded, env);

        // Trailing bytes must be rejected.
        let mut with_tail = encoded.clone();
        with_tail.extend_from_slice(&trailing);
        prop_assert!(matches!(
            decode_envelope(&with_tail),
            Err(RecordStoreError::Decode(_))
        ));

        // Any proper prefix must be rejected.
        if !encoded.is_empty() {
            let truncated = &encoded[..encoded.len() - 1];
            prop_assert!(matches!(
                decode_envelope(truncated),
                Err(RecordStoreError::Decode(_))
            ));

            // Flipping the first domain byte must be rejected.
            let mut bad_domain = encoded;
            bad_domain[0] ^= 0xFF;
            prop_assert!(matches!(
                decode_envelope(&bad_domain),
                Err(RecordStoreError::Decode(_))
            ));
        }
    }

    /// `decode_envelope` refuses any envelope whose declared `payload_digest`
    /// does not match `payload_digest(&payload)`.
    #[test]
    fn envelope_codec_rejects_mismatched_payload_digest(
        mut env in envelope_strategy(),
        flip_idx in 0usize..32,
        mask in 1u8..=u8::MAX,
    ) {
        env.payload_digest[flip_idx] ^= mask;
        let encoded = encode_envelope(&env);
        prop_assert!(matches!(
            decode_envelope(&encoded),
            Err(RecordStoreError::Decode("envelope payload digest"))
        ));
    }

    /// `VersionRecord::encode` and `VersionRecord::decode` round-trip across
    /// all five `IngressPath` variants and reject truncation or trailing bytes.
    #[test]
    fn version_record_codec_round_trips_and_rejects_framing_errors(
        envelope in envelope_strategy(),
        path in ingress_path_strategy(),
        source in "[a-zA-Z0-9._:/-]{0,32}",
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
        let Ok(decoded) = VersionRecord::decode(&encoded) else {
            return Err(TestCaseError::fail("valid VersionRecord failed to decode"));
        };
        prop_assert_eq!(decoded, record);

        let mut with_tail = encoded.clone();
        with_tail.push(extra_byte);
        prop_assert!(matches!(
            VersionRecord::decode(&with_tail),
            Err(RecordStoreError::Decode(_))
        ));

        if !encoded.is_empty() {
            prop_assert!(matches!(
                VersionRecord::decode(&encoded[..encoded.len() - 1]),
                Err(RecordStoreError::Decode(_))
            ));
        }
    }

    /// `encode_stored_report` and `decode_stored_report` round-trip across all
    /// `ReportStatus` variants and reject truncation, trailing bytes, and
    /// domain corruption.
    #[test]
    fn stored_report_codec_round_trips_and_rejects_corruption(
        stored in stored_report_strategy(),
        extra_byte in any::<u8>(),
    ) {
        let encoded = encode_stored_report(&stored);
        let Ok(decoded) = decode_stored_report(&encoded) else {
            return Err(TestCaseError::fail("valid StoredReport failed to decode"));
        };
        prop_assert_eq!(decoded, stored);

        let mut with_tail = encoded.clone();
        with_tail.push(extra_byte);
        prop_assert!(matches!(
            decode_stored_report(&with_tail),
            Err(RecordStoreError::Decode(_))
        ));

        if !encoded.is_empty() {
            prop_assert!(matches!(
                decode_stored_report(&encoded[..encoded.len() - 1]),
                Err(RecordStoreError::Decode(_))
            ));

            let mut bad_domain = encoded;
            bad_domain[0] ^= 0x01;
            prop_assert!(matches!(
                decode_stored_report(&bad_domain),
                Err(RecordStoreError::Decode(_))
            ));
        }
    }

    /// Arbitrary random byte buffers never panic any of the three public decoders.
    #[test]
    fn decoders_never_panic_on_arbitrary_bytes(raw in prop::collection::vec(any::<u8>(), 0..=256)) {
        let _ = decode_envelope(&raw);
        let _ = VersionRecord::decode(&raw);
        let _ = decode_stored_report(&raw);
    }
}
