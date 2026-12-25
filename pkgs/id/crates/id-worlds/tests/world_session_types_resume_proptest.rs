//! Property-based invariant tests for `world_session` types and bounds.
//!
//! Guards `check_invite_bounds` lifetime and use-count validation,
//! `ModuleSignature` serde round-trips, `InviteResponse` wire serialization,
//! and `SessionConfig` defaults and protocol constants.

use std::time::Duration;

use id_worlds::world_session::{
    INVITE_DEFAULT_SECS, INVITE_MAX_SECS, InviteResponse, MAX_ADMIN_TOKEN_BYTES,
    MAX_WORLD_MODULE_CHUNK_BYTES, ModuleSignature, SessionConfig, check_invite_bounds,
};
use proptest::prelude::*;

fn hex_64() -> impl Strategy<Value = String> {
    "[0-9a-f]{64}".prop_map(String::from)
}

fn hex_128() -> impl Strategy<Value = String> {
    "[0-9a-f]{128}".prop_map(String::from)
}

proptest! {
    #[test]
    fn check_invite_bounds_accepts_valid_ranges(
        secs in prop::option::of(1u64..=INVITE_MAX_SECS),
        uses in prop::option::of(1u32..=u32::MAX),
    ) {
        prop_assert!(check_invite_bounds(secs, uses).is_ok());
    }

    #[test]
    fn check_invite_bounds_rejects_zero_or_overlong_lifetime_and_zero_uses(
        over_delta in 1u64..=1_000_000u64,
        valid_secs in prop::option::of(1u64..=INVITE_MAX_SECS),
        valid_uses in prop::option::of(1u32..=1000u32),
    ) {
        prop_assert!(check_invite_bounds(Some(0), valid_uses).is_err());
        let too_long = INVITE_MAX_SECS.saturating_add(over_delta);
        if too_long > INVITE_MAX_SECS {
            prop_assert!(check_invite_bounds(Some(too_long), valid_uses).is_err());
        }
        prop_assert!(check_invite_bounds(valid_secs, Some(0)).is_err());
    }

    #[test]
    fn module_signature_serde_roundtrip(
        public_key in hex_64(),
        signature in hex_128(),
    ) {
        let sig = ModuleSignature {
            public_key: public_key.clone(),
            signature: signature.clone(),
        };
        let encoded = serde_json::to_string(&sig)
            .map_err(|err| TestCaseError::fail(format!("serialize ModuleSignature: {err}")))?;
        let decoded: ModuleSignature = serde_json::from_str(&encoded)
            .map_err(|err| TestCaseError::fail(format!("deserialize ModuleSignature: {err}")))?;
        prop_assert_eq!(decoded.public_key, public_key);
        prop_assert_eq!(decoded.signature, signature);
    }

    #[test]
    fn invite_response_json_preserves_fields(
        capability in "[a-zA-Z0-9_-]{8,48}",
        participant_id in any::<u64>(),
        display_name in "[a-zA-Z0-9 _-]{1,32}",
    ) {
        let resp = InviteResponse {
            capability: capability.clone(),
            participant_id,
            display_name: display_name.clone(),
        };
        let val = serde_json::to_value(&resp)
            .map_err(|err| TestCaseError::fail(format!("serialize InviteResponse: {err}")))?;
        prop_assert_eq!(val.get("capability").and_then(|v| v.as_str()), Some(capability.as_str()));
        prop_assert_eq!(val.get("participant_id").and_then(|v| v.as_u64()), Some(participant_id));
        prop_assert_eq!(val.get("display_name").and_then(|v| v.as_str()), Some(display_name.as_str()));
    }

    #[test]
    fn session_config_default_and_constants_are_pinned(_dummy in 0u8..1u8) {
        let cfg = SessionConfig::default();
        prop_assert_eq!(cfg.join_timeout, Duration::from_secs(10));
        prop_assert_eq!(cfg.idle_timeout, Duration::from_secs(600));
        prop_assert!(cfg.documents_store.is_none());
        prop_assert!(cfg.carrier.is_none());
        prop_assert!(cfg.join_policy.is_none());

        prop_assert_eq!(MAX_WORLD_MODULE_CHUNK_BYTES, 6 * 1024);
        prop_assert_eq!(MAX_ADMIN_TOKEN_BYTES, 256);
        prop_assert_eq!(INVITE_DEFAULT_SECS, 7 * 24 * 60 * 60);
        prop_assert_eq!(INVITE_MAX_SECS, 30 * 24 * 60 * 60);
    }
}
