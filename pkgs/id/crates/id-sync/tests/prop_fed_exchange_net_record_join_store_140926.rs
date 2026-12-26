//! Property-based tests spanning `federation::record_join`,
//! `federation::record_store`, and `federation::exchange_net` (`id-sync`, Wave 2).

use ed25519_dalek::SigningKey;
use id_sync::federation::exchange_net::EXCHANGE_ALPN;
use id_sync::federation::record_join::{JoinRefusal, check_join, is_joined_record};
use id_sync::federation::record_store::{VersionRecord, decode_envelope, encode_envelope};
use id_sync::federation::slices::b32_ingest_gate::{IngressPath, sign_envelope};
use proptest::prelude::*;

#[path = "support/property.rs"]
mod property;
use property::failed;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn record_store_envelope_and_version_record_roundtrip(
        seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 0..160),
        issued_at in 1_u64..1_000_000,
        admitted_at in 1_u64..1_000_000,
        path_idx in 0_usize..5,
        source in "[a-z0-9-]{1,20}",
    ) {
        prop_assert!(!EXCHANGE_ALPN.is_empty());
        let key = SigningKey::from_bytes(&seed);
        let env = sign_envelope(&key, "signer-a", "scope-a", &payload, event_id, issued_at);

        let encoded_env = encode_envelope(&env);
        let decoded_env = decode_envelope(&encoded_env).map_err(failed("envelope decodes"))?;
        prop_assert_eq!(&decoded_env, &env);
        if !encoded_env.is_empty() {
            prop_assert!(decode_envelope(&encoded_env[..encoded_env.len() - 1]).is_err());
        }

        let path = IngressPath::ALL[path_idx];
        let rec = VersionRecord {
            envelope: env,
            path,
            source,
            admitted_at,
        };
        let encoded_rec = rec.encode();
        let decoded_rec = VersionRecord::decode(&encoded_rec).map_err(failed("version record decodes"))?;
        prop_assert_eq!(&decoded_rec, &rec);
        prop_assert!(VersionRecord::decode(&encoded_rec[..encoded_rec.len() - 1]).is_err());
    }

    #[test]
    fn record_join_mismatch_and_non_envelope_refusals(
        event_id in any::<[u8; 32]>(),
        verifying_key in any::<[u8; 32]>(),
        object_id in any::<[u8; 32]>(),
        body in prop::collection::vec(any::<u8>(), 0..96),
    ) {
        let digest = *blake3::hash(&body).as_bytes();
        prop_assert!(is_joined_record(&digest, &body));

        if digest != event_id {
            prop_assert_eq!(
                check_join(&event_id, &verifying_key, &object_id, &body),
                Err(JoinRefusal::EventIdMismatch)
            );
        }

        // Arbitrary raw bytes addressed by their own digest still fail envelope decoding.
        let res = check_join(&digest, &verifying_key, &object_id, &body);
        prop_assert!(matches!(
            res,
            Err(JoinRefusal::BodyNotEnvelope | JoinRefusal::BodyNotValidRecord)
        ));
    }
}
