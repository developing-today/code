//! Cross-module property-based tests for `portal` and `world_scopes`.
//!
//! Run telemetry:
//! - Active model: Gemini (runtime exposes only the generic name `Gemini`)
//! - Timestamp (UTC): 2026-12-27T00:53:20Z
//! - Timestamp (America/Chicago): 2026-12-26T18:53:20-06:00
//! - Randomization seed: `Gemini|2026-12-27T00:53:20Z|2026-12-26T18:53:20-06:00`
//! - Refs: #4403, #25105

use id_caps::portal::{
    MAX_PORTAL_MESSAGE_BYTES, PORTAL_DELIVER_ACTION, PORTAL_RATE_LIMIT, PORTAL_RATE_WINDOW_MS,
    PORTAL_SEND_ACTION, PortalGrantState, PortalGrants, PortalRateWindow, PortalRefusal,
    audit_for_deliver, audit_for_refusal, audit_for_send, check_portal_message,
};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn world_id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,12}"
}

proptest! {
    #[test]
    fn prop_portal_mutual_grant_precedence_and_bounds(
        from_world in world_id_strategy(),
        to_world in world_id_strategy(),
        sender_state in prop_oneof![
            Just(None),
            Just(Some(PortalGrantState::Granted)),
            Just(Some(PortalGrantState::Revoked)),
        ],
        receiver_state in prop_oneof![
            Just(None),
            Just(Some(PortalGrantState::Granted)),
            Just(Some(PortalGrantState::Revoked)),
        ],
        message_bytes in 0usize..=(MAX_PORTAL_MESSAGE_BYTES + 2048),
    ) {
        let mut sender_grants = PortalGrants::new();
        let mut receiver_grants = PortalGrants::new();
        sender_grants.restore_state(&to_world, sender_state);
        receiver_grants.restore_state(&from_world, receiver_state);

        prop_assert_eq!(sender_grants.state(&to_world), sender_state);
        prop_assert_eq!(
            sender_grants.allows(&to_world),
            sender_state == Some(PortalGrantState::Granted)
        );

        let verdict = check_portal_message(
            &sender_grants,
            &receiver_grants,
            &from_world,
            &to_world,
            message_bytes,
        );

        if from_world == to_world {
            prop_assert_eq!(
                verdict,
                Err(PortalRefusal::SenderNotGranted {
                    peer: to_world.clone(),
                })
            );
        } else {
            match (sender_state, receiver_state) {
                (None, _) => {
                    prop_assert_eq!(
                        verdict,
                        Err(PortalRefusal::SenderNotGranted {
                            peer: to_world.clone(),
                        })
                    );
                }
                (Some(PortalGrantState::Revoked), _) => {
                    prop_assert_eq!(
                        verdict,
                        Err(PortalRefusal::SenderRevoked {
                            peer: to_world.clone(),
                        })
                    );
                }
                (Some(PortalGrantState::Granted), None) => {
                    prop_assert_eq!(
                        verdict,
                        Err(PortalRefusal::PeerNotGranted {
                            peer: from_world.clone(),
                        })
                    );
                }
                (Some(PortalGrantState::Granted), Some(PortalGrantState::Revoked)) => {
                    prop_assert_eq!(
                        verdict,
                        Err(PortalRefusal::PeerRevoked {
                            peer: from_world.clone(),
                        })
                    );
                }
                (Some(PortalGrantState::Granted), Some(PortalGrantState::Granted)) => {
                    if message_bytes > MAX_PORTAL_MESSAGE_BYTES {
                        let expected_refusal = PortalRefusal::MessageTooLarge {
                            bytes: message_bytes,
                            max: MAX_PORTAL_MESSAGE_BYTES,
                        };
                        prop_assert_eq!(verdict, Err(expected_refusal.clone()));
                        let audit = audit_for_refusal(
                            PORTAL_SEND_ACTION,
                            &expected_refusal,
                            &from_world,
                            &to_world,
                            message_bytes,
                        );
                        prop_assert_eq!(audit.action, PORTAL_SEND_ACTION);
                        prop_assert_eq!(audit.outcome, "refused");
                    } else {
                        prop_assert_eq!(verdict, Ok(()));
                        let send_audit = audit_for_send(&from_world, &to_world, message_bytes);
                        let deliver_audit =
                            audit_for_deliver(&from_world, &to_world, message_bytes);
                        prop_assert_eq!(send_audit.action, PORTAL_SEND_ACTION);
                        prop_assert_eq!(deliver_audit.action, PORTAL_DELIVER_ACTION);
                    }
                }
            }
        }
    }

    #[test]
    fn prop_portal_rate_window_quota_and_reset(
        t0 in 0u64..=(u64::MAX - PORTAL_RATE_WINDOW_MS - 10_000),
        step_ms in 0u64..=(PORTAL_RATE_WINDOW_MS / u64::from(PORTAL_RATE_LIMIT) - 1),
    ) {
        let mut window = PortalRateWindow::new();
        prop_assert_eq!(window.admitted(), 0);

        for k in 1..=PORTAL_RATE_LIMIT {
            let ts = t0 + u64::from(k - 1) * step_ms;
            prop_assert_eq!(window.admit(ts), Ok(()));
            prop_assert_eq!(window.admitted(), k);
        }

        // One more message inside the same window must fail without consuming quota.
        let inside_ts = t0 + PORTAL_RATE_WINDOW_MS - 1;
        let refused = window.admit(inside_ts);
        prop_assert_eq!(
            refused.clone(),
            Err(PortalRefusal::RateLimited {
                limit: PORTAL_RATE_LIMIT,
                window_ms: PORTAL_RATE_WINDOW_MS,
            })
        );
        prop_assert_eq!(window.admitted(), PORTAL_RATE_LIMIT);
        if let Err(err) = refused {
            prop_assert_eq!(err.code(), "portal.rate_limited");
        }

        // At exact window expiry the counter resets and admits again.
        let reset_ts = t0 + PORTAL_RATE_WINDOW_MS;
        prop_assert_eq!(window.admit(reset_ts), Ok(()));
        prop_assert_eq!(window.admitted(), 1);
    }

    #[test]
    fn prop_world_scopes_bit_algebra_and_attenuation_invariants(
        raw_a in any::<u8>(),
        raw_b in any::<u8>(),
    ) {
        let valid_a = WorldScopes::from_bits(raw_a);
        prop_assert_eq!(valid_a.is_some(), raw_a & 0b1000_0000 == 0);

        let a = WorldScopes::from_bits(raw_a & WorldScopes::all_recognized().bits())
            .unwrap_or(WorldScopes::EMPTY);
        let b = WorldScopes::from_bits(raw_b & WorldScopes::all_recognized().bits())
            .unwrap_or(WorldScopes::EMPTY);

        // Bitmask set algebra.
        prop_assert_eq!(a.union(b), b.union(a));
        prop_assert_eq!(a.intersect(b), b.intersect(a));
        prop_assert_eq!(a.difference(b).intersect(b), WorldScopes::EMPTY);
        prop_assert_eq!(a.difference(b).union(a.intersect(b)), a);
        prop_assert_eq!(a.contains(b), a.intersect(b) == b);

        // Implication idempotence and chat-read consistency.
        let imp = a.implied();
        prop_assert_eq!(imp.implied(), imp);
        prop_assert_eq!(
            imp.contains(WorldScopes::HISTORY),
            a.contains(WorldScopes::HISTORY) || a.contains(WorldScopes::CHAT)
        );
        prop_assert_eq!(
            a.reads_chat(),
            a.contains(WorldScopes::CHAT) || a.contains(WorldScopes::HISTORY)
        );

        // Attenuation requires DELEGATE on grantor, JOIN on requested, and subset under implied().
        let expected_some = a.contains(WorldScopes::DELEGATE)
            && b.contains(WorldScopes::JOIN)
            && a.implied().contains(b);
        let attenuated = a.attenuate(b);
        prop_assert_eq!(attenuated.is_some(), expected_some);
        if let Some(granted) = attenuated {
            prop_assert_eq!(granted, b);
        }
    }

    #[test]
    fn prop_world_scopes_roles_names_and_portal_scope_orthogonality(
        role_idx in 0..WorldScopes::ROLES.len(),
        peer in world_id_strategy(),
    ) {
        let role = WorldScopes::ROLES[role_idx];
        let Some(scopes) = WorldScopes::from_role(role) else {
            prop_assert!(false, "every listed role must resolve");
            return Ok(());
        };

        // Round-trip through bits() and names().
        prop_assert_eq!(WorldScopes::from_bits(scopes.bits()), Some(scopes));
        let names: Vec<&str> = scopes.names().collect();
        prop_assert_eq!(WorldScopes::from_names(names), Some(scopes));

        // Portal grant mutations are orthogonal to WorldScopes admin authority and effects.
        let before_admin = scopes.has_admin_authority();
        let before_chat = scopes.allows_effect("chat.say");
        let mut grants = PortalGrants::new();
        grants.grant(&peer);
        prop_assert!(grants.allows(&peer));
        prop_assert!(grants.revoke(&peer));
        prop_assert!(!grants.allows(&peer));
        prop_assert_eq!(scopes.has_admin_authority(), before_admin);
        prop_assert_eq!(scopes.allows_effect("chat.say"), before_chat);
    }
}
