//! Property-based tests for `world_replication_net` request decoding,
//! duplicate-key rejection, and credential/key `Debug` redaction.

use ed25519_dalek::SigningKey;
use id_worlds::world::{WorldCore, WorldHandle, WorldLimits};
use id_worlds::world_hub::WorldHub;
use id_worlds::world_replication_net::{
    REPLICA_FRAME_TIMEOUT, REPLICATION_ALPN, ReplicationRequest, WorldReplicationProtocol,
};
use id_worlds::world_session::WorldService;
use proptest::prelude::*;

fn arb_world_name() -> impl Strategy<Value = Option<String>> {
    proptest::option::of("[a-z][a-z0-9_-]{0,20}")
}

fn arb_secret_token() -> impl Strategy<Value = String> {
    "tok_[A-Za-z0-9]{12,40}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_replication_request_decode_and_debug_redaction(
        world in arb_world_name(),
        admin_token in arb_secret_token(),
        session_nonce in any::<[u8; 16]>(),
    ) {
        prop_assert_eq!(REPLICATION_ALPN, b"/id-world-replication/1");
        prop_assert_eq!(REPLICA_FRAME_TIMEOUT.as_secs(), 30);

        let payload = match &world {
            Some(w) => serde_json::json!({
                "world": w,
                "admin_token": admin_token,
                "session_nonce": session_nonce,
            }),
            None => serde_json::json!({
                "admin_token": admin_token,
                "session_nonce": session_nonce,
            }),
        };
        let bytes = serde_json::to_vec(&payload)
            .map_err(|e| TestCaseError::fail(format!("serialize failed: {e}")))?;

        let decoded: ReplicationRequest =
            id_core::json_unique::from_slice_without_duplicate_keys(&bytes)
                .map_err(|e| TestCaseError::fail(format!("unique-key decode failed: {e:#}")))?;

        prop_assert_eq!(decoded.world.clone(), world);
        prop_assert_eq!(&decoded.admin_token, &admin_token);
        prop_assert_eq!(decoded.session_nonce, session_nonce);

        let dbg = format!("{decoded:?}");
        prop_assert!(dbg.contains("[REDACTED]"));
        prop_assert!(!dbg.contains(&admin_token));
    }

    #[test]
    fn prop_replication_request_rejects_duplicate_keys_and_bad_nonce_len(
        tok_a in arb_secret_token(),
        tok_b in arb_secret_token(),
        short_nonce in prop::collection::vec(any::<u8>(), 0..16),
        long_nonce in prop::collection::vec(any::<u8>(), 17..28),
    ) {
        // Duplicate admin_token key must be rejected by from_slice_without_duplicate_keys.
        let dup_json = format!(
            r#"{{"admin_token":"{tok_a}","admin_token":"{tok_b}","session_nonce":[1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16]}}"#
        );
        let dup_res: Result<ReplicationRequest, _> =
            id_core::json_unique::from_slice_without_duplicate_keys(dup_json.as_bytes());
        prop_assert!(dup_res.is_err());

        // Nonce with length != 16 must fail deserialization.
        for bad_nonce in [short_nonce, long_nonce] {
            let bad_payload = serde_json::json!({
                "admin_token": tok_a,
                "session_nonce": bad_nonce,
            });
            let bad_bytes = serde_json::to_vec(&bad_payload)
                .map_err(|e| TestCaseError::fail(format!("serialize failed: {e}")))?;
            let res: Result<ReplicationRequest, _> =
                id_core::json_unique::from_slice_without_duplicate_keys(&bad_bytes);
            prop_assert!(res.is_err());
        }
    }

    #[test]
    fn prop_world_replication_protocol_debug_redacts_signing_key(
        seed in any::<[u8; 32]>(),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| TestCaseError::fail(format!("tokio runtime failed: {e}")))?;

        let res: Result<(), TestCaseError> = rt.block_on(async move {
            let core = WorldCore::new("repl-net-test", WorldLimits::default())
                .map_err(|e| TestCaseError::fail(format!("WorldCore::new failed: {e:#}")))?;
            let handle = WorldHandle::spawn(core);
            let hub = WorldHub::single(WorldService::new(handle, None));
            let key = SigningKey::from_bytes(&seed);
            let proto = WorldReplicationProtocol::new(hub, key);

            let dbg = format!("{proto:?}");
            prop_assert!(dbg.contains("WorldReplicationProtocol"));
            prop_assert!(dbg.contains("[REDACTED]"));
            Ok(())
        });
        res?;
    }
}
