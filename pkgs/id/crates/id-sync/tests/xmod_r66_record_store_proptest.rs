//! Property-based audit suite for `id_sync::federation::record_store` (Run 66, Refs #4406).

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
        "[a-zA-Z0-9._-]{0,32}",
        any::<[u8; 32]>(),
        prop::option::of(any::<[u8; 64]>()),
        "[a-zA-Z0-9:/_-]{0,32}",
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

fn arb_version_ref() -> impl Strategy<Value = VersionRef> {
    (
        any::<[u8; 32]>(),
        any::<[u8; 32]>(),
        prop::collection::vec(any::<[u8; 32]>(), 0..=3),
        prop::option::of(any::<[u8; 32]>()),
        "[a-zA-Z0-9._-]{0,24}",
        any::<[u8; 32]>(),
        arb_ingress_path(),
        "[a-zA-Z0-9._-]{0,24}",
        "[a-zA-Z0-9:/_-]{0,24}",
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
        prop::collection::vec(arb_version_ref(), 0..=3),
        prop::collection::vec(any::<[u8; 32]>(), 0..=3),
        prop::collection::vec("[a-zA-Z0-9:/_-]{0,24}", 0..=3),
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
    fn encode_decode_envelope_roundtrips(env in arb_envelope()) {
        let encoded = encode_envelope(&env);
        let decoded = decode_envelope(&encoded);
        prop_assert!(decoded.is_ok(), "envelope decode failed: {decoded:?}");
        if let Ok(got) = decoded {
            prop_assert_eq!(got, env);
        }
    }

    #[test]
    fn decode_envelope_rejects_mismatched_digest_truncation_and_trailing(
        mut env in arb_envelope(),
        flip_idx in 0usize..32,
        suffix in prop::collection::vec(any::<u8>(), 1..=8),
    ) {
        let valid = encode_envelope(&env);
        for cut in [0usize, 1, valid.len() / 2, valid.len().saturating_sub(1)] {
            if cut < valid.len() {
                prop_assert!(matches!(
                    decode_envelope(&valid[..cut]),
                    Err(RecordStoreError::Decode(_))
                ));
            }
        }
        let mut with_trailing = valid;
        with_trailing.extend_from_slice(&suffix);
        prop_assert!(matches!(
            decode_envelope(&with_trailing),
            Err(RecordStoreError::Decode(_))
        ));

        env.payload_digest[flip_idx] ^= 0xff;
        let bad = encode_envelope(&env);
        prop_assert!(matches!(
            decode_envelope(&bad),
            Err(RecordStoreError::Decode("envelope payload digest"))
        ));
    }

    #[test]
    fn version_record_encode_decode_roundtrips_and_rejects_corruption(
        envelope in arb_envelope(),
        path in arb_ingress_path(),
        source in "[a-zA-Z0-9._:-]{0,32}",
        admitted_at in any::<u64>(),
        suffix in prop::collection::vec(any::<u8>(), 1..=8),
    ) {
        let record = VersionRecord {
            envelope,
            path,
            source,
            admitted_at,
        };
        let encoded = record.encode();
        let decoded = VersionRecord::decode(&encoded);
        prop_assert!(decoded.is_ok(), "version record decode failed: {decoded:?}");
        if let Ok(got) = decoded {
            prop_assert_eq!(got, record);
        }

        let mut bad_domain = encoded.clone();
        bad_domain[0] ^= 0x01;
        prop_assert!(matches!(
            VersionRecord::decode(&bad_domain),
            Err(RecordStoreError::Decode(_))
        ));

        let mut trailing = encoded;
        trailing.extend_from_slice(&suffix);
        prop_assert!(matches!(
            VersionRecord::decode(&trailing),
            Err(RecordStoreError::Decode(_))
        ));
    }

    #[test]
    fn stored_report_encode_decode_roundtrips_and_rejects_invalid_status(
        stored in arb_stored_report(),
        bad_status in 3u8..=255u8,
        suffix in prop::collection::vec(any::<u8>(), 1..=8),
    ) {
        let encoded = encode_stored_report(&stored);
        let decoded = decode_stored_report(&encoded);
        prop_assert!(decoded.is_ok(), "stored report decode failed: {decoded:?}");
        if let Ok(got) = decoded {
            prop_assert_eq!(got, stored);
        }

        let status_offset = b"id-sync/record-store-report/v1".len();
        let mut mutated = encoded.clone();
        mutated[status_offset] = bad_status;
        prop_assert!(matches!(
            decode_stored_report(&mutated),
            Err(RecordStoreError::Decode(_))
        ));

        if !encoded.is_empty() {
            prop_assert!(matches!(
                decode_stored_report(&encoded[..encoded.len().saturating_sub(1)]),
                Err(RecordStoreError::Decode(_))
            ));
        }

        let mut trailing = encoded;
        trailing.extend_from_slice(&suffix);
        prop_assert!(matches!(
            decode_stored_report(&trailing),
            Err(RecordStoreError::Decode(_))
        ));
    }

    #[test]
    fn decoders_never_panic_on_arbitrary_bytes(raw in prop::collection::vec(any::<u8>(), 0..=256)) {
        let _ = decode_envelope(&raw);
        let _ = VersionRecord::decode(&raw);
        let _ = decode_stored_report(&raw);
    }
}
