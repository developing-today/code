//! Property-based tests for `id_sync::federation::exchange_net` wire codecs and ALPN.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::federation::exchange_net::{EXCHANGE_ALPN, WireEnvelope, WireOutcome};
use proptest::prelude::*;

#[test]
fn exchange_alpn_matches_v1_contract() {
    assert_eq!(EXCHANGE_ALPN, b"/id-fed-exchange/1");
}

fn wire_envelope_strategy() -> impl Strategy<Value = WireEnvelope> {
    (
        "[a-z0-9_-]{0,16}",
        any::<[u8; 32]>(),
        prop::option::of(prop::collection::vec(any::<u8>(), 64..=64)),
        "[a-z0-9./_-]{0,20}",
        prop::collection::vec(any::<u8>(), 0..32),
        any::<[u8; 32]>(),
        any::<[u8; 32]>(),
        any::<u64>(),
    )
        .prop_map(|parts| {
            let (
                signer,
                verifying_key,
                sig_vec,
                scope,
                payload,
                payload_digest,
                event_id,
                issued_at,
            ) = parts;
            let signature = sig_vec.and_then(|v| <[u8; 64]>::try_from(v).ok());
            WireEnvelope {
                signer,
                verifying_key,
                signature,
                scope,
                payload,
                payload_digest,
                event_id,
                issued_at,
            }
        })
}

proptest! {
    #[test]
    fn wire_envelope_json_round_trips_losslessly(env in wire_envelope_strategy()) {
        let json = serde_json::to_string(&env).map_err(|e| TestCaseError::fail(e.to_string()))?;
        let decoded: WireEnvelope =
            serde_json::from_str(&json).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(decoded, env);
    }

    #[test]
    fn wire_envelope_rejects_wrong_signature_length(
        env in wire_envelope_strategy(),
        bad_len in prop_oneof![0_usize..64_usize, 65_usize..80_usize],
    ) {
        let mut value =
            serde_json::to_value(&env).map_err(|e| TestCaseError::fail(e.to_string()))?;
        if let Some(obj) = value.as_object_mut() {
            let bad_sig =
                serde_json::Value::Array(vec![serde_json::Value::from(1_u64); bad_len]);
            obj.insert("signature".to_owned(), bad_sig);
        }
        let raw = serde_json::to_string(&value).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(serde_json::from_str::<WireEnvelope>(&raw).is_err());
    }

    #[test]
    fn wire_envelope_rejects_unknown_fields(
        env in wire_envelope_strategy(),
        extra_key in "[a-z]{1,8}".prop_filter("non-existing key", |k| {
            !matches!(
                k.as_str(),
                "signer"
                    | "verifying_key"
                    | "signature"
                    | "scope"
                    | "payload"
                    | "payload_digest"
                    | "event_id"
                    | "issued_at"
            )
        }),
    ) {
        let mut value =
            serde_json::to_value(&env).map_err(|e| TestCaseError::fail(e.to_string()))?;
        if let Some(obj) = value.as_object_mut() {
            obj.insert(extra_key, serde_json::Value::from(true));
        }
        let raw = serde_json::to_string(&value).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(serde_json::from_str::<WireEnvelope>(&raw).is_err());
    }

    #[test]
    fn wire_outcome_json_round_trips(id in any::<[u8; 32]>()) {
        let variants = [
            WireOutcome::Applied,
            WireOutcome::Conflict(id),
            WireOutcome::Resolved(id),
            WireOutcome::Held,
        ];
        for outcome in variants {
            let json =
                serde_json::to_string(&outcome).map_err(|e| TestCaseError::fail(e.to_string()))?;
            let decoded: WireOutcome =
                serde_json::from_str(&json).map_err(|e| TestCaseError::fail(e.to_string()))?;
            prop_assert_eq!(decoded, outcome);
        }
    }
}
