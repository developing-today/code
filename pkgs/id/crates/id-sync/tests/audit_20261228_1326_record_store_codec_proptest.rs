//! Property-based audit suite for `id_sync::federation::record_store` codecs
//! (`Refs #4406`, `Refs #25105`).
//!
//! Covers:
//! - Canonical `encode_envelope()` / `decode_envelope()` round-trips (both
//!   signed and unsigned envelopes) plus fail-closed rejection on truncation,
//!   trailing garbage, and domain corruption.
//! - `VersionRecord::encode()` / `decode()` round-trips across all five
//!   `IngressPath` variants plus tamper/truncation rejection.
//! - `encode_stored_report()` / `decode_stored_report()` round-trips across
//!   `ReportStatus::{Open, Resolved, Superseded}` plus tamper/truncation rejection.
//! - Panic-free arbitrary-byte decoding across all three binary codecs.

use id_sync::federation::record_store::{
    RecordStoreError, VersionRecord, decode_envelope, decode_stored_report, encode_envelope,
    encode_stored_report,
};
use id_sync::federation::slices::b07_conflict_report::{
    ConflictReport, ReportStatus, StoredReport,
};
use id_sync::federation::slices::b32_ingest_gate::{Envelope, IngressPath, payload_digest};
use proptest::prelude::*;

fn arb_ident() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9/_-]{0,16}"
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

fn arb_envelope() -> impl Strategy<Value = Envelope> {
    (
        arb_ident(),
        prop::array::uniform32(any::<u8>()),
        prop::option::of(prop::collection::vec(any::<u8>(), 64..=64)),
        arb_ident(),
        prop::collection::vec(any::<u8>(), 0..96),
        prop::array::uniform32(any::<u8>()),
        any::<u64>(),
    )
        .prop_map(
            |(signer, verifying_key, sig_vec, scope, payload, event_id, issued_at)| {
                let signature = sig_vec.and_then(|v| <[u8; 64]>::try_from(v).ok());
                let digest = payload_digest(&payload);
                Envelope {
                    signer,
                    verifying_key,
                    signature,
                    scope,
                    payload_digest: digest,
                    payload,
                    event_id,
                    issued_at,
                }
            },
        )
}

fn arb_report_status() -> impl Strategy<Value = ReportStatus> {
    prop_oneof![
        Just(ReportStatus::Open),
        (prop::array::uniform32(any::<u8>()), any::<u64>())
            .prop_map(|(by, at)| ReportStatus::Resolved { by, at }),
        prop::array::uniform32(any::<u8>()).prop_map(|by| ReportStatus::Superseded { by }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn envelope_encode_decode_roundtrip_and_tamper_rejection(
        env in arb_envelope(),
    ) {
        let bytes = encode_envelope(&env);
        let decoded = decode_envelope(&bytes);
        prop_assert!(decoded.is_ok());
        if let Ok(roundtrip) = decoded {
            prop_assert_eq!(roundtrip, env);
        }

        // Truncated buffer fails closed with RecordStoreError::Decode.
        prop_assert!(matches!(
            decode_envelope(&bytes[..bytes.len() - 1]),
            Err(RecordStoreError::Decode(_))
        ));

        // Trailing garbage fails closed with RecordStoreError::Decode.
        let mut trailed = bytes.clone();
        trailed.push(0x55);
        prop_assert!(matches!(
            decode_envelope(&trailed),
            Err(RecordStoreError::Decode(_))
        ));

        // Corrupted domain byte fails closed with RecordStoreError::Decode.
        let mut bad_dom = bytes;
        bad_dom[0] ^= 0xFF;
        prop_assert!(matches!(
            decode_envelope(&bad_dom),
            Err(RecordStoreError::Decode(_))
        ));
    }

    #[test]
    fn version_record_encode_decode_roundtrip_across_all_ingress_paths(
        envelope in arb_envelope(),
        path in arb_ingress_path(),
        source in arb_ident(),
        admitted_at in any::<u64>(),
    ) {
        let rec = VersionRecord {
            envelope,
            path,
            source,
            admitted_at,
        };
        let bytes = rec.encode();
        let decoded = VersionRecord::decode(&bytes);
        prop_assert!(decoded.is_ok());
        if let Ok(roundtrip) = decoded {
            prop_assert_eq!(roundtrip, rec);
        }

        // Truncation fails closed.
        prop_assert!(matches!(
            VersionRecord::decode(&bytes[..bytes.len() - 1]),
            Err(RecordStoreError::Decode(_))
        ));

        // Trailing byte fails closed.
        let mut trailed = bytes.clone();
        trailed.push(0x01);
        prop_assert!(matches!(
            VersionRecord::decode(&trailed),
            Err(RecordStoreError::Decode(_))
        ));

        // Domain corruption fails closed.
        let mut bad_dom = bytes;
        bad_dom[0] ^= 0xFF;
        prop_assert!(matches!(
            VersionRecord::decode(&bad_dom),
            Err(RecordStoreError::Decode(_))
        ));
    }

    #[test]
    fn stored_report_encode_decode_roundtrip_across_all_statuses(
        object_id in prop::array::uniform32(any::<u8>()),
        base in prop::collection::vec(prop::array::uniform32(any::<u8>()), 0..4),
        scopes in prop::collection::vec(arb_ident(), 0..4),
        policy_digest in prop::array::uniform32(any::<u8>()),
        detected_at in 0_u64..100_000_u64,
        ttl in 1_u64..10_000_u64,
        supersedes in prop::option::of(prop::array::uniform32(any::<u8>())),
        status in arb_report_status(),
    ) {
        let report = ConflictReport {
            object_id,
            versions: Vec::new(),
            base,
            scopes,
            policy_digest,
            detected_at,
            expires_at: detected_at.saturating_add(ttl),
            supersedes,
        };
        let stored = StoredReport { report, status };
        let bytes = encode_stored_report(&stored);
        let decoded = decode_stored_report(&bytes);
        prop_assert!(decoded.is_ok());
        if let Ok(roundtrip) = decoded {
            prop_assert_eq!(roundtrip, stored);
        }

        // Truncation fails closed.
        prop_assert!(matches!(
            decode_stored_report(&bytes[..bytes.len() - 1]),
            Err(RecordStoreError::Decode(_))
        ));

        // Trailing garbage fails closed.
        let mut trailed = bytes;
        trailed.push(0x99);
        prop_assert!(matches!(
            decode_stored_report(&trailed),
            Err(RecordStoreError::Decode(_))
        ));
    }

    #[test]
    fn all_record_store_decoders_are_panic_free_on_arbitrary_bytes(
        bytes in prop::collection::vec(any::<u8>(), 0..256),
    ) {
        let _ = decode_envelope(&bytes);
        let _ = VersionRecord::decode(&bytes);
        let _ = decode_stored_report(&bytes);
    }
}
