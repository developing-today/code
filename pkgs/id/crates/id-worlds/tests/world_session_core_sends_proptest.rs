//! Property-based tests for `world_session/session_core.rs` and
//! `world_session/session_sends.rs` (`id-worlds` Wave 35 audit, Refs #20785).
//!
//! Exercises the transport-neutral session driver (`run_session`), public
//! directory listing without authorization escalation, malformed/oversized
//! first-frame rejection, and query-phase `preflight_query` responses under
//! default crate features.

use std::collections::VecDeque;

use id_worlds::world::{WorldCore, WorldHandle, WorldLimits, WorldScopes};
use id_worlds::world_hub::WorldHub;
use id_worlds::world_session::{Inbound, SessionIo, WorldService, run_session};
use proptest::prelude::*;

struct VecSessionIo {
    inbound: VecDeque<Inbound>,
    outbound: Vec<String>,
    authorized: bool,
}

impl VecSessionIo {
    fn new(frames: Vec<Inbound>) -> Self {
        Self {
            inbound: VecDeque::from(frames),
            outbound: Vec::new(),
            authorized: false,
        }
    }
}

impl SessionIo for VecSessionIo {
    fn recv(&mut self) -> impl std::future::Future<Output = Inbound> + Send {
        let next = self.inbound.pop_front().unwrap_or(Inbound::Closed);
        std::future::ready(next)
    }

    fn send(&mut self, frame: String) -> impl std::future::Future<Output = bool> + Send {
        self.outbound.push(frame);
        std::future::ready(true)
    }

    fn mark_authorized(&mut self) {
        self.authorized = true;
    }
}

fn world_name_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{2,18}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// A `directory` first frame lists the hub's default world without
    /// marking the session authorized or panicking.
    #[test]
    fn session_directory_frame_lists_default_world_without_auth(
        world_name in world_name_strategy(),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|err| TestCaseError::fail(format!("tokio runtime build failed: {err}")))?;
        rt.block_on(async move {
            let core = WorldCore::new(&world_name, WorldLimits::default())
                .map_err(|err| TestCaseError::fail(format!("WorldCore::new failed: {err}")))?;
            let service = WorldService::new(WorldHandle::spawn(core), None);
            let hub = WorldHub::single_named(&world_name, service);
            let mut io = VecSessionIo::new(vec![
                Inbound::Text(r#"{"type":"directory"}"#.to_owned()),
            ]);

            run_session(&hub, &mut io).await;

            prop_assert!(!io.authorized);
            prop_assert_eq!(io.outbound.len(), 1);
            let reply: serde_json::Value = serde_json::from_str(&io.outbound[0])
                .map_err(|err| TestCaseError::fail(format!("invalid reply json: {err}")))?;
            prop_assert_eq!(reply["type"].as_str(), Some("worlds"));
            prop_assert_eq!(reply["default"].as_str(), Some(world_name.as_str()));
            Ok(())
        })?;
    }

    /// Malformed non-JSON text, oversized frames, and unsupported frames as the
    /// first inbound message always produce an `error` frame and close cleanly.
    #[test]
    fn session_rejects_malformed_and_non_text_first_frames(
        garbage in "[a-zA-Z0-9_ -]{1,40}",
        kind in 0_u8..3,
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|err| TestCaseError::fail(format!("tokio runtime build failed: {err}")))?;
        rt.block_on(async move {
            let core = WorldCore::new("session-err-test", WorldLimits::default())
                .map_err(|err| TestCaseError::fail(format!("WorldCore::new failed: {err}")))?;
            let hub = WorldHub::single(WorldService::new(WorldHandle::spawn(core), None));
            let first = match kind {
                0 => Inbound::Text(garbage),
                1 => Inbound::Oversized,
                _ => Inbound::Unsupported,
            };
            let mut io = VecSessionIo::new(vec![first]);

            run_session(&hub, &mut io).await;

            prop_assert!(!io.authorized);
            prop_assert_eq!(io.outbound.len(), 1);
            let reply: serde_json::Value = serde_json::from_str(&io.outbound[0])
                .map_err(|err| TestCaseError::fail(format!("invalid error json: {err}")))?;
            prop_assert_eq!(reply["type"].as_str(), Some("error"));
            Ok(())
        })?;
    }

    /// A `preflight_query` frame emits a `preflight_manifest` frame whose
    /// `world_id` matches the named world and carries a non-empty digest.
    #[test]
    fn session_preflight_query_emits_manifest_frame(
        world_name in world_name_strategy(),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|err| TestCaseError::fail(format!("tokio runtime build failed: {err}")))?;
        rt.block_on(async move {
            let core = WorldCore::new(&world_name, WorldLimits::default())
                .map_err(|err| TestCaseError::fail(format!("WorldCore::new failed: {err}")))?;
            let handle = WorldHandle::spawn(core);
            // `preflight_query` now names the capability it pre-flights.
            let (_participant, token) = handle
                .issue("querier", WorldScopes::GUEST)
                .await
                .map_err(|err| TestCaseError::fail(format!("issue failed: {err}")))?;
            let service = WorldService::new(handle, None);
            let hub = WorldHub::single_named(&world_name, service);
            let mut io = VecSessionIo::new(vec![
                Inbound::Text(
                    serde_json::json!({
                        "type": "preflight_query",
                        "capability": token.expose(),
                    })
                    .to_string(),
                ),
                Inbound::Closed,
            ]);

            run_session(&hub, &mut io).await;

            // Serving the manifest verifies the named capability first,
            // which marks the transport authorized (the same pattern as
            // the `info`/`metrics` queries); the session itself stays in
            // the query phase and never joins.
            prop_assert!(io.authorized);
            prop_assert!(!io.outbound.is_empty());
            let reply: serde_json::Value = serde_json::from_str(&io.outbound[0])
                .map_err(|err| TestCaseError::fail(format!("invalid manifest json: {err}")))?;
            prop_assert_eq!(reply["type"].as_str(), Some("preflight_manifest"));
            prop_assert_eq!(reply["manifest"]["world_id"].as_str(), Some(world_name.as_str()));
            prop_assert!(
                reply["manifest_digest"]
                    .as_str()
                    .is_some_and(|d| !d.is_empty())
            );
            Ok(())
        })?;
    }
}
