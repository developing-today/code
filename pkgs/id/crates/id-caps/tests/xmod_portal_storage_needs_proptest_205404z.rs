//! Cross-module property tests for `portal` and `storage_needs`.
//!
//! Run telemetry:
//! - Model: Gemini (generic runtime name)
//! - Run UTC: 2026-12-25T20:54:04Z (America/Chicago: 2026-12-25T14:54:04-06:00)
//! - Seed: Gemini|2026-12-25T20:54:04Z|2026-12-25T14:54:04-06:00
//! - Slice: `portal.rs` (#03) x `storage_needs.rs` (#04)

use id_caps::portal::{
    MAX_PORTAL_MESSAGE_BYTES, PORTAL_DELIVER_ACTION, PORTAL_RATE_LIMIT, PORTAL_RATE_WINDOW_MS,
    PORTAL_SEND_ACTION, PortalGrantState, PortalGrants, PortalRateWindow, PortalRefusal,
    audit_for_deliver, audit_for_refusal, audit_for_send, check_portal_message,
};
use id_caps::storage_needs::{NeedKind, storage_needs_from_app_toml};
use proptest::prelude::*;

fn arb_world_name() -> impl Strategy<Value = String> {
    "world-[a-z0-9]{1,8}"
}

fn arb_need_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_]{0,12}"
}

proptest! {
    #[test]
    fn portal_mutual_grant_precedes_bounds_and_self_send_fails_closed(
        world_a in arb_world_name(),
        world_b in arb_world_name(),
        sender_granted in any::<bool>(),
        sender_revoked in any::<bool>(),
        receiver_granted in any::<bool>(),
        receiver_revoked in any::<bool>(),
        msg_bytes in 0usize..=(MAX_PORTAL_MESSAGE_BYTES + 256),
    ) {
        let mut sender = PortalGrants::new();
        let mut receiver = PortalGrants::new();

        if sender_granted {
            sender.grant(&world_b);
            if sender_revoked {
                prop_assert!(sender.revoke(&world_b));
            }
        }
        if receiver_granted {
            receiver.grant(&world_a);
            if receiver_revoked {
                prop_assert!(receiver.revoke(&world_a));
            }
        }

        let self_res = check_portal_message(&sender, &sender, &world_a, &world_a, 16);
        prop_assert!(matches!(self_res, Err(PortalRefusal::SenderNotGranted { .. })), "expected SenderNotGranted");

        if world_a == world_b {
            return Ok(());
        }

        let res = check_portal_message(&sender, &receiver, &world_a, &world_b, msg_bytes);
        match (sender.state(&world_b), receiver.state(&world_a)) {
            (None, _) => {
                prop_assert_eq!(res.as_ref().err().map(PortalRefusal::code), Some("portal.sender_not_granted"));
            }
            (Some(PortalGrantState::Revoked), _) => {
                prop_assert_eq!(res.as_ref().err().map(PortalRefusal::code), Some("portal.sender_revoked"));
            }
            (Some(PortalGrantState::Granted), None) => {
                prop_assert_eq!(res.as_ref().err().map(PortalRefusal::code), Some("portal.peer_not_granted"));
            }
            (Some(PortalGrantState::Granted), Some(PortalGrantState::Revoked)) => {
                prop_assert_eq!(res.as_ref().err().map(PortalRefusal::code), Some("portal.peer_revoked"));
            }
            (Some(PortalGrantState::Granted), Some(PortalGrantState::Granted)) => {
                if msg_bytes > MAX_PORTAL_MESSAGE_BYTES {
                    prop_assert_eq!(
                        res.as_ref().err().map(PortalRefusal::code),
                        Some("portal.message_too_large")
                    );
                } else {
                    prop_assert!(res.is_ok());
                }
            }
        }
    }

    #[test]
    fn portal_rate_window_bounds_admissions_and_resets_after_window(
        start_ms in 0u64..=10_000_000,
        step_ms in 0u64..=100,
    ) {
        let mut window = PortalRateWindow::new();
        for i in 0..PORTAL_RATE_LIMIT {
            let ts = start_ms + (u64::from(i) * step_ms).min(PORTAL_RATE_WINDOW_MS - 1);
            prop_assert!(window.admit(ts).is_ok());
        }
        prop_assert_eq!(window.admitted(), PORTAL_RATE_LIMIT);

        let blocked = window.admit(start_ms + PORTAL_RATE_WINDOW_MS - 1);
        prop_assert!(matches!(blocked, Err(PortalRefusal::RateLimited { .. })), "expected RateLimited");
        prop_assert_eq!(window.admitted(), PORTAL_RATE_LIMIT);

        let next_window = window.admit(start_ms + PORTAL_RATE_WINDOW_MS);
        prop_assert!(next_window.is_ok());
        prop_assert_eq!(window.admitted(), 1);
    }

    #[test]
    fn storage_needs_parses_ephemeral_and_kv_and_rejects_invalid_blob_bounds(
        need_name in arb_need_name(),
        max_bytes in 1u64..=10_000_000,
        durable_kv in any::<bool>(),
        blob_total in 1u64..=100_000,
        extra_obj in 1u64..=10_000,
    ) {
        let toml_src = if durable_kv {
            format!(
                "[storage.needs.{need_name}]\nkind = \"kv_scoped\"\nscope = \"world\"\nmax_bytes = {max_bytes}\natomic_batch = true\n"
            )
        } else {
            format!(
                "[storage.needs.{need_name}]\nkind = \"ephemeral_session_scratch\"\nmax_bytes = {max_bytes}\n"
            )
        };

        let parsed = storage_needs_from_app_toml(&toml_src);
        prop_assert!(parsed.is_ok());
        if let Ok(needs) = parsed {
            prop_assert!(!needs.is_empty());
            prop_assert_eq!(needs.is_ephemeral_only(), !durable_kv);
            if let Some(entry) = needs.needs.get(&need_name) {
                let expected_kind = if durable_kv {
                    NeedKind::KvScoped
                } else {
                    NeedKind::EphemeralSessionScratch
                };
                prop_assert_eq!(entry.spec.kind(), expected_kind);
                prop_assert!(entry.required);
            }
        }

        let bad_blob_obj = blob_total + extra_obj;
        let bad_blob_toml = format!(
            "[storage.needs.{need_name}]\nkind = \"blob_quota\"\nscope = \"world\"\nmax_total_bytes = {blob_total}\nmax_object_bytes = {bad_blob_obj}\naccess = \"world_members\"\n"
        );
        prop_assert!(storage_needs_from_app_toml(&bad_blob_toml).is_err());
    }

    #[test]
    fn portal_audit_shapes_stay_consistent_across_storage_postures(
        world_a in arb_world_name(),
        world_b in arb_world_name(),
        msg_bytes in 1usize..=MAX_PORTAL_MESSAGE_BYTES,
    ) {
        let send_shape = audit_for_send(&world_a, &world_b, msg_bytes);
        let deliver_shape = audit_for_deliver(&world_a, &world_b, msg_bytes);
        prop_assert_eq!(send_shape.action, PORTAL_SEND_ACTION);
        prop_assert_eq!(deliver_shape.action, PORTAL_DELIVER_ACTION);

        let refusal = PortalRefusal::SenderNotGranted { peer: world_b.clone() };
        let ref_shape = audit_for_refusal(PORTAL_SEND_ACTION, &refusal, &world_a, &world_b, msg_bytes);
        prop_assert_eq!(ref_shape.action, PORTAL_SEND_ACTION);
    }
}
