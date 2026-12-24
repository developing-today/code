#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::agent_quota_ledger::QuotaLedgerStore;
use id_caps::mcp_bridge::{BridgeSession, v1_tool_definitions};
use id_caps::mcp_policy::{CapabilityCeiling, Quota, RoleGrant};
use id_caps::role_config::QuotaClass;
use id_caps::world_agents::{
    ConcurrencyCaps, EVENT_AGENT_JOIN, EVENT_AGENT_JOIN_REFUSED, EVENT_AGENT_LEAVE, JoinRefusal,
    WorldAgents,
};
use proptest::prelude::*;

fn make_grant(agent: [u8; 32], world: &str, role: &str, ceiling_world: &str) -> RoleGrant {
    RoleGrant {
        agent_key: agent,
        agent_label: role.to_owned(),
        owner: "drew".to_owned(),
        world: world.to_owned(),
        capability_ref: format!("ref-{}-{}", agent[0], agent[1]),
        ceiling: CapabilityCeiling {
            tools: BTreeSet::from(["world.join".to_owned(), "world.leave".to_owned()]),
            worlds: BTreeSet::from([ceiling_world.to_owned()]),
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

proptest! {
    #[test]
    fn concurrency_cap_admits_exact_prefix_and_refuses_overflow_with_events(
        cap in 0u32..5,
        attempts in 1usize..8,
        role in "[a-z]{3,8}",
    ) {
        let caps = ConcurrencyCaps::none().with(role.clone(), cap);
        prop_assert_eq!(caps.cap(&role), Some(cap));
        let mut world = WorldAgents::new("arena", caps);
        let mut store = QuotaLedgerStore::new();

        let mut admitted = 0u64;
        for idx in 0..attempts {
            let mut key = [0u8; 32];
            key[0] = (idx as u8).saturating_add(1);
            let res = world.join(
                make_grant(key, "arena", &role, "arena"),
                bridge(),
                SigningKey::from_bytes(&[7u8; 32]),
                &mut store,
                100 + idx as u64,
            );
            if (idx as u64) < u64::from(cap) {
                prop_assert!(res.is_ok());
                admitted += 1;
                prop_assert_eq!(world.events().last().unwrap().kind.clone(), EVENT_AGENT_JOIN);
            } else {
                prop_assert!(matches!(res, Err(JoinRefusal::RoleAtCap { cap: c, .. }) if c == cap), "expected Err");
                prop_assert_eq!(world.events().last().unwrap().kind.clone(), EVENT_AGENT_JOIN_REFUSED);
            }
        }
        prop_assert_eq!(world.holding(&role), admitted);
        prop_assert_eq!(world.presence().len() as u64, admitted);
        prop_assert_eq!(world.events().len(), attempts);
    }

    #[test]
    fn duplicate_join_and_leave_preserve_presence_and_event_accounting(
        agent_seed in any::<u8>(),
        t0 in 1u64..10_000,
    ) {
        let agent = [agent_seed; 32];
        let mut world = WorldAgents::new("arena", ConcurrencyCaps::none());
        let mut store = QuotaLedgerStore::new();

        world
            .join(
                make_grant(agent, "arena", "scout", "arena"),
                bridge(),
                SigningKey::from_bytes(&[9u8; 32]),
                &mut store,
                t0,
            )
            .unwrap();
        let dup = world.join(
            make_grant(agent, "arena", "scout", "arena"),
            bridge(),
            SigningKey::from_bytes(&[9u8; 32]),
            &mut store,
            t0 + 1,
        );
        prop_assert!(matches!(dup, Err(JoinRefusal::AlreadyPresent)));
        prop_assert_eq!(world.holding("scout"), 1);

        let left = world.leave(&agent, &mut store, t0 + 2);
        prop_assert!(left.is_ok());
        prop_assert_eq!(world.holding("scout"), 0);
        prop_assert!(world.session(&agent).is_none());
        prop_assert_eq!(world.events().last().unwrap().kind.clone(), EVENT_AGENT_LEAVE);

        // Second leave fails closed with NotPresent
        let second_leave = world.leave(&agent, &mut store, t0 + 3);
        prop_assert!(second_leave.is_err());
    }

    #[test]
    fn wrong_world_and_outside_ceiling_refuse_without_mutating_presence(
        world_name in "[a-z]{3,8}",
        other_world in "[a-z]{3,8}",
        agent_seed in any::<u8>(),
    ) {
        prop_assume!(world_name != other_world);
        let agent = [agent_seed; 32];
        let mut world = WorldAgents::new(world_name.clone(), ConcurrencyCaps::none());
        let mut store = QuotaLedgerStore::new();

        let wrong = world.join(
            make_grant(agent, &other_world, "scout", &other_world),
            bridge(),
            SigningKey::from_bytes(&[5u8; 32]),
            &mut store,
            10,
        );
        prop_assert!(matches!(wrong, Err(JoinRefusal::WrongWorld { .. })), "expected Err");

        let outside = world.join(
            make_grant(agent, &world_name, "scout", &other_world),
            bridge(),
            SigningKey::from_bytes(&[5u8; 32]),
            &mut store,
            11,
        );
        prop_assert!(matches!(outside, Err(JoinRefusal::OutsideCeiling)));
        prop_assert!(world.presence().is_empty());
        prop_assert_eq!(world.events().len(), 2);
    }
}
