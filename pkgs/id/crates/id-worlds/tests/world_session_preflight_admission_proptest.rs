//! Property-based tests for `world_session/preflight/mod.rs` and
//! `world_session/admission.rs` (`id-worlds` Wave 35 audit, Refs #20785).
//!
//! Exercises deterministic `WorldService::preflight_manifest` generation,
//! `admission_http` pre-lease rejection of non-admission frames, and
//! `get_world_locks` credential gating under default crate features.

use id_worlds::world::{WorldCore, WorldHandle, WorldLimits};
use id_worlds::world_hub::WorldHub;
use id_worlds::world_session::{AdmissionHttpError, WorldService, admission_http};
use proptest::prelude::*;
use serde_json::json;

fn world_name_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{2,18}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `WorldService::preflight_manifest` is deterministic for any world ID,
    /// producing identical canonical JSON and `manifest_digest` across repeated
    /// calls while preserving `world_id`.
    #[test]
    fn preflight_manifest_is_deterministic_and_preserves_world_id(
        world_id in world_name_strategy(),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|err| TestCaseError::fail(format!("tokio runtime build failed: {err}")))?;
        rt.block_on(async move {
            let core = WorldCore::new(&world_id, WorldLimits::default())
                .map_err(|err| TestCaseError::fail(format!("WorldCore::new failed: {err}")))?;
            let service = WorldService::new(WorldHandle::spawn(core), None);

            let first = service
                .preflight_manifest(&world_id)
                .await
                .map_err(|err| TestCaseError::fail(format!("first preflight failed: {err}")))?;
            let second = service
                .preflight_manifest(&world_id)
                .await
                .map_err(|err| TestCaseError::fail(format!("second preflight failed: {err}")))?;

            prop_assert_eq!(first.world_id.as_str(), world_id.as_str());
            prop_assert_eq!(first.manifest_digest.clone(), second.manifest_digest.clone());
            let json_a = serde_json::to_string(&first)
                .map_err(|err| TestCaseError::fail(format!("serialize first failed: {err}")))?;
            let json_b = serde_json::to_string(&second)
                .map_err(|err| TestCaseError::fail(format!("serialize second failed: {err}")))?;
            prop_assert_eq!(json_a, json_b);
            Ok(())
        })?;
    }

    /// `admission_http` refuses non-admission frame types before attempting to
    /// lease a world, returning `AdmissionHttpError::Refused` even when the
    /// named world does not exist.
    #[test]
    fn admission_http_refuses_non_admission_frames_before_lease(
        missing_world in "[a-z][a-z0-9-]{4,16}",
        frame_type in prop_oneof![
            Just("directory"),
            Just("chat"),
            Just("input"),
            Just("resize"),
            Just("info"),
            Just("preflight_query"),
        ],
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|err| TestCaseError::fail(format!("tokio runtime build failed: {err}")))?;
        rt.block_on(async move {
            let core = WorldCore::new("lobby", WorldLimits::default())
                .map_err(|err| TestCaseError::fail(format!("WorldCore::new failed: {err}")))?;
            let hub = WorldHub::single(WorldService::new(
                WorldHandle::spawn(core),
                Some("configured-secret".to_owned()),
            ));

            let res = admission_http(&hub, Some(&missing_world), json!({"type": frame_type})).await;
            prop_assert!(matches!(res, Err(AdmissionHttpError::Refused(_))));
            Ok(())
        })?;
    }

    /// `admission_http` accepts `get_world_locks` with the matching secret and
    /// refuses any distinct secret.
    #[test]
    fn admission_http_get_world_locks_enforces_secret(
        world_name in world_name_strategy(),
        wrong_secret in "[a-z0-9]{1,20}",
    ) {
        let expected = "wave35-expected-secret-42";
        prop_assume!(wrong_secret != expected);

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|err| TestCaseError::fail(format!("tokio runtime build failed: {err}")))?;
        rt.block_on(async move {
            let core = WorldCore::new(&world_name, WorldLimits::default())
                .map_err(|err| TestCaseError::fail(format!("WorldCore::new failed: {err}")))?;
            let service = WorldService::new(WorldHandle::spawn(core), Some(expected.to_owned()));
            let hub = WorldHub::single_named(&world_name, service);

            let denied = admission_http(
                &hub,
                Some(&world_name),
                json!({"type": "get_world_locks", "admin_token": wrong_secret}),
            )
            .await;
            prop_assert!(matches!(denied, Err(AdmissionHttpError::Refused(_))));

            let ok = admission_http(
                &hub,
                Some(&world_name),
                json!({"type": "get_world_locks", "admin_token": expected}),
            )
            .await
            .map_err(|err| TestCaseError::fail(format!("expected ok response: {err:?}")))?;
            prop_assert_eq!(ok["type"].as_str(), Some("world_locks"));
            prop_assert_eq!(ok["world"].as_str(), Some(world_name.as_str()));
            Ok(())
        })?;
    }
}
