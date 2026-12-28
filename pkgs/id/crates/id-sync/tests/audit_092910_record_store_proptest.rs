//! Property-based tests for `id_sync::federation::record_store` canonical
//! binary codecs (`encode_envelope`/`decode_envelope`, `VersionRecord`,
//! `encode_stored_report`/`decode_stored_report`)
//! (Run 77 audit, seed `de3e5234e7e2bda1`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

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
        "[a-zA-Z0-9._-]{0,24}",
        any::<[u8; 32]>(),
        prop::option::of(prop::collection::vec(any::<u8>(), 64..=64)),
        "[a-zA-Z0-9/_-]{0,24}",
        prop::collection::vec(any::<u8>(), 0..96),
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

fn arb_version_ref() -> impl Strategy<Value = VersionRef> {
    (
        any::<[u8; 32]>(),
        any::<[u8; 32]>(),
        prop::collection::vec(any::<[u8; 32]>(), 0..3),
        prop::option::of(any::<[u8; 32]>()),
        "[a-zA-Z0-9._-]{0,16}",
        any::<[u8; 32]>(),
        arb_ingress_path(),
        "[a-zA-Z0-9._-]{0,16}",
        "[a-zA-Z0-9/_-]{0,16}",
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
        prop::collection::vec("[a-zA-Z0-9/_-]{0,16}", 0..3),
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
    fn prop_envelope_encode_decode_roundtrip_and_tamper_detection(env in arb_envelope()) {
        let encoded = encode_envelope(&env);
        let decoded = decode_envelope(&encoded).unwrap();
        prop_assert_eq!(decoded, env.clone());

        // Truncating any prefix fails closed.
        if !encoded.is_empty() {
            let truncated = &encoded[..encoded.len() - 1];
            prop_assert!(matches!(decode_envelope(truncated), Err(RecordStoreError::Decode(_))));
        }

        // Trailing bytes fail closed.
        let mut with_trailing = encoded.clone();
        with_trailing.push(0xAA);
        prop_assert!(matches!(decode_envelope(&with_trailing), Err(RecordStoreError::Decode(_))));

        // Corrupting the declared payload digest fails closed.
        let mut bad_digest_env = env;
        bad_digest_env.payload_digest[0] ^= 0xFF;
        let bad_encoded = encode_envelope(&bad_digest_env);
        prop_assert!(matches!(decode_envelope(&bad_encoded), Err(RecordStoreError::Decode(_))));
    }

    #[test]
    fn prop_version_record_encode_decode_roundtrip(
        envelope in arb_envelope(),
        path in arb_ingress_path(),
        source in "[a-zA-Z0-9._:/-]{0,32}",
        admitted_at in any::<u64>(),
    ) {
        let record = VersionRecord {
            envelope,
            path,
            source,
            admitted_at,
        };
        let encoded = record.encode();
        let decoded = VersionRecord::decode(&encoded).unwrap();
        prop_assert_eq!(decoded, record);

        // Flipping domain prefix byte fails closed.
        let mut flipped = encoded.clone();
        flipped[0] ^= 0xFF;
        prop_assert!(matches!(VersionRecord::decode(&flipped), Err(RecordStoreError::Decode(_))));

        // Appending trailing byte fails closed.
        let mut trailing = encoded;
        trailing.push(0x01);
        prop_assert!(matches!(VersionRecord::decode(&trailing), Err(RecordStoreError::Decode(_))));
    }

    #[test]
    fn prop_stored_report_encode_decode_roundtrip(stored in arb_stored_report()) {
        let encoded = encode_stored_report(&stored);
        let decoded = decode_stored_report(&encoded).unwrap();
        prop_assert_eq!(decoded, stored);

        let mut trailing = encoded;
        trailing.push(0x42);
        prop_assert!(matches!(decode_stored_report(&trailing), Err(RecordStoreError::Decode(_))));
    }

    #[test]
    fn prop_record_store_decoders_never_panic_on_arbitrary_bytes(
        bytes in prop::collection::vec(any::<u8>(), 0..256),
    ) {
        let _ = decode_envelope(&bytes);
        let _ = VersionRecord::decode(&bytes);
        let _ = decode_stored_report(&bytes);
    }
}
