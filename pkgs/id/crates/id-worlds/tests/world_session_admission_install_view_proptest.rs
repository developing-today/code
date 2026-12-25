//! Property-based tests for `world_session` admission, install signing, invite
//! bounds, and hex codecs (Refs #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_worlds::world::{WorldCore, WorldHandle, WorldLimits};
use id_worlds::world_hub::WorldHub;
use id_worlds::world_session::{
    AdmissionHttpError, INVITE_MAX_SECS, WorldService, admission_http, check_invite_bounds,
    decode_hex, encode_hex, module_hash, module_signing_message, secret_eq,
};
use proptest::prelude::*;
use serde_json::json;

const MODULE_SIGNING_DOMAIN: &[u8] = b"developing-today/id-world-module/v1\0";

proptest! {
    #[test]
    fn world_session_hex_roundtrip_and_invalid_rejection(
        bytes in prop::collection::vec(any::<u8>(), 0..128),
        odd_prefix in "[0-9a-f]{1,15}",
    ) {
        let encoded = encode_hex(&bytes);
        prop_assert_eq!(encoded.len(), bytes.len() * 2);
        prop_assert_eq!(decode_hex(&encoded), Some(bytes.clone()));
        prop_assert_eq!(decode_hex(&encoded.to_uppercase()), Some(bytes));

        if odd_prefix.len() % 2 == 1 {
            prop_assert_eq!(decode_hex(&odd_prefix), None);
        } else {
            prop_assert_eq!(decode_hex(&format!("{odd_prefix}a")), None);
        }
        prop_assert_eq!(decode_hex("zz"), None);
    }

    #[test]
    fn world_session_module_hash_signing_and_secret_eq(
        a in prop::collection::vec(any::<u8>(), 0..128),
        b in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        let h_a = module_hash(&a);
        prop_assert!(!h_a.is_empty());
        let h_a2 = module_hash(&a);
        prop_assert_eq!(h_a, h_a2);

        let msg_a = module_signing_message(&a);
        prop_assert!(msg_a.starts_with(MODULE_SIGNING_DOMAIN));
        prop_assert_eq!(msg_a.len(), MODULE_SIGNING_DOMAIN.len() + 32);

        prop_assert_eq!(secret_eq(&a, &b), a == b);
        prop_assert!(secret_eq(&a, &a));
        if a != b {
            prop_assert_ne!(msg_a, module_signing_message(&b));
        }
    }

    #[test]
    fn world_session_invite_bounds_invariants(
        valid_secs in 1u64..=INVITE_MAX_SECS,
        over_secs in (INVITE_MAX_SECS + 1)..=(INVITE_MAX_SECS.saturating_add(100_000)),
        valid_uses in 1u32..=10_000,
    ) {
        prop_assert!(check_invite_bounds(None, None).is_ok());
        prop_assert!(check_invite_bounds(Some(valid_secs), Some(valid_uses)).is_ok());
        prop_assert!(check_invite_bounds(Some(valid_secs), None).is_ok());
        prop_assert!(check_invite_bounds(None, Some(valid_uses)).is_ok());

        prop_assert!(check_invite_bounds(Some(0), Some(valid_uses)).is_err());
        prop_assert!(check_invite_bounds(Some(over_secs), Some(valid_uses)).is_err());
        prop_assert!(check_invite_bounds(Some(valid_secs), Some(0)).is_err());
        prop_assert!(check_invite_bounds(None, Some(0)).is_err());
    }

    #[test]
    fn world_session_admission_http_rejects_non_admission_before_lease(
        non_admission_type in prop_oneof![
            Just("join"),
            Just("chat"),
            Just("input"),
            Just("resize"),
            Just("screen_subscribe"),
            Just("install_end"),
        ],
        bad_token in "[a-zA-Z0-9]{1,24}",
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async move {
            let core = WorldCore::new("lobby", WorldLimits::default()).unwrap();
            let hub = WorldHub::single(WorldService::new(
                WorldHandle::spawn(core),
                Some("expected-admin-secret".to_owned()),
            ));

            // Non-admission frames must be refused before leasing a world.
            let res = admission_http(
                &hub,
                Some("missing-world"),
                json!({ "type": non_admission_type }),
            )
            .await;
            assert!(matches!(res, Err(AdmissionHttpError::Refused(_))));

            // Valid admission frame with wrong token must be refused.
            if bad_token != "expected-admin-secret" {
                let denied = admission_http(
                    &hub,
                    Some("lobby"),
                    json!({ "type": "get_world_locks", "admin_token": bad_token }),
                )
                .await;
                assert!(matches!(denied, Err(AdmissionHttpError::Refused(_))));
            }

            // Valid admission frame with matching token succeeds and names the world.
            let ok = admission_http(
                &hub,
                Some("lobby"),
                json!({ "type": "get_world_locks", "admin_token": "expected-admin-secret" }),
            )
            .await
            .unwrap();
            assert_eq!(ok.get("world").and_then(|v| v.as_str()), Some("lobby"));
            assert!(ok.get("type").and_then(|v| v.as_str()).is_some());
        });
    }
}
