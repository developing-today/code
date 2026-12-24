#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::agent_quota_ledger::QuotaLedgerStore;
use id_caps::mcp_bridge::{BridgeSession, v1_tool_definitions};
use id_caps::mcp_policy::{CapabilityCeiling, Quota, RoleGrant};
use id_caps::role_config::QuotaClass;
use id_caps::world_agents::{ConcurrencyCaps, JoinRefusal, WorldAgents};

fn make_grant(agent: [u8; 32], world: &str, role: &str) -> RoleGrant {
    RoleGrant {
        agent_key: agent,
        agent_label: role.to_owned(),
        owner: "drew".to_owned(),
        world: world.to_owned(),
        capability_ref: format!("grant-{}", agent[0]),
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

#[test]
fn world_agents_enforces_concurrency_cap_and_releases_on_leave() {
    let caps = ConcurrencyCaps::none().with("scout", 1);
    assert_eq!(caps.cap("scout"), Some(1));

    let mut agents = WorldAgents::new("arena", caps);
    assert_eq!(agents.world(), "arena");
    let mut store = QuotaLedgerStore::new();
    let host_key = SigningKey::from_bytes(&[7_u8; 32]);

    let a1 = [1_u8; 32];
    let a2 = [2_u8; 32];

    let wrong_world = agents.join(
        make_grant(a1, "other-world", "scout"),
        BridgeSession::start(&v1_tool_definitions()).unwrap(),
        host_key.clone(),
        &mut store,
        1_000,
    );
    assert!(matches!(wrong_world, Err(JoinRefusal::WrongWorld { .. })));

    agents
        .join(
            make_grant(a1, "arena", "scout"),
            BridgeSession::start(&v1_tool_definitions()).unwrap(),
            host_key.clone(),
            &mut store,
            1_000,
        )
        .unwrap();
    assert_eq!(agents.holding("scout"), 1);
    assert_eq!(agents.presence().len(), 1);
    assert!(agents.session(&a1).is_some());

    let at_cap = agents.join(
        make_grant(a2, "arena", "scout"),
        BridgeSession::start(&v1_tool_definitions()).unwrap(),
        host_key,
        &mut store,
        1_001,
    );
    assert_eq!(
        at_cap,
        Err(JoinRefusal::RoleAtCap {
            role: "scout".to_owned(),
            cap: 1,
        })
    );

    let audit = agents.leave(&a1, &mut store, 1_010).unwrap();
    assert!(audit.is_empty());
    assert_eq!(agents.holding("scout"), 0);
    assert!(!store.is_checked_out(&a1, "arena"));
}
