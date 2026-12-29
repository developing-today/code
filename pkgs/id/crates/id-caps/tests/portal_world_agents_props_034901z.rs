//! Property-based tests for `id_caps::portal` and `id_caps::world_agents`.
//!
//! Covers mutual portal grant/revocation precedence, message-size bounds,
//! sliding/fixed rate-window enforcement, audit shape helpers, and
//! `WorldAgents` concurrency caps, join refusals, and presence lifecycle.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::agent_quota_ledger::QuotaLedgerStore;
use id_caps::mcp_bridge::{BridgeSession, v1_tool_definitions};
use id_caps::mcp_policy::{CapabilityCeiling, Quota, RoleGrant};
use id_caps::portal::{
    MAX_PORTAL_MESSAGE_BYTES, PORTAL_RATE_LIMIT, PORTAL_RATE_WINDOW_MS, PORTAL_SEND_ACTION,
    PortalGrantState, PortalGrants, PortalRateWindow, PortalRefusal, audit_for_deliver,
    audit_for_refusal, audit_for_send, check_portal_message,
};
use id_caps::role_config::QuotaClass;
use id_caps::world_agents::{
    ConcurrencyCaps, EVENT_AGENT_JOIN, EVENT_AGENT_JOIN_REFUSED, EVENT_AGENT_LEAVE, JoinRefusal,
    WorldAgents,
};
use proptest::prelude::*;

fn world_id_strat() -> impl Strategy<Value = String> {
    proptest::collection::vec(prop::char::range('a', 'z'), 2..=12)
        .prop_map(|chars| chars.into_iter().collect())
}

fn grant_state_strat() -> impl Strategy<Value = Option<PortalGrantState>> {
    prop_oneof![
        Just(None),
        Just(Some(PortalGrantState::Granted)),
        Just(Some(PortalGrantState::Revoked)),
    ]
}

fn make_grant(world: &str, agent: [u8; 32], role: &str) -> RoleGrant {
    RoleGrant {
        agent_key: agent,
        agent_label: role.to_owned(),
        owner: "owner".to_owned(),
        world: world.to_owned(),
        capability_ref: format!("grant-{}", agent[0]),
        ceiling: CapabilityCeiling {
            tools: BTreeSet::from(["world.read".to_owned()]),
            worlds: BTreeSet::from([world.to_owned()]),
            object_classes: BTreeSet::from(["cell".to_owned()]),
            program_allowlist: BTreeSet::new(),
        },
        role: role.to_owned(),
        quota_class: QuotaClass {
            budget: Quota {
                frames: 64,
                tool_calls: 64,
                program_invocations: 64,
            },
            replenishment: None,
        },
        rate_limits: Vec::new(),
    }
}

proptest! {
    #[test]
    fn prop_portal_mutual_grant_precedence_and_bounds(
        from_world in world_id_strat(),
        to_suffix in world_id_strat(),
        sender_state in grant_state_strat(),
        receiver_state in grant_state_strat(),
        msg_bytes in 0usize..=(MAX_PORTAL_MESSAGE_BYTES + 256),
    ) {
        let to_world = format!("{from_world}-{to_suffix}");
        let mut sender_grants = PortalGrants::new();
        let mut receiver_grants = PortalGrants::new();
        sender_grants.restore_state(&to_world, sender_state);
        receiver_grants.restore_state(&from_world, receiver_state);

        prop_assert_eq!(sender_grants.state(&to_world), sender_state);
        prop_assert_eq!(sender_grants.allows(&to_world), sender_state == Some(PortalGrantState::Granted));

        let res = check_portal_message(
            &sender_grants,
            &receiver_grants,
            &from_world,
            &to_world,
            msg_bytes,
        );

        match (sender_state, receiver_state) {
            (None, _) => {
                prop_assert!(matches!(res, Err(PortalRefusal::SenderNotGranted { .. })), "expected Err(PortalRefusal::SenderNotGranted)");
            }
            (Some(PortalGrantState::Revoked), _) => {
                prop_assert!(matches!(res, Err(PortalRefusal::SenderRevoked { .. })), "expected Err(PortalRefusal::SenderRevoked)");
            }
            (Some(PortalGrantState::Granted), None) => {
                prop_assert!(matches!(res, Err(PortalRefusal::PeerNotGranted { .. })), "expected Err(PortalRefusal::PeerNotGranted)");
            }
            (Some(PortalGrantState::Granted), Some(PortalGrantState::Revoked)) => {
                prop_assert!(matches!(res, Err(PortalRefusal::PeerRevoked { .. })), "expected Err(PortalRefusal::PeerRevoked)");
            }
            (Some(PortalGrantState::Granted), Some(PortalGrantState::Granted)) => {
                if msg_bytes > MAX_PORTAL_MESSAGE_BYTES {
                    prop_assert!(matches!(res, Err(PortalRefusal::MessageTooLarge { .. })), "expected Err(PortalRefusal::MessageTooLarge)");
                } else {
                    prop_assert_eq!(res.clone(), Ok(()));
                }
            }
        }

        // Self-portal is always refused even when granted.
        let mut self_grants = PortalGrants::new();
        self_grants.grant(&from_world);
        prop_assert!(matches!(
            check_portal_message(&self_grants, &self_grants, &from_world, &from_world, 1),
            Err(PortalRefusal::SenderNotGranted { .. })
        ), "expected Err(PortalRefusal::SenderNotGranted)");

        let send_audit = audit_for_send(&from_world, &to_world, msg_bytes);
        let deliver_audit = audit_for_deliver(&from_world, &to_world, msg_bytes);
        prop_assert_ne!(send_audit.action, deliver_audit.action);
        if let Err(refusal) = res {
            let ref_audit = audit_for_refusal(
                PORTAL_SEND_ACTION,
                &refusal,
                &from_world,
                &to_world,
                msg_bytes,
            );
            prop_assert_eq!(ref_audit.parameters["refusal"].as_str(), Some(refusal.code()));
        }
    }

    #[test]
    fn prop_portal_rate_window_caps_at_limit_and_recovers_after_window(
        start_ms in 1_000u64..10_000_000,
        extra_attempts in 1u32..8,
    ) {
        let mut window = PortalRateWindow::new();
        for i in 0..PORTAL_RATE_LIMIT {
            prop_assert_eq!(window.admit(start_ms + u64::from(i)), Ok(()));
        }
        prop_assert_eq!(window.admitted(), PORTAL_RATE_LIMIT);

        for i in 0..extra_attempts {
            let err = window.admit(start_ms + u64::from(PORTAL_RATE_LIMIT) + u64::from(i));
            prop_assert_eq!(
                err,
                Err(PortalRefusal::RateLimited {
                    limit: PORTAL_RATE_LIMIT,
                    window_ms: PORTAL_RATE_WINDOW_MS,
                })
            );
        }

        // After the full rate window elapses, admission succeeds again.
        let after = start_ms.saturating_add(PORTAL_RATE_WINDOW_MS).saturating_add(1);
        prop_assert_eq!(window.admit(after), Ok(()));
    }

    #[test]
    fn prop_world_agents_concurrency_cap_and_join_leave_lifecycle(
        cap in 1u32..=3,
        now in 1_700_000_000u64..1_800_000_000,
    ) {
        let caps = ConcurrencyCaps::none().with("player", cap);
        prop_assert_eq!(caps.cap("player"), Some(cap));
        prop_assert_eq!(caps.cap("other"), None);

        let mut agents = WorldAgents::new("arena", caps);
        let mut store = QuotaLedgerStore::default();
        let host_key = SigningKey::from_bytes(&[9u8; 32]);

        // Join up to `cap` distinct agents.
        for idx in 1..=cap {
            let agent = [idx as u8; 32];
            let bridge = BridgeSession::start(&v1_tool_definitions())
                .map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
            let res = agents.join(
                make_grant("arena", agent, "player"),
                bridge,
                host_key.clone(),
                &mut store,
                now + u64::from(idx),
            );
            prop_assert_eq!(res, Ok(()));
        }
        prop_assert_eq!(agents.holding("player"), u64::from(cap));
        prop_assert_eq!(agents.presence().len(), cap as usize);

        // One more agent beyond `cap` is refused with RoleAtCap.
        let overflow_agent = [(cap + 1) as u8; 32];
        let bridge = BridgeSession::start(&v1_tool_definitions())
            .map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        let overflow_res = agents.join(
            make_grant("arena", overflow_agent, "player"),
            bridge,
            host_key.clone(),
            &mut store,
            now + 10,
        );
        prop_assert_eq!(
            overflow_res,
            Err(JoinRefusal::RoleAtCap {
                role: "player".to_owned(),
                cap,
            })
        );

        // Wrong world is refused with WrongWorld.
        let wrong_bridge = BridgeSession::start(&v1_tool_definitions())
            .map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        let wrong_res = agents.join(
            make_grant("other-world", [99u8; 32], "player"),
            wrong_bridge,
            host_key.clone(),
            &mut store,
            now + 11,
        );
        prop_assert_eq!(
            wrong_res,
            Err(JoinRefusal::WrongWorld {
                granted: "other-world".to_owned(),
            })
        );

        // Leaving frees a slot so overflow_agent can join.
        let first_agent = [1u8; 32];
        prop_assert!(agents.leave(&first_agent, &mut store, now + 12).is_ok());
        prop_assert_eq!(agents.holding("player"), u64::from(cap - 1));

        let retry_bridge = BridgeSession::start(&v1_tool_definitions())
            .map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        prop_assert_eq!(
            agents.join(
                make_grant("arena", overflow_agent, "player"),
                retry_bridge,
                host_key,
                &mut store,
                now + 13,
            ),
            Ok(())
        );
        prop_assert_eq!(agents.holding("player"), u64::from(cap));
        prop_assert!(agents.events().iter().any(|e| e.kind == EVENT_AGENT_JOIN));
        prop_assert!(agents.events().iter().any(|e| e.kind == EVENT_AGENT_JOIN_REFUSED));
        prop_assert!(agents.events().iter().any(|e| e.kind == EVENT_AGENT_LEAVE));
    }
}
