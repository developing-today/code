//! Cross-module property-based tests for `membrane`, `portal`, and `transport_suitability`.
//!
//! Run 51 (`20261224-080210z`), Refs #20785, Refs #4403.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_caps::composition_purity::CompositionMode;
use id_caps::membrane::{Boundary, HandleId, Membrane, MembraneError};
use id_caps::portal::{
    MAX_PORTAL_MESSAGE_BYTES, PORTAL_DELIVER_ACTION, PORTAL_RATE_LIMIT, PORTAL_RATE_WINDOW_MS,
    PORTAL_SEND_ACTION, PortalGrantState, PortalGrants, PortalRateWindow, PortalRefusal,
    audit_for_deliver, audit_for_refusal, audit_for_send, check_portal_message,
};
use id_caps::transport_suitability::{
    ClientTransport, DeliveryCarrier, LatencyClass, MAX_CARRIER_TIER, MAX_COMFORTABLE_RTT_MS,
    MAX_TICK_HZ, MAX_WARNING_CHARS, TransportSuitability, TransportWarningKind,
    transport_preflight,
};
use proptest::prelude::*;

fn arb_boundary() -> impl Strategy<Value = Boundary> {
    prop_oneof![
        Just(Boundary::from(CompositionMode::Embed)),
        Just(Boundary::from(CompositionMode::Integrate)),
        Just(Boundary::ExternalBridge),
    ]
}

fn arb_grant_state() -> impl Strategy<Value = Option<PortalGrantState>> {
    prop_oneof![
        Just(None),
        Just(Some(PortalGrantState::Granted)),
        Just(Some(PortalGrantState::Revoked)),
    ]
}

fn arb_latency_class() -> impl Strategy<Value = LatencyClass> {
    prop_oneof![
        Just(LatencyClass::Realtime),
        Just(LatencyClass::Interactive),
        Just(LatencyClass::TurnBased),
        Just(LatencyClass::Async),
    ]
}

fn arb_carrier() -> impl Strategy<Value = DeliveryCarrier> {
    prop::sample::select(DeliveryCarrier::BEST_FIRST.to_vec())
}

fn arb_valid_suitability() -> impl Strategy<Value = TransportSuitability> {
    (
        arb_latency_class(),
        prop::option::of(1u32..=MAX_TICK_HZ),
        prop::option::of(1u32..=MAX_COMFORTABLE_RTT_MS),
        prop::option::of(0u8..=MAX_CARRIER_TIER),
        any::<bool>(),
        0u8..16u8,
        0u8..16u8,
        prop::option::of("[a-zA-Z0-9][a-zA-Z0-9 .,!]{0,39}"),
    )
        .prop_map(
            |(
                latency_class,
                raw_hz,
                max_comfortable_rtt_ms,
                min_carrier_tier,
                supports_asymmetric,
                pref_mask,
                deg_mask,
                degraded_warning,
            )| {
                let target_tick_hz = if latency_class == LatencyClass::Async {
                    None
                } else {
                    raw_hz
                };
                let mut preferred_carriers = Vec::new();
                let mut degraded_carriers = Vec::new();
                for (bit, &carrier) in DeliveryCarrier::BEST_FIRST.iter().enumerate() {
                    if (pref_mask & (1u8 << bit)) != 0 {
                        preferred_carriers.push(carrier);
                    } else if (deg_mask & (1u8 << bit)) != 0 {
                        degraded_carriers.push(carrier);
                    }
                }
                TransportSuitability {
                    latency_class,
                    target_tick_hz,
                    max_comfortable_rtt_ms,
                    min_carrier_tier,
                    supports_asymmetric,
                    preferred_carriers,
                    degraded_carriers,
                    degraded_warning,
                }
            },
        )
}

fn arb_client_transport() -> impl Strategy<Value = ClientTransport> {
    (
        arb_carrier(),
        prop::option::of(1u32..=10_000u32),
        prop::option::of(0u32..=100_000u32),
        prop::option::of(0u8..=MAX_CARRIER_TIER),
    )
        .prop_map(
            |(carrier, poll_interval_ms, rtt_ms, carrier_tier)| ClientTransport {
                carrier,
                poll_interval_ms,
                rtt_ms,
                carrier_tier,
            },
        )
}

proptest! {
    #[test]
    fn prop_membrane_transitive_atomic_monotone_revocation(
        parent_choices in prop::collection::vec((0usize..32, arb_boundary()), 1..=16),
        revoke_idx in 0usize..32,
    ) {
        let mut membrane = Membrane::new();
        let root = membrane.grant("world.portal");
        let mut handles = vec![root];
        let mut parents: Vec<Option<HandleId>> = vec![None];

        for (raw_parent, boundary) in parent_choices {
            let parent = handles[raw_parent % handles.len()];
            let child = membrane
                .derive(parent, boundary, "world.portal")
                .expect("live parent must derive");
            prop_assert_eq!(membrane.boundary(child), Some(boundary));
            prop_assert_eq!(membrane.capability(child), Some("world.portal"));
            handles.push(child);
            parents.push(Some(parent));
        }

        // Unminted handle fails closed and leaves live_handles untouched.
        let unminted = HandleId(handles.len() as u64 + 10);
        let live_before = membrane.live_handles();
        prop_assert_eq!(membrane.check(unminted), Err(MembraneError::UnknownHandle(unminted)));
        prop_assert_eq!(membrane.revoke(unminted), Err(MembraneError::UnknownHandle(unminted)));
        prop_assert_eq!(membrane.live_handles(), live_before);

        // Compute expected transitive subtree of target handle.
        let target = handles[revoke_idx % handles.len()];
        let mut expected_dead = BTreeSet::new();
        expected_dead.insert(target);
        let mut changed = true;
        while changed {
            changed = false;
            for (idx, &h) in handles.iter().enumerate() {
                if let Some(p) = parents[idx]
                    && expected_dead.contains(&p)
                    && expected_dead.insert(h)
                {
                    changed = true;
                }
            }
        }

        let invalidated = membrane.revoke(target).expect("minted handle revokes");
        prop_assert_eq!(&invalidated, &expected_dead);

        // Revocation is idempotent: second revoke returns empty set.
        let second = membrane.revoke(target).expect("re-revoke succeeds as no-op");
        prop_assert!(second.is_empty());

        // Every handle in subtree is dead and cannot derive; every other handle remains live.
        for &h in &handles {
            if expected_dead.contains(&h) {
                prop_assert!(!membrane.is_live(h));
                prop_assert!(matches!(membrane.check(h), Err(MembraneError::Revoked(_))));
                prop_assert!(matches!(
                    membrane.derive(h, Boundary::Embed, "world.portal"),
                    Err(MembraneError::Revoked(_))
                ));
                // Capability metadata remains readable after revocation.
                prop_assert_eq!(membrane.capability(h), Some("world.portal"));
            } else {
                prop_assert!(membrane.is_live(h));
                prop_assert!(membrane.check(h).is_ok());
            }
        }
    }

    #[test]
    fn prop_portal_mutual_grant_precedence_and_audit_shapes(
        sender_state in arb_grant_state(),
        receiver_state in arb_grant_state(),
        message_bytes in prop_oneof![
            0usize..=MAX_PORTAL_MESSAGE_BYTES,
            (MAX_PORTAL_MESSAGE_BYTES + 1)..=(MAX_PORTAL_MESSAGE_BYTES + 4096),
        ],
    ) {
        let from_world = "world-alpha";
        let to_world = "world-beta";

        let mut sender_grants = PortalGrants::new();
        sender_grants.restore_state(to_world, sender_state);
        let mut receiver_grants = PortalGrants::new();
        receiver_grants.restore_state(from_world, receiver_state);

        prop_assert_eq!(sender_grants.state(to_world), sender_state);
        prop_assert_eq!(
            sender_grants.allows(to_world),
            sender_state == Some(PortalGrantState::Granted)
        );

        let verdict = check_portal_message(
            &sender_grants,
            &receiver_grants,
            from_world,
            to_world,
            message_bytes,
        );

        let expected = match (sender_state, receiver_state) {
            (None, _) => Err(PortalRefusal::SenderNotGranted {
                peer: to_world.to_owned(),
            }),
            (Some(PortalGrantState::Revoked), _) => Err(PortalRefusal::SenderRevoked {
                peer: to_world.to_owned(),
            }),
            (Some(PortalGrantState::Granted), None) => Err(PortalRefusal::PeerNotGranted {
                peer: from_world.to_owned(),
            }),
            (Some(PortalGrantState::Granted), Some(PortalGrantState::Revoked)) => {
                Err(PortalRefusal::PeerRevoked {
                    peer: from_world.to_owned(),
                })
            }
            (Some(PortalGrantState::Granted), Some(PortalGrantState::Granted)) => {
                if message_bytes > MAX_PORTAL_MESSAGE_BYTES {
                    Err(PortalRefusal::MessageTooLarge {
                        bytes: message_bytes,
                        max: MAX_PORTAL_MESSAGE_BYTES,
                    })
                } else {
                    Ok(())
                }
            }
        };
        prop_assert_eq!(&verdict, &expected);

        match verdict {
            Ok(()) => {
                let send_audit = audit_for_send(from_world, to_world, message_bytes);
                let recv_audit = audit_for_deliver(from_world, to_world, message_bytes);
                prop_assert_eq!(send_audit.action, PORTAL_SEND_ACTION);
                prop_assert_eq!(recv_audit.action, PORTAL_DELIVER_ACTION);
                prop_assert_eq!(send_audit.outcome, "accepted");
                prop_assert_eq!(recv_audit.outcome, "accepted");
                prop_assert_eq!(send_audit.parameters.clone(), recv_audit.parameters);
                prop_assert!(send_audit.parameters.get("refusal").is_none());
            }
            Err(refusal) => {
                let audit =
                    audit_for_refusal(PORTAL_SEND_ACTION, &refusal, from_world, to_world, message_bytes);
                prop_assert_eq!(audit.action, PORTAL_SEND_ACTION);
                prop_assert_eq!(audit.outcome, "refused");
                prop_assert_eq!(
                    audit.parameters.get("refusal").and_then(|v| v.as_str()),
                    Some(refusal.code())
                );
            }
        }
    }

    #[test]
    fn prop_portal_rate_window_quota_and_reset(
        base_ms in PORTAL_RATE_WINDOW_MS..=(u64::MAX - 4 * PORTAL_RATE_WINDOW_MS),
        extra_attempts in 1u32..=8u32,
    ) {
        let mut window = PortalRateWindow::new();
        for i in 0..PORTAL_RATE_LIMIT {
            let t = base_ms + u64::from(i);
            prop_assert!(window.admit(t).is_ok());
            prop_assert_eq!(window.admitted(), i + 1);
        }

        // Attempts within the same window are refused without changing admitted count.
        let end_of_window = base_ms + PORTAL_RATE_WINDOW_MS - 1;
        for _ in 0..extra_attempts {
            prop_assert_eq!(
                window.admit(end_of_window),
                Err(PortalRefusal::RateLimited {
                    limit: PORTAL_RATE_LIMIT,
                    window_ms: PORTAL_RATE_WINDOW_MS,
                })
            );
            prop_assert_eq!(window.admitted(), PORTAL_RATE_LIMIT);
        }

        // Advancing to the next window resets quota cleanly.
        let next_window = base_ms + PORTAL_RATE_WINDOW_MS;
        prop_assert!(window.admit(next_window).is_ok());
        prop_assert_eq!(window.admitted(), 1);
    }

    #[test]
    fn prop_transport_suitability_validation_and_preflight_order(
        suitability in arb_valid_suitability(),
        client in arb_client_transport(),
    ) {
        prop_assert!(suitability.validate().is_ok());

        // Boundary rejections on validate().
        let mut bad_tier = suitability.clone();
        bad_tier.min_carrier_tier = Some(MAX_CARRIER_TIER + 1);
        prop_assert!(bad_tier.validate().is_err());

        let mut bad_warning = suitability.clone();
        bad_warning.degraded_warning = Some("x".repeat(MAX_WARNING_CHARS + 1));
        prop_assert!(bad_warning.validate().is_err());

        let preflight = transport_preflight(&suitability, &client);

        // Warnings are emitted in strictly ascending TransportWarningKind order.
        for pair in preflight.warnings.windows(2) {
            prop_assert!(pair[0].kind < pair[1].kind);
        }

        // blocks() is true iff BelowMinTier warning is present.
        let has_below_min = preflight
            .warnings
            .iter()
            .any(|w| w.kind == TransportWarningKind::BelowMinTier);
        prop_assert_eq!(preflight.blocks(), has_below_min);

        // Every upgrade hint must be strictly better than client.carrier, push-capable,
        // non-degraded, and bidirectional if !supports_asymmetric.
        for &hint in &preflight.upgrade_hints {
            prop_assert!(hint > client.carrier);
            prop_assert!(hint.pushes());
            prop_assert!(!suitability.degraded_carriers.contains(&hint));
            prop_assert!(hint.bidirectional() || suitability.supports_asymmetric);
        }
    }

    #[test]
    fn prop_xmod_portal_membrane_transport_combined_gate(
        suitability in arb_valid_suitability(),
        client in arb_client_transport(),
        revoke_membrane in any::<bool>(),
        revoke_peer in any::<bool>(),
        message_bytes in prop_oneof![
            0usize..=MAX_PORTAL_MESSAGE_BYTES,
            (MAX_PORTAL_MESSAGE_BYTES + 1)..=(MAX_PORTAL_MESSAGE_BYTES + 512),
        ],
    ) {
        let mut membrane = Membrane::new();
        let root = membrane.grant("world.portal");
        let bridge_handle = membrane
            .derive(root, Boundary::ExternalBridge, "world.portal")
            .expect("root derives bridge handle");
        if revoke_membrane {
            let _ = membrane.revoke(root).expect("root revokes");
        }

        let mut sender = PortalGrants::new();
        sender.grant("world-b");
        let mut receiver = PortalGrants::new();
        receiver.grant("world-a");
        if revoke_peer {
            prop_assert!(receiver.revoke("world-a"));
        }

        let membrane_ok = membrane.check(bridge_handle).is_ok();
        let portal_ok =
            check_portal_message(&sender, &receiver, "world-a", "world-b", message_bytes).is_ok();
        let transport_ok = !transport_preflight(&suitability, &client).blocks();
        let combined_admit = membrane_ok && portal_ok && transport_ok;

        let expected_admit = !revoke_membrane
            && !revoke_peer
            && message_bytes <= MAX_PORTAL_MESSAGE_BYTES
            && !matches!(
                (client.carrier_tier, suitability.min_carrier_tier),
                (Some(t), Some(min_t)) if t < min_t
            );
        prop_assert_eq!(combined_admit, expected_admit);
    }
}
