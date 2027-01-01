//! Property-based tests for `governance` and `world_agents` invariants.
//!
//! Run `073856z` (`Refs #4403`, `Refs #25105`).

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::agent_quota_ledger::QuotaLedgerStore;
use id_caps::governance::GovernanceScopes;
use id_caps::mcp_bridge::{BridgeSession, v1_tool_definitions};
use id_caps::mcp_policy::{CapabilityCeiling, Quota, RoleGrant};
use id_caps::role_config::QuotaClass;
use id_caps::world_agents::{
    ConcurrencyCaps, EVENT_AGENT_JOIN, EVENT_AGENT_JOIN_REFUSED, EVENT_AGENT_LEAVE, JoinRefusal,
    WorldAgents,
};
use proptest::prelude::*;

const RECOGNIZED_MASK: u16 = 0b1_1111_1111;

fn make_grant(agent_byte: u8, role: &str, world: &str, ceiling_world: &str) -> RoleGrant {
    RoleGrant {
        agent_key: [agent_byte; 32],
        agent_label: format!("{role}-{agent_byte}"),
        owner: "drew".to_owned(),
        world: world.to_owned(),
        capability_ref: format!("grant-{agent_byte}"),
        ceiling: CapabilityCeiling {
            tools: BTreeSet::from(["world.join".to_owned()]),
            worlds: BTreeSet::from([ceiling_world.to_owned()]),
            object_classes: BTreeSet::from(["cell".to_owned()]),
            program_allowlist: BTreeSet::new(),
        },
        role: role.to_owned(),
        quota_class: QuotaClass {
            budget: Quota {
                frames: 16,
                tool_calls: 16,
                program_invocations: 0,
            },
            replenishment: None,
        },
        rate_limits: Vec::new(),
    }
}

proptest! {
    #[test]
    fn governance_scopes_bitmask_roundtrip_and_lattice_laws(
        raw_a in any::<u16>(),
        raw_b in any::<u16>(),
    ) {
        let valid_a = raw_a & !RECOGNIZED_MASK == 0;
        prop_assert_eq!(GovernanceScopes::from_bits(raw_a).is_some(), valid_a);

        let Some(a) = GovernanceScopes::from_bits(raw_a & RECOGNIZED_MASK) else {
            prop_assert!(false, "masked bits must be recognized");
            return Ok(());
        };
        let Some(b) = GovernanceScopes::from_bits(raw_b & RECOGNIZED_MASK) else {
            prop_assert!(false, "masked bits must be recognized");
            return Ok(());
        };

        // Round-trip bits.
        prop_assert_eq!(GovernanceScopes::from_bits(a.bits()), Some(a));

        // Lattice commutativity and containment.
        prop_assert_eq!(a.union(b), b.union(a));
        prop_assert_eq!(a.intersect(b), b.intersect(a));
        prop_assert!(a.union(b).contains(a));
        prop_assert!(a.union(b).contains(b));
        prop_assert!(a.contains(a.intersect(b)));
        prop_assert!(b.contains(a.intersect(b)));

        // SUCCEED is never implied unless explicitly held.
        if !a.contains(GovernanceScopes::SUCCEED) {
            prop_assert!(!a.implied().contains(GovernanceScopes::SUCCEED));
            prop_assert!(!a.is_successor());
        } else {
            prop_assert!(a.is_successor());
        }

        // Attenuation requires DELEGATE and strictly narrows within holder's scopes.
        let attenuated = a.attenuate(b);
        if a.contains(GovernanceScopes::DELEGATE) && a.contains(b) {
            prop_assert_eq!(attenuated, Some(b));
        } else {
            prop_assert_eq!(attenuated, None);
        }
    }

    #[test]
    fn world_agents_enforces_concurrency_cap_and_presence_lifecycle(
        cap in 0u32..4,
        attempts in 1usize..6,
    ) {
        let mut world = WorldAgents::new(
            "tic-tac-toe",
            ConcurrencyCaps::none().with("player", cap),
        );
        let mut store = QuotaLedgerStore::default();
        let host_key = SigningKey::from_bytes(&[7; 32]);

        let mut joined_keys: Vec<[u8; 32]> = Vec::new();
        for idx in 0..attempts {
            let agent_byte = (idx as u8) + 10;
            let Ok(bridge) = BridgeSession::start(&v1_tool_definitions()) else {
                prop_assert!(false, "v1 bridge should start");
                return Ok(());
            };
            let grant = make_grant(agent_byte, "player", "tic-tac-toe", "tic-tac-toe");
            let res = world.join(grant, bridge, host_key.clone(), &mut store, 1_700_000_000 + idx as u64);

            if (idx as u32) < cap {
                prop_assert_eq!(res, Ok(()));
                joined_keys.push([agent_byte; 32]);
            } else {
                prop_assert_eq!(
                    res,
                    Err(JoinRefusal::RoleAtCap {
                        role: "player".to_owned(),
                        cap,
                    })
                );
            }
        }

        prop_assert_eq!(world.holding("player"), joined_keys.len() as u64);
        prop_assert_eq!(world.presence().len(), joined_keys.len());

        // Event log records every join and refusal in order.
        let join_events = world.events().iter().filter(|e| e.kind == EVENT_AGENT_JOIN).count();
        let refusal_events = world
            .events()
            .iter()
            .filter(|e| e.kind == EVENT_AGENT_JOIN_REFUSED)
            .count();
        prop_assert_eq!(join_events, joined_keys.len());
        prop_assert_eq!(refusal_events, attempts - joined_keys.len());

        // Leaving every joined agent restores holding to 0 and records leave events.
        for (i, key) in joined_keys.iter().enumerate() {
            let left = world.leave(key, &mut store, 1_700_000_100 + i as u64);
            prop_assert!(left.is_ok());
            // Second leave fails with NotPresent.
            prop_assert!(world.leave(key, &mut store, 1_700_000_200 + i as u64).is_err());
        }
        prop_assert_eq!(world.holding("player"), 0);
        prop_assert!(world.presence().is_empty());
        let leave_events = world.events().iter().filter(|e| e.kind == EVENT_AGENT_LEAVE).count();
        prop_assert_eq!(leave_events, joined_keys.len());
    }

    #[test]
    fn world_agents_refuses_wrong_world_outside_ceiling_and_duplicate_join(
        agent_byte in 1u8..200,
    ) {
        let mut world = WorldAgents::new("alpha", ConcurrencyCaps::none());
        let mut store = QuotaLedgerStore::default();
        let host_key = SigningKey::from_bytes(&[9; 32]);

        let Ok(b1) = BridgeSession::start(&v1_tool_definitions()) else {
            return Ok(());
        };
        let wrong_world = make_grant(agent_byte, "player", "beta", "beta");
        prop_assert_eq!(
            world.join(wrong_world, b1, host_key.clone(), &mut store, 1_700_000_000),
            Err(JoinRefusal::WrongWorld {
                granted: "beta".to_owned(),
            })
        );

        let Ok(b2) = BridgeSession::start(&v1_tool_definitions()) else {
            return Ok(());
        };
        let outside_ceiling = make_grant(agent_byte, "player", "alpha", "beta");
        prop_assert_eq!(
            world.join(outside_ceiling, b2, host_key.clone(), &mut store, 1_700_000_001),
            Err(JoinRefusal::OutsideCeiling)
        );

        let Ok(b3) = BridgeSession::start(&v1_tool_definitions()) else {
            return Ok(());
        };
        let valid = make_grant(agent_byte, "player", "alpha", "alpha");
        prop_assert_eq!(
            world.join(valid.clone(), b3, host_key.clone(), &mut store, 1_700_000_002),
            Ok(())
        );

        let Ok(b4) = BridgeSession::start(&v1_tool_definitions()) else {
            return Ok(());
        };
        prop_assert_eq!(
            world.join(valid, b4, host_key, &mut store, 1_700_000_003),
            Err(JoinRefusal::AlreadyPresent)
        );
    }
}
