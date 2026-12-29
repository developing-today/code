//! Cross-module property-based tests for `surface_host` and `portal`.
//!
//! Producer run: 2026-12-26T13:55:04Z (2026-12-26T07:55:04-06:00 America/Chicago)
//! Active model: Gemini (runtime exposes only the generic name `Gemini`)
//! Seed: Gemini|2026-12-26T13:55:04Z|2026-12-26T07:55:04-06:00
//! Refs #4403, Refs #25105

use id_caps::portal::{
    MAX_PORTAL_MESSAGE_BYTES, PORTAL_DELIVER_ACTION, PORTAL_RATE_LIMIT, PORTAL_RATE_WINDOW_MS,
    PORTAL_SEND_ACTION, PortalGrantState, PortalGrants, PortalRateWindow, PortalRefusal,
    audit_for_deliver, audit_for_refusal, audit_for_send, check_portal_message,
};
use id_caps::surface_host::{RetryOutcome, SurfaceHost};
use id_caps::work_surfaces::WorkSurfaces;
use proptest::prelude::*;

fn arb_world_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,14}"
}

proptest! {
    #[test]
    fn retry_outcome_predicates_are_consistent(
        revision in any::<u64>(),
        rejections in any::<u32>(),
    ) {
        let edited = RetryOutcome::Edited { revision, rejections };
        prop_assert!(edited.is_edited());
        prop_assert!(!edited.is_abandoned());
        prop_assert_eq!(edited.revision(), Some(revision));
        prop_assert_eq!(edited.rejections(), rejections);
        prop_assert_eq!(edited.had_conflicts(), rejections > 0);

        let abandoned = RetryOutcome::Abandoned { rejections };
        prop_assert!(!abandoned.is_edited());
        prop_assert!(abandoned.is_abandoned());
        prop_assert_eq!(abandoned.revision(), None);
        prop_assert_eq!(abandoned.rejections(), rejections);
        prop_assert_eq!(abandoned.had_conflicts(), rejections > 0);
    }

    #[test]
    fn surface_host_serializes_fresh_surfaces_and_roundtrips(world in arb_world_id()) {
        let host = SurfaceHost::new(WorkSurfaces::new(&world));
        prop_assert!(host.serializes());
        let observed = host.read(|surfaces| surfaces.world().to_owned());
        prop_assert_eq!(&observed, &world);
        let recovered = host.into_surfaces();
        prop_assert_eq!(recovered.world(), world.as_str());
    }

    #[test]
    fn portal_grants_bilateral_check_and_size_limit(
        from_world in arb_world_id(),
        to_world in arb_world_id(),
        bytes in 0usize..=(MAX_PORTAL_MESSAGE_BYTES + 256),
    ) {
        prop_assume!(from_world != to_world);

        let mut sender = PortalGrants::new();
        let mut receiver = PortalGrants::new();

        // Neither side granted -> SenderNotGranted.
        let r0 = check_portal_message(&sender, &receiver, &from_world, &to_world, bytes);
        prop_assert!(matches!(r0, Err(PortalRefusal::SenderNotGranted { .. })), "expected SenderNotGranted");

        // Sender grants peer, receiver not yet granted -> PeerNotGranted.
        sender.grant(&to_world);
        prop_assert!(sender.allows(&to_world));
        prop_assert_eq!(sender.state(&to_world), Some(PortalGrantState::Granted));
        let r1 = check_portal_message(&sender, &receiver, &from_world, &to_world, bytes);
        prop_assert!(matches!(r1, Err(PortalRefusal::PeerNotGranted { .. })), "expected PeerNotGranted");

        // Bilateral grant -> allowed iff bytes <= MAX_PORTAL_MESSAGE_BYTES.
        receiver.grant(&from_world);
        let r2 = check_portal_message(&sender, &receiver, &from_world, &to_world, bytes);
        if bytes <= MAX_PORTAL_MESSAGE_BYTES {
            prop_assert!(r2.is_ok());
            let send_audit = audit_for_send(&from_world, &to_world, bytes);
            let deliver_audit = audit_for_deliver(&from_world, &to_world, bytes);
            prop_assert_eq!(send_audit.action, PORTAL_SEND_ACTION);
            prop_assert_eq!(deliver_audit.action, PORTAL_DELIVER_ACTION);
            prop_assert_eq!(send_audit.outcome, "accepted");
            prop_assert_eq!(deliver_audit.outcome, "accepted");
        } else {
            prop_assert!(matches!(r2, Err(PortalRefusal::MessageTooLarge { .. })), "expected MessageTooLarge");
            if let Err(ref refusal) = r2 {
                let ref_audit = audit_for_refusal(PORTAL_SEND_ACTION, refusal, &from_world, &to_world, bytes);
                prop_assert_eq!(ref_audit.outcome, "refused");
                prop_assert_eq!(ref_audit.parameters["refusal"].as_str(), Some(refusal.code()));
            }
        }

        // Revoking sender flips state to Revoked and triggers SenderRevoked.
        prop_assert!(sender.revoke(&to_world));
        prop_assert!(!sender.allows(&to_world));
        prop_assert_eq!(sender.state(&to_world), Some(PortalGrantState::Revoked));
        let r3 = check_portal_message(&sender, &receiver, &from_world, &to_world, 1);
        prop_assert!(matches!(r3, Err(PortalRefusal::SenderRevoked { .. })), "expected SenderRevoked");

        // restore_state(None) clears the entry back to ungranted.
        sender.restore_state(&to_world, None);
        prop_assert_eq!(sender.state(&to_world), None);
    }

    #[test]
    fn portal_rate_window_enforces_limit_and_resets_after_window(
        base_ms in 0u64..1_000_000_000u64,
        extra_ms in 0u64..10_000u64,
    ) {
        let mut window = PortalRateWindow::new();
        prop_assert_eq!(window.admitted(), 0);
        for i in 0..PORTAL_RATE_LIMIT {
            let res = window.admit(base_ms);
            prop_assert!(res.is_ok());
            prop_assert_eq!(window.admitted(), i + 1);
        }
        let limited = window.admit(base_ms);
        prop_assert!(matches!(limited, Err(PortalRefusal::RateLimited { .. })), "expected RateLimited");

        // Once PORTAL_RATE_WINDOW_MS has elapsed, a fresh window opens.
        let next_window_ms = base_ms.saturating_add(PORTAL_RATE_WINDOW_MS).saturating_add(extra_ms);
        let reopened = window.admit(next_window_ms);
        prop_assert!(reopened.is_ok());
        prop_assert_eq!(window.admitted(), 1);
    }
}
