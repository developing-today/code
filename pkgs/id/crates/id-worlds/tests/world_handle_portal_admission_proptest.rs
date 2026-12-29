//! Property-based tests for `world/handle/portal.rs` and
//! `world/handle/admission.rs` (`id-worlds` Wave 33 audit, Refs #20785).
//!
//! Exercises F12.14 portal grant lifecycle, precheck refusal vs missing-sink
//! `Unavailable` classification, ungranted delivery refusal, and multi-verb
//! admission-lock versioning, acyclic vs 2-hop cyclic indirect references,
//! and authority enforcement under default crate features.
//!
//! ABI drift-audit boundary (`Refs #20792`, `Refs #20785`): this Rust
//! property-test suite exercises in-process `id-worlds` portal grants
//! (`pkgs/id/crates/id-worlds/src/world/handle/portal.rs`) and admission locks
//! (`pkgs/id/crates/id-worlds/src/world/handle/admission.rs`) with zero
//! `extern "C"`, `#[no_mangle]`, or `roc_fx_*` FFI exports; Roc host ABI
//! contracts remain governed by `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/platform.roc`, and
//! `pkgs/id/examples/roc-stdio/platform.roc`.

use id_caps::admission_lock::{LockExpr, LockRef, Verb};
use id_worlds::world::{
    Authority, PortalGrantState, PortalGrants, PortalSendError, WorldCore, WorldHandle, WorldLimits,
};
use proptest::prelude::*;

fn peer_world_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{2,20}"
}

fn tag_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,18}"
}

fn fresh_handle(name: &str) -> Result<WorldHandle, TestCaseError> {
    let core = WorldCore::new(name, WorldLimits::default())
        .map_err(|err| TestCaseError::fail(format!("WorldCore::new failed: {err}")))?;
    Ok(WorldHandle::spawn(core))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// Portal grants start empty, `admin_set_portal_grant(peer, true)` updates
    /// the grant book consistently with `portal_grants()`, revoking a live
    /// grant leaves a `Revoked` tombstone in the book, and revoking an
    /// ungranted peer is an idempotent no-op.
    #[test]
    fn portal_grant_set_and_revoke_roundtrip(peer in peer_world_strategy()) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|err| TestCaseError::fail(format!("tokio runtime build failed: {err}")))?;
        rt.block_on(async move {
            let handle = fresh_handle("portal-grants")?;

            let initial = handle
                .portal_grants()
                .await
                .map_err(|err| TestCaseError::fail(format!("portal_grants failed: {err}")))?;
            prop_assert_eq!(initial, PortalGrants::default());

            // Revoking a peer that was never granted is a no-op.
            let noop = handle
                .admin_set_portal_grant(peer.clone(), false)
                .await
                .map_err(|err| TestCaseError::fail(format!("noop revoke failed: {err}")))?;
            prop_assert_eq!(noop, PortalGrants::default());

            // Granting changes the book and matches a subsequent read.
            let granted = handle
                .admin_set_portal_grant(peer.clone(), true)
                .await
                .map_err(|err| TestCaseError::fail(format!("grant failed: {err}")))?;
            prop_assert_ne!(granted.clone(), PortalGrants::default());

            let observed = handle
                .portal_grants()
                .await
                .map_err(|err| TestCaseError::fail(format!("portal_grants after set failed: {err}")))?;
            prop_assert_eq!(observed, granted);

            // Revoking a live grant leaves an auditable `Revoked`
            // tombstone in the book (a revoked grant refuses differently
            // from one that never existed); it does not return the book
            // to the empty default.
            let revoked = handle
                .admin_set_portal_grant(peer.clone(), false)
                .await
                .map_err(|err| TestCaseError::fail(format!("revoke failed: {err}")))?;
            let mut expected_revoked = PortalGrants::default();
            expected_revoked.grant(&peer);
            prop_assert!(expected_revoked.revoke(&peer));
            prop_assert_eq!(revoked.state(&peer), Some(PortalGrantState::Revoked));
            prop_assert_eq!(revoked, expected_revoked);
            Ok(())
        })?;
    }

    /// Sending a portal message to an ungranted peer is refused in Phase 1
    /// (`PortalSendError::Refused`), whereas sending to a granted peer with no
    /// installed transport sink fails in Phase 2 (`PortalSendError::Unavailable`),
    /// never as a policy refusal. Delivering from an ungranted source is
    /// refused with `PortalSendError::Refused`.
    #[test]
    fn portal_send_and_delivery_error_classification(
        peer in peer_world_strategy(),
        message in "[a-zA-Z0-9 _.,!?-]{1,64}",
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|err| TestCaseError::fail(format!("tokio runtime build failed: {err}")))?;
        rt.block_on(async move {
            let handle = fresh_handle("portal-classify")?;

            // Phase 1 refusal when peer is not granted.
            let ungranted_send = handle
                .send_portal_message(peer.clone(), message.clone())
                .await;
            prop_assert!(matches!(ungranted_send, Err(PortalSendError::Refused(_))));

            // Ungranted inbound delivery is refused by policy.
            let ungranted_deliver = handle
                .deliver_portal_message(peer.clone(), message.clone())
                .await;
            prop_assert!(matches!(ungranted_deliver, Err(PortalSendError::Refused(_))));

            // Once granted locally, missing transport sink surfaces Unavailable.
            let _book = handle
                .admin_set_portal_grant(peer.clone(), true)
                .await
                .map_err(|err| TestCaseError::fail(format!("grant failed: {err}")))?;
            let no_sink = handle.send_portal_message(peer, message).await;
            prop_assert!(matches!(no_sink, Err(PortalSendError::Unavailable(_))));
            Ok(())
        })?;
    }

    /// Setting locks on distinct verbs maintains independent version counters,
    /// clearing one verb leaves the other intact, acyclic indirect `Lock`
    /// references are accepted, and a 2-hop mutual cycle (`Enter <-> Speak`)
    /// is always refused.
    #[test]
    fn admission_locks_multi_verb_independence_and_two_hop_cycle_refusal(
        tag_enter in tag_strategy(),
        tag_speak in tag_strategy(),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|err| TestCaseError::fail(format!("tokio runtime build failed: {err}")))?;
        rt.block_on(async move {
            let handle = fresh_handle("admit-multi-verb")?;

            let enter_lock = LockExpr::AllOf(vec![LockExpr::Tag(tag_enter)]);
            let v_enter_1 = handle
                .set_world_lock(Authority::Admin, Verb::Enter, enter_lock.clone())
                .await
                .map_err(|err| TestCaseError::fail(format!("set Enter lock failed: {err}")))?;
            prop_assert_eq!(v_enter_1, 1);

            // Speak references Enter (acyclic 1-hop) — allowed.
            let speak_ref_enter = LockExpr::AnyOf(vec![
                LockExpr::Tag(tag_speak),
                LockExpr::Lock(LockRef {
                    domain: "world".to_owned(),
                    verb: Verb::Enter,
                }),
            ]);
            let v_speak_1 = handle
                .set_world_lock(Authority::Admin, Verb::Speak, speak_ref_enter)
                .await
                .map_err(|err| TestCaseError::fail(format!("set Speak lock failed: {err}")))?;
            prop_assert_eq!(v_speak_1, 1);

            // Updating Enter to reference Speak forms a 2-hop cycle — refused.
            let cycle = LockExpr::Lock(LockRef {
                domain: "world".to_owned(),
                verb: Verb::Speak,
            });
            let cycle_res = handle
                .set_world_lock(Authority::Admin, Verb::Enter, cycle)
                .await;
            prop_assert!(cycle_res.is_err());

            // Clearing Speak leaves Enter untouched at version 1.
            let cleared = handle
                .clear_world_lock(Authority::Admin, Verb::Speak)
                .await
                .map_err(|err| TestCaseError::fail(format!("clear Speak failed: {err}")))?;
            prop_assert!(cleared);

            let remaining = handle
                .world_locks(Authority::Admin)
                .await
                .map_err(|err| TestCaseError::fail(format!("world_locks failed: {err}")))?;
            prop_assert_eq!(remaining.len(), 1);
            prop_assert_eq!(remaining[0].verb, Verb::Enter);
            prop_assert_eq!(remaining[0].version, 1);
            prop_assert_eq!(remaining[0].lock.clone(), enter_lock);

            // Non-admin signer is refused for lock/tag mutations.
            let stranger = Authority::Signed("b".repeat(64));
            prop_assert!(handle.world_locks(stranger.clone()).await.is_err());
            prop_assert!(
                handle
                    .test_world_lock(stranger.clone(), Verb::Enter, "acct", None)
                    .await
                    .is_err()
            );
            prop_assert!(
                handle
                    .add_tag(stranger.clone(), "acct", "vip")
                    .await
                    .is_err()
            );
            prop_assert!(handle.remove_tag(stranger, "acct", "vip").await.is_err());
            Ok(())
        })?;
    }
}
