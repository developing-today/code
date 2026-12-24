#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::agent_quota_ledger::QuotaLedgerStore;
use id_caps::mcp_bridge::{BridgeSession, v1_tool_definitions};
use id_caps::mcp_policy::{CapabilityCeiling, Quota, RoleGrant};
use id_caps::role_config::QuotaClass;
use id_caps::world_agents::{ConcurrencyCaps, JoinRefusal, WorldAgents};

fn grant(key: [u8; 32], world: &str, role: &str) -> RoleGrant {
    RoleGrant {
        agent_key: key,
        agent_label: format!("agent-{}", key[0]),
        owner: "alice".to_owned(),
        world: world.to_owned(),
        capability_ref: "cap:1".to_owned(),
        ceiling: CapabilityCeiling {
            tools: BTreeSet::from(["world.join".to_owned()]),
            worlds: BTreeSet::from([world.to_owned()]),
            object_classes: BTreeSet::new(),
            program_allowlist: BTreeSet::new(),
        },
        role: role.to_owned(),
        quota_class: QuotaClass {
            budget: Quota {
                frames: 10,
                tool_calls: 10,
                program_invocations: 5,
            },
            replenishment: None,
        },
        rate_limits: Vec::new(),
    }
}

#[test]
fn join_refuses_wrong_world_and_enforces_role_concurrency_cap() {
    let mut agents = WorldAgents::new("world-a", ConcurrencyCaps::none().with("worker", 1));
    let mut store = QuotaLedgerStore::new();
    let defs = v1_tool_definitions();

    let wrong = agents
        .join(
            grant([1u8; 32], "world-b", "worker"),
            BridgeSession::start(&defs).unwrap(),
            SigningKey::from_bytes(&[1u8; 32]),
            &mut store,
            1_000,
        )
        .unwrap_err();
    assert_eq!(
        wrong,
        JoinRefusal::WrongWorld {
            granted: "world-b".to_owned()
        }
    );

    agents
        .join(
            grant([2u8; 32], "world-a", "worker"),
            BridgeSession::start(&defs).unwrap(),
            SigningKey::from_bytes(&[2u8; 32]),
            &mut store,
            1_001,
        )
        .unwrap();
    assert_eq!(agents.holding("worker"), 1);

    let at_cap = agents
        .join(
            grant([3u8; 32], "world-a", "worker"),
            BridgeSession::start(&defs).unwrap(),
            SigningKey::from_bytes(&[3u8; 32]),
            &mut store,
            1_002,
        )
        .unwrap_err();
    assert!(matches!(at_cap, JoinRefusal::RoleAtCap { .. }));
}

#[test]
fn leave_releases_slot_and_returns_audit_events() {
    let mut agents = WorldAgents::new("world-a", ConcurrencyCaps::none().with("worker", 1));
    let mut store = QuotaLedgerStore::new();
    let defs = v1_tool_definitions();
    let key = [4u8; 32];

    agents
        .join(
            grant(key, "world-a", "worker"),
            BridgeSession::start(&defs).unwrap(),
            SigningKey::from_bytes(&[4u8; 32]),
            &mut store,
            1_000,
        )
        .unwrap();
    assert_eq!(agents.presence().len(), 1);

    let audit = agents.leave(&key, &mut store, 1_010).unwrap();
    assert!(audit.is_empty());
    assert!(agents.presence().is_empty());
    assert!(agents.leave(&key, &mut store, 1_011).is_err());
}

#[test]
fn duplicate_join_for_present_agent_is_refused() {
    let mut agents = WorldAgents::new("world-a", ConcurrencyCaps::none());
    let mut store = QuotaLedgerStore::new();
    let defs = v1_tool_definitions();
    let key = [5u8; 32];

    agents
        .join(
            grant(key, "world-a", "worker"),
            BridgeSession::start(&defs).unwrap(),
            SigningKey::from_bytes(&[5u8; 32]),
            &mut store,
            1_000,
        )
        .unwrap();
    let dup = agents
        .join(
            grant(key, "world-a", "worker"),
            BridgeSession::start(&defs).unwrap(),
            SigningKey::from_bytes(&[6u8; 32]),
            &mut store,
            1_001,
        )
        .unwrap_err();
    assert_eq!(dup, JoinRefusal::AlreadyPresent);
}
