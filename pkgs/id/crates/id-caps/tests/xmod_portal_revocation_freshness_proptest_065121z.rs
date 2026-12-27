//! Cross-module property-based tests for `id_caps::portal` and
//! `id_caps::revocation_freshness`.
//!
//! Verifies mutual portal grant admission, rate-window saturation and reset,
//! refusal ordering and audit shapes, and fail-closed revocation-freshness
//! contracts over confirmed and unconfirmed policy positions.
//!
//! Refs #4403, #25105.

use id_caps::portal::{
    MAX_PORTAL_MESSAGE_BYTES, PORTAL_DELIVER_ACTION, PORTAL_RATE_LIMIT, PORTAL_RATE_WINDOW_MS,
    PORTAL_SEND_ACTION, PortalGrantState, PortalGrants, PortalRateWindow, PortalRefusal,
    audit_for_deliver, audit_for_refusal, audit_for_send, check_portal_message,
};
use id_caps::revocation_freshness::{
    FreshnessContract, FreshnessDecision, FreshnessRefusal, NamespaceContracts, PolicyPosition,
};
use id_caps::world_facts::Frontier;
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn portal_mutual_grant_rate_window_and_freshness_serve_compose(
        world_a_suffix in "[a-z0-9]{1,8}",
        world_b_suffix in "[a-z0-9]{1,8}",
        msg_bytes in 0_usize..=MAX_PORTAL_MESSAGE_BYTES,
        t0_ms in 1_000_u64..1_000_000_u64,
        max_age_secs in 1_u64..=3_600_u64,
        elapsed_frac in 0_u64..=100_u64,
        confirmed_at in 1_000_u64..1_000_000_u64,
    ) {
        let from_world = format!("world-a-{world_a_suffix}");
        let to_world = format!("world-b-{world_b_suffix}");

        let mut sender_grants = PortalGrants::new();
        let mut receiver_grants = PortalGrants::new();
        sender_grants.grant(&to_world);
        receiver_grants.grant(&from_world);

        prop_assert!(sender_grants.allows(&to_world));
        prop_assert!(receiver_grants.allows(&from_world));
        prop_assert!(
            check_portal_message(&sender_grants, &receiver_grants, &from_world, &to_world, msg_bytes)
                .is_ok()
        );

        let send_audit = audit_for_send(&from_world, &to_world, msg_bytes);
        prop_assert_eq!(send_audit.action, PORTAL_SEND_ACTION);
        prop_assert_eq!(send_audit.outcome, "accepted");

        let deliver_audit = audit_for_deliver(&from_world, &to_world, msg_bytes);
        prop_assert_eq!(deliver_audit.action, PORTAL_DELIVER_ACTION);
        prop_assert_eq!(deliver_audit.outcome, "accepted");

        // Rate window admits exactly PORTAL_RATE_LIMIT messages in one window,
        // refuses the next without consuming quota, and resets after PORTAL_RATE_WINDOW_MS.
        let mut window = PortalRateWindow::new();
        for step in 0..PORTAL_RATE_LIMIT {
            prop_assert!(window.admit(t0_ms + u64::from(step)).is_ok());
        }
        prop_assert_eq!(window.admitted(), PORTAL_RATE_LIMIT);
        prop_assert_eq!(
            window.admit(t0_ms + u64::from(PORTAL_RATE_LIMIT)),
            Err(PortalRefusal::RateLimited {
                limit: PORTAL_RATE_LIMIT,
                window_ms: PORTAL_RATE_WINDOW_MS,
            })
        );
        prop_assert_eq!(window.admitted(), PORTAL_RATE_LIMIT);

        let next_window_ms = t0_ms.saturating_add(PORTAL_RATE_WINDOW_MS);
        prop_assert!(window.admit(next_window_ms).is_ok());
        prop_assert_eq!(window.admitted(), 1);

        // Freshness contract serves confirmed positions within max_age_secs.
        let mut contracts = NamespaceContracts::new();
        let contract = FreshnessContract::max_age(max_age_secs);
        prop_assert!(contract.is_fail_closed());
        contracts.declare(&from_world, contract);

        let age = (max_age_secs * elapsed_frac) / 100;
        let now = confirmed_at.saturating_add(age);
        let pos = PolicyPosition::confirmed(Frontier::default(), confirmed_at);
        let decision = contracts.decide(&from_world, &pos, now);
        prop_assert!(decision.is_served());
        if let FreshnessDecision::Serve(read_pos) = decision {
            prop_assert_eq!(read_pos.namespace, from_world);
            prop_assert_eq!(read_pos.confirmed_at, Some(confirmed_at));
            prop_assert_eq!(read_pos.age_secs, Some(age));
            prop_assert!(!read_pos.describe().is_empty());
        }
    }

    #[test]
    fn portal_refusal_precedence_and_freshness_fail_closed_refusals(
        extra_bytes in 1_usize..=4_096_usize,
        max_age_secs in 1_u64..=3_600_u64,
        over_age in 1_u64..=3_600_u64,
        confirmed_at in 10_000_u64..1_000_000_u64,
        skew in 1_u64..=1_000_u64,
    ) {
        let oversize = MAX_PORTAL_MESSAGE_BYTES + extra_bytes;
        let mut sender = PortalGrants::new();
        let mut receiver = PortalGrants::new();

        // Grant checks run before MessageTooLarge.
        let err_ungranted = check_portal_message(&sender, &receiver, "w-from", "w-to", oversize);
        prop_assert_eq!(
            err_ungranted,
            Err(PortalRefusal::SenderNotGranted {
                peer: "w-to".to_owned(),
            })
        );

        sender.grant("w-to");
        let err_peer_ungranted = check_portal_message(&sender, &receiver, "w-from", "w-to", oversize);
        prop_assert_eq!(
            err_peer_ungranted,
            Err(PortalRefusal::PeerNotGranted {
                peer: "w-from".to_owned(),
            })
        );

        receiver.grant("w-from");
        let err_oversize = check_portal_message(&sender, &receiver, "w-from", "w-to", oversize);
        prop_assert_eq!(
            err_oversize,
            Err(PortalRefusal::MessageTooLarge {
                bytes: oversize,
                max: MAX_PORTAL_MESSAGE_BYTES,
            })
        );

        // Revocation overrides prior grants and records exact audit refusal code.
        prop_assert!(sender.revoke("w-to"));
        let err_revoked = check_portal_message(&sender, &receiver, "w-from", "w-to", 64);
        prop_assert_eq!(
            err_revoked.clone(),
            Err(PortalRefusal::SenderRevoked {
                peer: "w-to".to_owned(),
            })
        );
        if let Err(refusal) = err_revoked {
            let audit = audit_for_refusal(PORTAL_SEND_ACTION, &refusal, "w-from", "w-to", 64);
            prop_assert_eq!(audit.outcome, "refused");
            prop_assert_eq!(
                audit.parameters.get("refusal").and_then(serde_json::Value::as_str),
                Some(refusal.code())
            );
        }

        // Fail-closed freshness refusals: NeverConfirmed, Stale, and ConfirmedInFuture.
        let mut contracts = NamespaceContracts::new();
        contracts.declare("ns.strict", FreshnessContract::max_age(max_age_secs));

        let unconf = PolicyPosition::unconfirmed(Frontier::default());
        prop_assert_eq!(
            contracts.decide("ns.strict", &unconf, confirmed_at),
            FreshnessDecision::Refuse(FreshnessRefusal::NeverConfirmed)
        );

        let stale_now = confirmed_at.saturating_add(max_age_secs).saturating_add(over_age);
        let stale_pos = PolicyPosition::confirmed(Frontier::default(), confirmed_at);
        let stale_dec = contracts.decide("ns.strict", &stale_pos, stale_now);
        prop_assert!(matches!(
            stale_dec,
            FreshnessDecision::Refuse(FreshnessRefusal::Stale { age_secs, max_age_secs: lim })
                if age_secs == max_age_secs + over_age && lim == max_age_secs
        ), "expected Stale");

        let future_pos = PolicyPosition::confirmed(Frontier::default(), confirmed_at + skew);
        let future_dec = contracts.decide("ns.strict", &future_pos, confirmed_at);
        prop_assert_eq!(
            future_dec,
            FreshnessDecision::Refuse(FreshnessRefusal::ConfirmedInFuture {
                confirmed_at: confirmed_at + skew,
                now: confirmed_at,
            })
        );
    }

    #[test]
    fn portal_restore_state_roundtrip_and_stricter_of_symmetry(
        age_a in 1_u64..=10_000_u64,
        age_b in 1_u64..=10_000_u64,
        peer_suffix in "[a-z0-9]{1,8}",
    ) {
        let peer = format!("peer-{peer_suffix}");
        let mut grants = PortalGrants::new();
        prop_assert_eq!(grants.state(&peer), None);

        grants.restore_state(&peer, Some(PortalGrantState::Granted));
        prop_assert_eq!(grants.state(&peer), Some(PortalGrantState::Granted));
        prop_assert!(grants.allows(&peer));

        grants.restore_state(&peer, Some(PortalGrantState::Revoked));
        prop_assert_eq!(grants.state(&peer), Some(PortalGrantState::Revoked));
        prop_assert!(!grants.allows(&peer));

        grants.restore_state(&peer, None);
        prop_assert_eq!(grants.state(&peer), None);

        let ca = FreshnessContract::max_age(age_a);
        let cb = FreshnessContract::max_age(age_b);
        let ab = ca.stricter_of(&cb);
        let ba = cb.stricter_of(&ca);
        prop_assert_eq!(ab.clone(), ba);
        if let Ok(strict) = ab {
            prop_assert_eq!(strict.max_age_secs(), Some(age_a.min(age_b)));
        }

        let mut contracts = NamespaceContracts::with_default(FreshnessContract::serve_and_name());
        contracts.declare(&peer, ca);
        prop_assert!(contracts.is_declared(&peer));
        prop_assert_eq!(contracts.declared_count(), 1);
        prop_assert!(contracts.undeclare(&peer).is_some());
        prop_assert!(!contracts.is_declared(&peer));
        prop_assert_eq!(contracts.contract_for(&peer), contracts.default_contract());
    }
}
