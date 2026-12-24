#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::agent_quota_ledger::QuotaLedgerStore;
use id_caps::mcp_bridge::{BridgeSession, v1_tool_definitions};
use id_caps::mcp_policy::{CapabilityCeiling, Quota, RoleGrant};
use id_caps::role_config::QuotaClass;
use id_caps::world_agents::{
    ConcurrencyCaps, EVENT_AGENT_JOIN, EVENT_AGENT_LEAVE, JoinRefusal, WorldAgents,
};

fn grant(agent: [u8; 32], world: &str, role: &str) -> RoleGrant {
    RoleGrant {
        agent_key: agent,
        agent_label: role.to_owned(),
        owner: "drew".to_owned(),
        world: world.to_owned(),
        capability_ref: format!("ref-{}", agent[0]),
        ceiling: CapabilityCeiling {
            tools: BTreeSet::from(["world.join".to_owned(), "world.leave".to_owned()]),
            worlds: BTreeSet::from([world.to_owned()]),
            object_classes: BTreeSet::new(),
            program_allowlist: BTreeSet::new(),
        },
        role: role.to_owned(),
        quota_class: QuotaClass {
            budget: Quota {
                frames: 10,
                tool_calls: 10,
                program_invocations: 2,
            },
            replenishment: None,
        },
        rate_limits: Vec::new(),
    }
}

fn bridge() -> BridgeSession {
    BridgeSession::start(&v1_tool_definitions()).unwrap()
}

#[test]
fn join_and_leave_update_presence_and_audit_events() {
    let mut world = WorldAgents::new("arena", ConcurrencyCaps::none());
    let mut store = QuotaLedgerStore::new();
    let host_key = SigningKey::from_bytes(&[7; 32]);
    let agent = [1_u8; 32];

    world
        .join(
            grant(agent, "arena", "scout"),
            bridge(),
            host_key,
            &mut store,
            100,
        )
        .unwrap();
    assert_eq!(world.holding("scout"), 1);
    assert_eq!(world.presence().len(), 1);
    assert!(world.session(&agent).is_some());

    let audit = world.leave(&agent, &mut store, 110).unwrap();
    assert!(audit.is_empty());
    assert_eq!(world.holding("scout"), 0);
    assert_eq!(world.events().first().unwrap().kind, EVENT_AGENT_JOIN);
    assert_eq!(world.events().last().unwrap().kind, EVENT_AGENT_LEAVE);
}

#[test]
fn role_concurrency_cap_and_wrong_world_are_refused() {
    let caps = ConcurrencyCaps::none().with("scout", 1);
    assert_eq!(caps.cap("scout"), Some(1));
    let mut world = WorldAgents::new("arena", caps);
    let mut store = QuotaLedgerStore::new();

    let wrong = world.join(
        grant([2; 32], "other-world", "scout"),
        bridge(),
        SigningKey::from_bytes(&[7; 32]),
        &mut store,
        100,
    );
    assert!(matches!(wrong, Err(JoinRefusal::WrongWorld { .. })));

    world
        .join(
            grant([3; 32], "arena", "scout"),
            bridge(),
            SigningKey::from_bytes(&[7; 32]),
            &mut store,
            101,
        )
        .unwrap();
    let capped = world.join(
        grant([4; 32], "arena", "scout"),
        bridge(),
        SigningKey::from_bytes(&[7; 32]),
        &mut store,
        102,
    );
    assert!(matches!(capped, Err(JoinRefusal::RoleAtCap { .. })));
}

#[test]
fn leave_for_absent_agent_returns_not_present() {
    let mut world = WorldAgents::new("arena", ConcurrencyCaps::none());
    let mut store = QuotaLedgerStore::new();
    let err = world.leave(&[99; 32], &mut store, 200).unwrap_err();
    assert_eq!(err.agent_key, [99; 32]);
}
