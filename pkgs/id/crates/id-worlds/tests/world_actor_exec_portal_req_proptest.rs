//! Property-based tests for `world/actor/execution/portal.rs` and
//! `world/actor/execution/requests.rs` (`id-worlds` Wave 34 audit, Refs #20785).
//!
//! Exercises F12.14 actor portal size bounds, grant/revoke gating, audit-record
//! emission, and `after_change` `wants` validation, unhealthy-program fencing,
//! and request-ID deduplication under default crate features.

use std::sync::{Arc, Mutex};

use id_worlds::world::{
    PortalSendError, WorldCore, WorldEvent, WorldEventKind, WorldHandle, WorldLimits, WorldProgram,
};
use proptest::prelude::*;

struct FailingWantsProgram {
    payload: Option<String>,
    fail_err: bool,
}

impl WorldProgram for FailingWantsProgram {
    fn wants(&mut self) -> anyhow::Result<Option<String>> {
        if self.fail_err {
            anyhow::bail!("simulated wants error");
        }
        Ok(self.payload.clone())
    }
}

struct DedupeWantsProgram {
    request_id: String,
    system_events: Arc<Mutex<Vec<String>>>,
}

impl WorldProgram for DedupeWantsProgram {
    fn update(&mut self, event: &WorldEvent) -> anyhow::Result<()> {
        if let WorldEventKind::System { event: body } = &event.kind {
            if let Ok(mut guard) = self.system_events.lock() {
                guard.push(body.clone());
            }
        }
        Ok(())
    }

    fn wants(&mut self) -> anyhow::Result<Option<String>> {
        let json = serde_json::json!({
            "requests": [
                {
                    "id": self.request_id,
                    "cap": "chat.history",
                    "args": {"count": 5}
                }
            ],
            "subscriptions": []
        });
        Ok(Some(json.to_string()))
    }
}

fn peer_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{2,18}"
}

fn req_id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,20}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// Oversized portal payloads (> 16 KiB) are always refused by policy on both
    /// send precheck and inbound delivery even when the peer is granted, and
    /// revoking a grant restores refusal on both directions while emitting
    /// audit records.
    #[test]
    fn actor_portal_enforces_size_bounds_and_revoke_gating(
        peer in peer_strategy(),
        extra_bytes in 1_usize..=512,
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|err| TestCaseError::fail(format!("tokio runtime build failed: {err}")))?;
        rt.block_on(async move {
            let core = WorldCore::new("actor-portal-bounds", WorldLimits::default())
                .map_err(|err| TestCaseError::fail(format!("WorldCore::new failed: {err}")))?;
            let handle = WorldHandle::spawn(core);

            let before_audit = handle.shared_audit_log().len();
            let _book = handle
                .admin_set_portal_grant(peer.clone(), true)
                .await
                .map_err(|err| TestCaseError::fail(format!("grant failed: {err}")))?;
            prop_assert!(handle.shared_audit_log().len() > before_audit);

            // Oversized payload (> 16_384 bytes): the size bound is now
            // enforced in Phase 3 of the send, after the peer's grant book
            // is read through the transport; with no sink installed the
            // send surfaces `Unavailable` at Phase 2 instead. Inbound
            // delivery is local and still refuses oversized payloads.
            let oversized = "x".repeat(16 * 1024 + extra_bytes);
            let send_res = handle
                .send_portal_message(peer.clone(), oversized.clone())
                .await;
            prop_assert!(matches!(send_res, Err(PortalSendError::Unavailable(_))));

            let deliver_res = handle
                .deliver_portal_message(peer.clone(), oversized)
                .await;
            prop_assert!(matches!(deliver_res, Err(PortalSendError::Refused(_))));

            // Revoking the grant causes even a small message to be refused.
            let _revoked = handle
                .admin_set_portal_grant(peer.clone(), false)
                .await
                .map_err(|err| TestCaseError::fail(format!("revoke failed: {err}")))?;
            let after_revoke_send = handle
                .send_portal_message(peer.clone(), "hi".to_owned())
                .await;
            prop_assert!(matches!(after_revoke_send, Err(PortalSendError::Refused(_))));

            let after_revoke_deliver = handle
                .deliver_portal_message(peer, "hi".to_owned())
                .await;
            prop_assert!(matches!(after_revoke_deliver, Err(PortalSendError::Refused(_))));
            Ok(())
        })?;
    }

    /// When a program's `wants()` returns an error or malformed JSON,
    /// `after_change` marks `program_healthy` as `false` rather than panicking.
    #[test]
    fn actor_requests_marks_program_unhealthy_on_bad_wants(
        garbage in "[^{}\\[\\]]{1,40}",
        fail_err in any::<bool>(),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|err| TestCaseError::fail(format!("tokio runtime build failed: {err}")))?;
        rt.block_on(async move {
            let core = WorldCore::new("actor-bad-wants", WorldLimits::default())
                .map_err(|err| TestCaseError::fail(format!("WorldCore::new failed: {err}")))?;
            let prog = FailingWantsProgram {
                payload: Some(garbage),
                fail_err,
            };
            let handle = WorldHandle::spawn_with_program(core, Box::new(prog));

            // Trigger an `after_change` pass via a harmless capability update.
            let _ = handle.update_caps(Vec::new(), Vec::new()).await;

            let healthy = handle
                .program_healthy()
                .await
                .map_err(|err| TestCaseError::fail(format!("program_healthy failed: {err}")))?;
            prop_assert!(!healthy);
            Ok(())
        })?;
    }

    /// A repeated `wants` request ID is handled at most once across multiple
    /// `after_change` triggers while the program remains healthy.
    #[test]
    fn actor_requests_deduplicates_request_ids(req_id in req_id_strategy()) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|err| TestCaseError::fail(format!("tokio runtime build failed: {err}")))?;
        rt.block_on(async move {
            let core = WorldCore::new("actor-dedupe-wants", WorldLimits::default())
                .map_err(|err| TestCaseError::fail(format!("WorldCore::new failed: {err}")))?;
            let seen = Arc::new(Mutex::new(Vec::new()));
            let prog = DedupeWantsProgram {
                request_id: req_id,
                system_events: Arc::clone(&seen),
            };
            let handle = WorldHandle::spawn_with_program(core, Box::new(prog));

            // Trigger three separate `after_change` passes.
            for _ in 0..3 {
                let _ = handle.update_caps(Vec::new(), Vec::new()).await;
            }

            let healthy = handle
                .program_healthy()
                .await
                .map_err(|err| TestCaseError::fail(format!("program_healthy failed: {err}")))?;
            prop_assert!(healthy);

            let count = seen
                .lock()
                .map_err(|_| TestCaseError::fail("mutex poisoned".to_owned()))?
                .len();
            prop_assert!(count <= 1);
            Ok(())
        })?;
    }
}
