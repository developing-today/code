#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for `id_caps::portal` mutual-grant semantics,
//! precedence of grant checks over size bounds, rate-window admission
//! boundaries, grant-book state transitions, and audit shapes.

use std::collections::BTreeMap;

use id_caps::portal::{
    MAX_PORTAL_MESSAGE_BYTES, PORTAL_DELIVER_ACTION, PORTAL_RATE_LIMIT, PORTAL_RATE_WINDOW_MS,
    PORTAL_SEND_ACTION, PortalGrantState, PortalGrants, PortalRateWindow, PortalRefusal,
    audit_for_deliver, audit_for_refusal, audit_for_send, check_portal_message,
};
use proptest::prelude::*;

fn arb_world_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,18}"
}

fn arb_opt_state() -> impl Strategy<Value = Option<PortalGrantState>> {
    prop_oneof![
        Just(None),
        Just(Some(PortalGrantState::Granted)),
        Just(Some(PortalGrantState::Revoked)),
    ]
}

proptest! {
    #[test]
    fn mutual_grant_precedence_over_size_bounds(
        from_world in arb_world_id(),
        to_world in arb_world_id(),
        sender_state in arb_opt_state(),
        receiver_state in arb_opt_state(),
        message_bytes in prop_oneof![
            0_usize..=MAX_PORTAL_MESSAGE_BYTES,
            (MAX_PORTAL_MESSAGE_BYTES + 1)..=(MAX_PORTAL_MESSAGE_BYTES + 4096),
        ],
    ) {
        let mut sender_grants = PortalGrants::new();
        sender_grants.restore_state(&to_world, sender_state);

        let mut receiver_grants = PortalGrants::new();
        receiver_grants.restore_state(&from_world, receiver_state);

        let result = check_portal_message(
            &sender_grants,
            &receiver_grants,
            &from_world,
            &to_world,
            message_bytes,
        );

        match (sender_state, receiver_state) {
            (None, _) => prop_assert_eq!(
                result,
                Err(PortalRefusal::SenderNotGranted { peer: to_world })
            ),
            (Some(PortalGrantState::Revoked), _) => prop_assert_eq!(
                result,
                Err(PortalRefusal::SenderRevoked { peer: to_world })
            ),
            (Some(PortalGrantState::Granted), None) => prop_assert_eq!(
                result,
                Err(PortalRefusal::PeerNotGranted { peer: from_world })
            ),
            (Some(PortalGrantState::Granted), Some(PortalGrantState::Revoked)) => prop_assert_eq!(
                result,
                Err(PortalRefusal::PeerRevoked { peer: from_world })
            ),
            (Some(PortalGrantState::Granted), Some(PortalGrantState::Granted)) => {
                if message_bytes > MAX_PORTAL_MESSAGE_BYTES {
                    prop_assert_eq!(
                        result,
                        Err(PortalRefusal::MessageTooLarge {
                            bytes: message_bytes,
                            max: MAX_PORTAL_MESSAGE_BYTES,
                        })
                    );
                } else {
                    prop_assert_eq!(result, Ok(()));
                }
            }
        }
    }

    #[test]
    fn portal_grants_state_machine_and_sorted_peers(
        ops in prop::collection::vec(
            (arb_world_id(), 0_u8..=3_u8),
            1..=30,
        ),
    ) {
        let mut grants = PortalGrants::new();
        let mut model: BTreeMap<String, PortalGrantState> = BTreeMap::new();

        for (peer, op) in ops {
            match op {
                0 => {
                    grants.grant(&peer);
                    model.insert(peer.clone(), PortalGrantState::Granted);
                }
                1 => {
                    let was_granted = model.get(&peer) == Some(&PortalGrantState::Granted);
                    let changed = grants.revoke(&peer);
                    prop_assert_eq!(changed, was_granted);
                    if was_granted {
                        model.insert(peer.clone(), PortalGrantState::Revoked);
                    }
                }
                2 => {
                    grants.restore_state(&peer, Some(PortalGrantState::Revoked));
                    model.insert(peer.clone(), PortalGrantState::Revoked);
                }
                _ => {
                    grants.restore_state(&peer, None);
                    model.remove(&peer);
                }
            }
            prop_assert_eq!(grants.state(&peer), model.get(&peer).copied());
            prop_assert_eq!(
                grants.allows(&peer),
                model.get(&peer) == Some(&PortalGrantState::Granted)
            );
        }

        // peers() yields exact sorted BTreeMap order.
        let collected: Vec<(String, PortalGrantState)> = grants
            .peers()
            .map(|(p, s)| (p.to_owned(), s))
            .collect();
        let expected: Vec<(String, PortalGrantState)> = model.into_iter().collect();
        prop_assert_eq!(collected, expected);
    }

    #[test]
    fn rate_window_admits_exact_limit_refuses_without_consuming_and_resets_after_window(
        base_ms in PORTAL_RATE_WINDOW_MS..=10_000_000_000_u64,
        intra_offsets in prop::collection::vec(0_u64..(PORTAL_RATE_WINDOW_MS - 1), 1..=12),
        extra_attempts in 1_u32..=10,
    ) {
        let mut window = PortalRateWindow::new();
        prop_assert_eq!(window.admitted(), 0);

        // Admit exactly PORTAL_RATE_LIMIT messages within the window.
        // Current contract: the window anchors at the FIRST admission's
        // timestamp, not at base_ms.
        let first_ts = base_ms + intra_offsets[0];
        for idx in 0..PORTAL_RATE_LIMIT {
            let offset = intra_offsets[idx as usize % intra_offsets.len()];
            let ts = base_ms + offset;
            prop_assert_eq!(window.admit(ts), Ok(()));
            prop_assert_eq!(window.admitted(), idx + 1);
        }

        // Additional attempts inside the same window are refused and never alter admitted().
        for _ in 0..extra_attempts {
            let refusal = window.admit(base_ms + PORTAL_RATE_WINDOW_MS - 1);
            prop_assert_eq!(
                refusal,
                Err(PortalRefusal::RateLimited {
                    limit: PORTAL_RATE_LIMIT,
                    window_ms: PORTAL_RATE_WINDOW_MS,
                })
            );
            prop_assert_eq!(window.admitted(), PORTAL_RATE_LIMIT);
        }

        // At the exact window boundary (first_ts + PORTAL_RATE_WINDOW_MS),
        // quota resets cleanly.
        let next_window = first_ts + PORTAL_RATE_WINDOW_MS;
        prop_assert_eq!(window.admit(next_window), Ok(()));
        prop_assert_eq!(window.admitted(), 1);
    }

    #[test]
    fn audit_shapes_carry_exact_action_outcome_and_non_secret_parameters(
        from_world in arb_world_id(),
        to_world in arb_world_id(),
        message_bytes in 0_usize..=(MAX_PORTAL_MESSAGE_BYTES * 2),
        refusal_kind in 0_u8..=5_u8,
    ) {
        let send = audit_for_send(&from_world, &to_world, message_bytes);
        prop_assert_eq!(send.action, PORTAL_SEND_ACTION);
        prop_assert_eq!(send.outcome, "accepted");
        prop_assert_eq!(send.parameters["from_world"].as_str(), Some(from_world.as_str()));
        prop_assert_eq!(send.parameters["to_world"].as_str(), Some(to_world.as_str()));
        prop_assert_eq!(send.parameters["bytes"].as_u64(), Some(message_bytes as u64));
        prop_assert!(send.parameters.get("refusal").is_none());

        let deliver = audit_for_deliver(&from_world, &to_world, message_bytes);
        prop_assert_eq!(deliver.action, PORTAL_DELIVER_ACTION);
        prop_assert_eq!(deliver.outcome, "accepted");
        prop_assert_eq!(deliver.parameters, send.parameters);

        let refusal = match refusal_kind {
            0 => PortalRefusal::SenderNotGranted { peer: to_world.clone() },
            1 => PortalRefusal::PeerNotGranted { peer: from_world.clone() },
            2 => PortalRefusal::SenderRevoked { peer: to_world.clone() },
            3 => PortalRefusal::PeerRevoked { peer: from_world.clone() },
            4 => PortalRefusal::MessageTooLarge {
                bytes: message_bytes,
                max: MAX_PORTAL_MESSAGE_BYTES,
            },
            _ => PortalRefusal::RateLimited {
                limit: PORTAL_RATE_LIMIT,
                window_ms: PORTAL_RATE_WINDOW_MS,
            },
        };

        let ref_shape = audit_for_refusal(
            PORTAL_SEND_ACTION,
            &refusal,
            &from_world,
            &to_world,
            message_bytes,
        );
        prop_assert_eq!(ref_shape.action, PORTAL_SEND_ACTION);
        prop_assert_eq!(ref_shape.outcome, "refused");
        prop_assert_eq!(ref_shape.parameters["refusal"].as_str(), Some(refusal.code()));
        prop_assert!(refusal.code().starts_with("portal."));
    }

    #[test]
    fn refusal_codes_are_all_distinct_and_stable(peer in arb_world_id()) {
        let all = [
            PortalRefusal::SenderNotGranted { peer: peer.clone() }.code(),
            PortalRefusal::PeerNotGranted { peer: peer.clone() }.code(),
            PortalRefusal::SenderRevoked { peer: peer.clone() }.code(),
            PortalRefusal::PeerRevoked { peer }.code(),
            PortalRefusal::MessageTooLarge {
                bytes: MAX_PORTAL_MESSAGE_BYTES + 1,
                max: MAX_PORTAL_MESSAGE_BYTES,
            }
            .code(),
            PortalRefusal::RateLimited {
                limit: PORTAL_RATE_LIMIT,
                window_ms: PORTAL_RATE_WINDOW_MS,
            }
            .code(),
        ];
        for (i, a) in all.iter().enumerate() {
            prop_assert!(a.starts_with("portal."));
            for b in &all[i + 1..] {
                prop_assert_ne!(a, b);
            }
        }
    }
}
