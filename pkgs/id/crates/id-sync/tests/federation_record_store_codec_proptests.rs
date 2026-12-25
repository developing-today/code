//! Property-based tests for `id_sync::federation::record_store` codecs.
//!
//! Covers canonical encode/decode round-trips and malformed-input rejection
//! (truncation, trailing bytes, domain tampering, and payload digest mismatch)
//! for `Envelope`, `VersionRecord`, and `StoredReport`.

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

fn arb_opt_sig() -> impl Strategy<Value = Option<[u8; 64]>> {
    prop_oneof![
        Just(None),
        (arb_bytes32(), arb_bytes32()).prop_map(|(lo, hi)| {
            let mut sig = [0u8; 64];
            sig[..32].copy_from_slice(&lo);
            sig[32..].copy_from_slice(&hi);
            Some(sig)
        }),
    ]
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

fn arb_small_string() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._:/-]{0,24}"
}

fn arb_envelope() -> impl Strategy<Value = Envelope> {
    (
        arb_small_string(),
        arb_bytes32(),
        arb_opt_sig(),
        arb_small_string(),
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
        prop::collection::vec(arb_bytes32(), 0..3),
        prop::option::of(arb_bytes32()),
        arb_small_string(),
        arb_bytes32(),
        arb_ingress_path(),
        arb_small_string(),
        arb_small_string(),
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
        prop::collection::vec(arb_small_string(), 0..3),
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
    fn envelope_codec_roundtrips_and_rejects_digest_mismatch_truncation_or_trailing(
        env in arb_envelope(),
        extra_byte in any::<u8>(),
    ) {
        let encoded = encode_envelope(&env);
        let decoded = decode_envelope(&encoded);
        prop_assert!(matches!(decoded, Ok(ref d) if d == &env));

        // Truncation fails cleanly with Decode.
        let truncated = &encoded[..encoded.len().saturating_sub(1)];
        prop_assert!(matches!(decode_envelope(truncated), Err(RecordStoreError::Decode(_))));

        // Trailing bytes fail cleanly with Decode.
        let mut with_trailing = encoded.clone();
        with_trailing.push(extra_byte);
        prop_assert!(matches!(decode_envelope(&with_trailing), Err(RecordStoreError::Decode(_))));

        // Domain prefix tampering fails cleanly with Decode.
        let mut bad_domain = encoded;
        bad_domain[0] ^= 0xFF;
        prop_assert!(matches!(decode_envelope(&bad_domain), Err(RecordStoreError::Decode(_))));

        // Payload digest mismatch is caught during decode.
        let mut bad_digest = env;
        bad_digest.payload_digest[0] ^= 0x01;
        let bad_encoded = encode_envelope(&bad_digest);
        prop_assert!(matches!(
            decode_envelope(&bad_encoded),
            Err(RecordStoreError::Decode("envelope payload digest"))
        ));
    }

    #[test]
    fn version_record_codec_roundtrips_and_rejects_malformed_frames(
        envelope in arb_envelope(),
        path in arb_ingress_path(),
        source in arb_small_string(),
        admitted_at in any::<u64>(),
        extra_byte in any::<u8>(),
    ) {
        let rec = VersionRecord {
            envelope,
            path,
            source,
            admitted_at,
        };
        let encoded = rec.encode();
        let decoded = VersionRecord::decode(&encoded);
        prop_assert!(matches!(decoded, Ok(ref d) if d == &rec));

        let truncated = &encoded[..encoded.len().saturating_sub(1)];
        prop_assert!(matches!(VersionRecord::decode(truncated), Err(RecordStoreError::Decode(_))));

        let mut with_trailing = encoded.clone();
        with_trailing.push(extra_byte);
        prop_assert!(matches!(
            VersionRecord::decode(&with_trailing),
            Err(RecordStoreError::Decode(_))
        ));

        let mut bad_domain = encoded;
        bad_domain[0] ^= 0xFF;
        prop_assert!(matches!(VersionRecord::decode(&bad_domain), Err(RecordStoreError::Decode(_))));
    }

    #[test]
    fn stored_report_codec_roundtrips_and_rejects_malformed_frames(
        stored in arb_stored_report(),
        extra_byte in any::<u8>(),
    ) {
        let expected_id = stored.report.report_id();
        let encoded = encode_stored_report(&stored);
        let decoded = decode_stored_report(&encoded);
        prop_assert!(matches!(
            decoded,
            Ok(ref d) if d == &stored && d.report.report_id() == expected_id
        ));

        let truncated = &encoded[..encoded.len().saturating_sub(1)];
        prop_assert!(matches!(
            decode_stored_report(truncated),
            Err(RecordStoreError::Decode(_))
        ));

        let mut with_trailing = encoded.clone();
        with_trailing.push(extra_byte);
        prop_assert!(matches!(
            decode_stored_report(&with_trailing),
            Err(RecordStoreError::Decode(_))
        ));

        let mut bad_domain = encoded;
        bad_domain[0] ^= 0xFF;
        prop_assert!(matches!(
            decode_stored_report(&bad_domain),
            Err(RecordStoreError::Decode(_))
        ));
    }
}
