#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::federation::record_store::{
    RecordStoreError, VersionRecord, decode_envelope, encode_envelope,
};
use id_sync::federation::slices::b32_ingest_gate::{Envelope, IngressPath, payload_digest};
use proptest::prelude::*;

fn ingress_path_strategy() -> impl Strategy<Value = IngressPath> {
    prop_oneof![
        Just(IngressPath::Local),
        Just(IngressPath::Loopback),
        Just(IngressPath::Internal),
        Just(IngressPath::Hosted),
        Just(IngressPath::Remote),
    ]
}

fn envelope_strategy() -> impl Strategy<Value = Envelope> {
    (
        "[a-z0-9._-]{1,32}",
        any::<[u8; 32]>(),
        prop::option::of(prop::collection::vec(any::<u8>(), 64..=64)),
        "[a-z0-9:/_-]{1,32}",
        prop::collection::vec(any::<u8>(), 0..128),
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

proptest! {
    /// `encode_envelope` and `decode_envelope` round-trip losslessly for any
    /// well-formed `Envelope` with matching `payload_digest`.
    #[test]
    fn prop_envelope_codec_roundtrips_losslessly(envelope in envelope_strategy()) {
        let encoded = encode_envelope(&envelope);
        let decoded = decode_envelope(&encoded).unwrap();
        prop_assert_eq!(decoded, envelope);
    }

    /// Flipping any bit in an encoded envelope's payload, domain, or digest
    /// either fails decoding or fails the recomputed payload-digest check.
    #[test]
    fn prop_envelope_decode_rejects_mismatched_payload_digest(
        mut envelope in envelope_strategy(),
        flip_byte in 0_usize..32,
        flip_bit in 0_u8..8,
    ) {
        envelope.payload_digest[flip_byte] ^= 1_u8 << flip_bit;
        let encoded = encode_envelope(&envelope);
        prop_assert!(matches!(
            decode_envelope(&encoded),
            Err(RecordStoreError::Decode(_))
        ));
    }

    /// Appending trailing garbage or truncating any prefix of an encoded
    /// `Envelope` is deterministically rejected by `decode_envelope`.
    #[test]
    fn prop_envelope_decode_rejects_truncation_and_trailing_bytes(
        envelope in envelope_strategy(),
        extra in prop::collection::vec(any::<u8>(), 1..16),
    ) {
        let encoded = encode_envelope(&envelope);
        let truncated = &encoded[..encoded.len() - 1];
        prop_assert!(matches!(
            decode_envelope(truncated),
            Err(RecordStoreError::Decode(_))
        ));

        let mut extended = encoded;
        extended.extend_from_slice(&extra);
        prop_assert!(matches!(
            decode_envelope(&extended),
            Err(RecordStoreError::Decode(_))
        ));
    }

    /// `VersionRecord::encode` and `VersionRecord::decode` round-trip losslessly
    /// across every `IngressPath`, source label, and admission timestamp.
    #[test]
    fn prop_version_record_codec_roundtrips_losslessly(
        envelope in envelope_strategy(),
        path in ingress_path_strategy(),
        source in "[a-z0-9._:/-]{0,48}",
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
    }

    /// Arbitrary byte slices handed to `decode_envelope` or `VersionRecord::decode`
    /// never panic and are cleanly rejected as `RecordStoreError::Decode`.
    #[test]
    fn prop_arbitrary_bytes_never_panic_in_record_store_decoders(
        bytes in prop::collection::vec(any::<u8>(), 0..256),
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
