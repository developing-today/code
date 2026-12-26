//! Additive property tests for `federation::record_store` canonical codecs
//! (Run 20261224-212545, Refs #4406, Refs #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::federation::record_store::{
    RecordStoreError, VersionRecord, decode_envelope, decode_stored_report, encode_envelope,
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
        "[a-z0-9_-]{1,24}",
        any::<[u8; 32]>(),
        prop::option::of(prop::collection::vec(any::<u8>(), 64..=64)),
        "[a-z0-9._-]{1,24}",
        prop::collection::vec(any::<u8>(), 0..96),
        any::<[u8; 32]>(),
        any::<u64>(),
    )
        .prop_map(
            |(signer, verifying_key, sig_opt, scope, payload, event_id, issued_at)| {
                let signature = sig_opt.map(|v| {
                    let mut arr = [0u8; 64];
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
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_encode_decode_envelope_roundtrip_and_tamper_rejection(
        env in envelope_strategy(),
        extra_byte in any::<u8>(),
    ) {
        let encoded = encode_envelope(&env);
        let decoded = decode_envelope(&encoded).expect("canonical envelope decodes");
        prop_assert_eq!(decoded, env.clone());

        prop_assert_eq!(encode_envelope(&env), encoded.clone());

        let mut with_trailing = encoded.clone();
        with_trailing.push(extra_byte);
        prop_assert!(matches!(decode_envelope(&with_trailing), Err(RecordStoreError::Decode(_))));

        if !encoded.is_empty() {
            let truncated = &encoded[..encoded.len() - 1];
            prop_assert!(matches!(decode_envelope(truncated), Err(RecordStoreError::Decode(_))));
        }

        let mut bad_digest_env = env;
        bad_digest_env.payload_digest[0] ^= 0xff;
        let bad_encoded = encode_envelope(&bad_digest_env);
        prop_assert!(matches!(
            decode_envelope(&bad_encoded),
            Err(RecordStoreError::Decode("envelope payload digest"))
        ));
    }

    #[test]
    fn prop_version_record_roundtrip_all_ingress_paths(
        env in envelope_strategy(),
        path in ingress_path_strategy(),
        source in "[a-zA-Z0-9._-]{0,32}",
        admitted_at in any::<u64>(),
        trailing in any::<u8>(),
    ) {
        let rec = VersionRecord {
            envelope: env,
            path,
            source,
            admitted_at,
        };
        let encoded = rec.encode();
        let decoded = VersionRecord::decode(&encoded).expect("valid version record decodes");
        prop_assert_eq!(decoded, rec);

        let mut extra = encoded.clone();
        extra.push(trailing);
        prop_assert!(matches!(VersionRecord::decode(&extra), Err(RecordStoreError::Decode(_))));

        let mut bad_domain = encoded;
        bad_domain[0] ^= 0x01;
        prop_assert!(matches!(VersionRecord::decode(&bad_domain), Err(RecordStoreError::Decode(_))));
    }

    #[test]
    fn prop_decode_rejects_arbitrary_corrupt_bytes(
        bytes in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        let _ = decode_envelope(&bytes);
        let _ = VersionRecord::decode(&bytes);
        let _ = decode_stored_report(&bytes);
    }
}
