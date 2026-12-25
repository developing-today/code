//! Property-based tests for `world_session::view` and
//! `world_session::records_query` wire-level session invariants via the
//! public `run_session` / `SessionIo` / `WorldHub` surface.
//!
//! ABI scope: host-side native Rust property test exercising JSON session
//! frames (`records`, `selected_records`, `records_ticket`, and malformed
//! inbound framing) in-process. Does not export or invoke Wasm32 guest
//! `plaza_*` (`../../../examples/roc-world/ABI.md`), browser Wasm32 `web_*`
//! (`../../../examples/roc-web-wasm/ABI.md`), or native `x64musl` stdio
//! (`../../../examples/roc-stdio/platform.roc`) FFI symbols directly.

use std::collections::VecDeque;

use id_worlds::world::{
    CapabilityBounds, WorldCore, WorldHandle, WorldLimits, WorldScopes,
};
use id_worlds::world_hub::WorldHub;
use id_worlds::world_session::{
    Inbound, MAX_RECORDS_PAGE_BYTES, SessionIo, WorldService, run_session,
};
use proptest::prelude::*;

struct ScriptedIo {
    inbound: VecDeque<Inbound>,
    outbound: Vec<String>,
}

impl ScriptedIo {
    fn from_frames(frames: Vec<Inbound>) -> Self {
        Self {
            inbound: frames.into(),
            outbound: Vec::new(),
        }
    }
}

impl SessionIo for ScriptedIo {
    async fn recv(&mut self) -> Inbound {
        self.inbound.pop_front().unwrap_or(Inbound::Closed)
    }

    async fn send(&mut self, frame: String) -> bool {
        self.outbound.push(frame);
        true
    }
}

fn record_id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_.:-]{1,20}"
}

proptest! {
    #[test]
    fn prop_selected_records_unauthorized_denies_all_without_disclosing_sequence(
        raw_ids in proptest::collection::btree_set(record_id_strategy(), 1..=6),
        request_id in 0u64..=1_000_000u64,
        max_objects in 1usize..=8usize,
        max_bytes in 64usize..=4096usize,
    ) {
        let ids: Vec<String> = raw_ids.into_iter().collect();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        prop_assert!(rt.is_ok());
        let Ok(rt) = rt else {
            return Ok(());
        };

        let result: anyhow::Result<()> = rt.block_on(async {
            let core = WorldCore::new("session-sel-unauth-prop", WorldLimits::default())?;
            let handle = WorldHandle::spawn(core);
            let hub = WorldHub::single(WorldService::new(handle.clone(), None));

            let frame = serde_json::json!({
                "type": "selected_records",
                "capability": "invalid-capability-token",
                "requestId": request_id,
                "ids": ids,
                "maxObjects": max_objects,
                "maxBytes": max_bytes
            });
            let mut io = ScriptedIo::from_frames(vec![Inbound::Text(frame.to_string())]);
            run_session(&hub, &mut io).await;
            handle.shutdown().await?;

            anyhow::ensure!(io.outbound.len() == 1, "expected exactly one reply frame");
            let reply: serde_json::Value = serde_json::from_str(&io.outbound[0])?;
            anyhow::ensure!(reply["type"] == "selected_records");
            anyhow::ensure!(reply["requestId"] == request_id);
            anyhow::ensure!(reply.get("sequence").is_none());
            anyhow::ensure!(reply["records"].as_object().is_some_and(serde_json::Map::is_empty));

            let Some(selection) = reply["selection"].as_array() else {
                anyhow::bail!("missing selection array");
            };
            anyhow::ensure!(selection.len() == ids.len());
            for (item, expected_id) in selection.iter().zip(ids.iter()) {
                anyhow::ensure!(item["id"].as_str() == Some(expected_id.as_str()));
                anyhow::ensure!(item["status"].as_str() == Some("denied"));
            }
            Ok(())
        });
        prop_assert!(result.is_ok());
    }

    #[test]
    fn prop_selected_records_rejects_empty_duplicate_or_overlimit_requests(
        dup_id in record_id_strategy(),
        request_id in 0u64..=100_000u64,
        case_idx in 0u8..=2u8,
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        prop_assert!(rt.is_ok());
        let Ok(rt) = rt else {
            return Ok(());
        };

        let result: anyhow::Result<()> = rt.block_on(async {
            let core = WorldCore::new("session-sel-invalid-prop", WorldLimits::default())?;
            let handle = WorldHandle::spawn(core);
            let hub = WorldHub::single(WorldService::new(handle.clone(), None));

            let (ids, max_bytes) = match case_idx {
                0 => (Vec::new(), 1024usize),
                1 => (vec![dup_id.clone(), dup_id], 1024usize),
                _ => (vec![dup_id], MAX_RECORDS_PAGE_BYTES.saturating_add(1)),
            };
            let frame = serde_json::json!({
                "type": "selected_records",
                "capability": "any-token",
                "requestId": request_id,
                "ids": ids,
                "maxObjects": 4usize,
                "maxBytes": max_bytes
            });
            let mut io = ScriptedIo::from_frames(vec![Inbound::Text(frame.to_string())]);
            run_session(&hub, &mut io).await;
            handle.shutdown().await?;

            anyhow::ensure!(!io.outbound.is_empty(), "expected error frame");
            let reply: serde_json::Value = serde_json::from_str(&io.outbound[0])?;
            anyhow::ensure!(reply["type"] == "error");
            Ok(())
        });
        prop_assert!(result.is_ok());
    }

    #[test]
    fn prop_records_ticket_without_store_returns_error_frame(
        cap in "[a-zA-Z0-9_-]{4,24}",
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        prop_assert!(rt.is_ok());
        let Ok(rt) = rt else {
            return Ok(());
        };

        let result: anyhow::Result<()> = rt.block_on(async {
            let core = WorldCore::new("session-ticket-prop", WorldLimits::default())?;
            let handle = WorldHandle::spawn(core);
            let hub = WorldHub::single(WorldService::new(handle.clone(), None));

            let frame = serde_json::json!({
                "type": "records_ticket",
                "capability": cap
            });
            let mut io = ScriptedIo::from_frames(vec![Inbound::Text(frame.to_string())]);
            run_session(&hub, &mut io).await;
            handle.shutdown().await?;

            anyhow::ensure!(!io.outbound.is_empty(), "expected error reply");
            let reply: serde_json::Value = serde_json::from_str(&io.outbound[0])?;
            anyhow::ensure!(reply["type"] == "error");
            Ok(())
        });
        prop_assert!(result.is_ok());
    }

    #[test]
    fn prop_records_query_with_valid_capability_returns_empty_page_and_sequence(
        prefix in prop::option::of("[a-z]{1,8}"),
        after in prop::option::of("[a-z]{1,8}"),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        prop_assert!(rt.is_ok());
        let Ok(rt) = rt else {
            return Ok(());
        };

        let result: anyhow::Result<()> = rt.block_on(async {
            let mut core = WorldCore::new("session-records-page-prop", WorldLimits::default())?;
            let (_, token) = core.issue_capability(
                "reader",
                WorldScopes::GUEST,
                CapabilityBounds::default(),
            )?;
            let handle = WorldHandle::spawn(core);
            let hub = WorldHub::single(WorldService::new(handle.clone(), None));

            let frame = serde_json::json!({
                "type": "records",
                "capability": token.expose(),
                "prefix": prefix,
                "after": after
            });
            let mut io = ScriptedIo::from_frames(vec![Inbound::Text(frame.to_string())]);
            run_session(&hub, &mut io).await;
            handle.shutdown().await?;

            anyhow::ensure!(io.outbound.len() == 1, "expected records reply");
            let reply: serde_json::Value = serde_json::from_str(&io.outbound[0])?;
            anyhow::ensure!(reply["type"] == "records");
            anyhow::ensure!(reply["sequence"].is_u64());
            anyhow::ensure!(reply["records"].as_object().is_some_and(serde_json::Map::is_empty));
            anyhow::ensure!(reply["next_after"].is_null());
            Ok(())
        });
        prop_assert!(result.is_ok());
    }

    #[test]
    fn prop_inbound_oversized_or_unsupported_frames_close_session_safely(
        variant in 0u8..=2u8,
        payload in proptest::collection::vec(any::<u8>(), 0..=32),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        prop_assert!(rt.is_ok());
        let Ok(rt) = rt else {
            return Ok(());
        };

        let result: anyhow::Result<()> = rt.block_on(async {
            let core = WorldCore::new("session-inbound-err-prop", WorldLimits::default())?;
            let handle = WorldHandle::spawn(core);
            let hub = WorldHub::single(WorldService::new(handle.clone(), None));

            let inbound = match variant {
                0 => Inbound::Oversized,
                1 => Inbound::Unsupported,
                _ => Inbound::Bytes(payload),
            };
            let mut io = ScriptedIo::from_frames(vec![inbound]);
            run_session(&hub, &mut io).await;
            handle.shutdown().await?;

            anyhow::ensure!(!io.outbound.is_empty(), "expected error frame");
            let reply: serde_json::Value = serde_json::from_str(&io.outbound[0])?;
            anyhow::ensure!(reply["type"] == "error");
            Ok(())
        });
        prop_assert!(result.is_ok());
    }
}
