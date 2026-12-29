//! Property-based audit suite for `id_sync::federation::record_store` (Refs #12232).
//!
//! Covers lossless `encode_envelope` / `decode_envelope` and `VersionRecord`
//! codec round-trips across boundary timestamps and signature presence, tamper
//! detection on payload-digest bit flips, strict rejection of truncated or
//! overlong frames, and panic-free rejection of arbitrary byte slices.

use id_sync::federation::record_store::{
    RecordStoreError, VersionRecord, decode_envelope, encode_envelope,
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

fn arb_sig64() -> impl Strategy<Value = [u8; 64]> {
    (any::<[u8; 32]>(), any::<[u8; 32]>()).prop_map(|(lo, hi)| {
        let mut out = [0_u8; 64];
        out[..32].copy_from_slice(&lo);
        out[32..].copy_from_slice(&hi);
        out
    })
}

fn arb_envelope() -> impl Strategy<Value = Envelope> {
    (
        "[a-z0-9._-]{0,32}",
        any::<[u8; 32]>(),
        prop::option::of(arb_sig64()),
        "[a-z0-9:/_-]{0,32}",
        prop::collection::vec(any::<u8>(), 0..=128),
        any::<[u8; 32]>(),
        prop_oneof![Just(0_u64), Just(u64::MAX), any::<u64>()],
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

proptest! {
    #[test]
    fn envelope_codec_roundtrips_and_is_deterministic(envelope in arb_envelope()) {
        let encoded_a = encode_envelope(&envelope);
        let encoded_b = encode_envelope(&envelope);
        prop_assert_eq!(&encoded_a, &encoded_b);

        let decoded = decode_envelope(&encoded_a);
        prop_assert!(decoded.is_ok());
        if let Ok(back) = decoded {
            prop_assert_eq!(back, envelope);
        }
    }

    #[test]
    fn envelope_decode_rejects_digest_tampering_truncation_and_trailing_bytes(
        mut envelope in arb_envelope(),
        flip_byte in 0_usize..32_usize,
        flip_bit in 0_u8..8_u8,
        extra in prop::collection::vec(any::<u8>(), 1..=16),
    ) {
        let valid_bytes = encode_envelope(&envelope);
        if let Some(prefix) = valid_bytes.get(..valid_bytes.len().saturating_sub(1)) {
            prop_assert!(matches!(
                decode_envelope(prefix),
                Err(RecordStoreError::Decode(_))
            ));
        }

        let mut extended = valid_bytes;
        extended.extend_from_slice(&extra);
        prop_assert!(matches!(
            decode_envelope(&extended),
            Err(RecordStoreError::Decode(_))
        ));

        envelope.payload_digest[flip_byte] ^= 1_u8 << flip_bit;
        let tampered = encode_envelope(&envelope);
        prop_assert!(matches!(
            decode_envelope(&tampered),
            Err(RecordStoreError::Decode(_))
        ));
    }

    #[test]
    fn version_record_codec_roundtrips_and_rejects_corruption(
        envelope in arb_envelope(),
        path in arb_ingress_path(),
        source in "[a-z0-9._:/-]{0,48}",
        admitted_at in prop_oneof![Just(0_u64), Just(u64::MAX), any::<u64>()],
        extra in prop::collection::vec(any::<u8>(), 1..=8),
    ) {
        let record = VersionRecord {
            envelope,
            path,
            source,
            admitted_at,
        };
        let encoded = record.encode();
        let decoded = VersionRecord::decode(&encoded);
        prop_assert!(decoded.is_ok());
        if let Ok(back) = decoded {
            prop_assert_eq!(back, record);
        }

        if let Some(truncated) = encoded.get(..encoded.len().saturating_sub(1)) {
            prop_assert!(matches!(
                VersionRecord::decode(truncated),
                Err(RecordStoreError::Decode(_))
            ));
        }

        let mut overlong = encoded;
        overlong.extend_from_slice(&extra);
        prop_assert!(matches!(
            VersionRecord::decode(&overlong),
            Err(RecordStoreError::Decode(_))
        ));
    }

    #[test]
    fn arbitrary_bytes_fail_closed_without_panicking(
        bytes in prop::collection::vec(any::<u8>(), 0..=256),
    ) {
        prop_assert!(matches!(
            decode_envelope(&bytes),
            Err(RecordStoreError::Decode(_))
        ));
        prop_assert!(matches!(
            VersionRecord::decode(&bytes),
            Err(RecordStoreError::Decode(_))
        ));
    }
}
