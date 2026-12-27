//! Cross-module property-based tests for `query_policy` and `world_agents`.
//!
//! Producer telemetry:
//! - Active model: Gemini (runtime exposes only the generic name `Gemini`)
//! - Run timestamp (UTC): 2026-12-27T08:48:32Z
//! - Run timestamp (America/Chicago): 2026-12-27T02:48:32-06:00
//! - Randomization seed: Gemini|2026-12-27T08:48:32Z|2026-12-27T02:48:32-06:00

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeSet, HashMap};

use ed25519_dalek::SigningKey;
use id_caps::agent_quota_ledger::QuotaLedgerStore;
use id_caps::mcp_bridge::{BridgeSession, v1_tool_definitions};
use id_caps::mcp_policy::{CapabilityCeiling, Quota, RoleGrant};
use id_caps::query_policy::{
    ClassifiedGraphPolicy, ClassifiedQueryContext, QueryOrigin, QuerySensitivity,
};
use id_caps::role_config::QuotaClass;
use id_caps::world_agents::{
    ConcurrencyCaps, EVENT_AGENT_JOIN, EVENT_AGENT_JOIN_REFUSED, EVENT_AGENT_LEAVE, JoinRefusal,
    WorldAgents,
};
use id_core::graph::query::{DisclosureProfile, GraphReadPolicy};
use id_core::signed_envelope::LogicalGraphId;
use proptest::prelude::*;

struct FixedAuthority {
    allow_all: bool,
    generation: u64,
}

impl GraphReadPolicy for FixedAuthority {
    fn may_read(&self, _graph: &LogicalGraphId) -> bool {
        self.allow_all
    }

    fn authority_generation(&self) -> u64 {
        self.generation
    }
}

fn sensitivity_strategy() -> impl Strategy<Value = QuerySensitivity> {
    prop_oneof![
        Just(QuerySensitivity::S0),
        Just(QuerySensitivity::S1),
        Just(QuerySensitivity::S2),
        Just(QuerySensitivity::S3),
    ]
}

fn origin_strategy() -> impl Strategy<Value = QueryOrigin> {
    prop_oneof![Just(QueryOrigin::Local), Just(QueryOrigin::Remote)]
}

fn make_grant(agent_key: [u8; 32], world: &str, ceiling_world: &str, role: &str) -> RoleGrant {
    RoleGrant {
        agent_key,
        agent_label: role.to_owned(),
        owner: "prop-owner".to_owned(),
        world: world.to_owned(),
        capability_ref: format!("grant-{}-{}", agent_key[0], agent_key[1]),
        ceiling: CapabilityCeiling {
            tools: BTreeSet::from(["world.join".to_owned(), "world.leave".to_owned()]),
            worlds: BTreeSet::from([ceiling_world.to_owned()]),
            object_classes: BTreeSet::from(["cell".to_owned()]),
            program_allowlist: BTreeSet::new(),
        },
        role: role.to_owned(),
        quota_class: QuotaClass {
            budget: Quota {
                frames: 32,
                tool_calls: 32,
                program_invocations: 0,
            },
            replenishment: None,
        },
        rate_limits: Vec::new(),
    }
}

proptest! {
    #[test]
    fn query_policy_classification_s3_withholding_and_generation_determinism(
        g1_byte in any::<u8>(),
        g2_byte in any::<u8>(),
        s1 in sensitivity_strategy(),
        s2 in sensitivity_strategy(),
        clearance in sensitivity_strategy(),
        origin in origin_strategy(),
        base_allow in any::<bool>(),
        base_gen in any::<u64>(),
    ) {
        prop_assume!(g1_byte != g2_byte);
        let g1 = LogicalGraphId::new([g1_byte; 32]);
        let g2 = LogicalGraphId::new([g2_byte; 32]);
        let g_unlisted = LogicalGraphId::new([g1_byte.wrapping_add(1).wrapping_add(g2_byte); 32]);

        let mut map_a = HashMap::new();
        map_a.insert(g1, s1);
        map_a.insert(g2, s2);

        let mut map_b = HashMap::new();
        map_b.insert(g2, s2);
        map_b.insert(g1, s1);

        let ctx = ClassifiedQueryContext::new(&map_a, clearance, origin);
        prop_assert_eq!(ctx.clearance(), clearance);
        prop_assert_eq!(ctx.origin(), origin);
        prop_assert_eq!(ctx.effective_sensitivity(&g1), s1);
        if g_unlisted != g1 && g_unlisted != g2 {
            prop_assert_eq!(ctx.effective_sensitivity(&g_unlisted), QuerySensitivity::S2);
        }

        // S3 remote withholding invariant.
        if s1 == QuerySensitivity::S3 && origin == QueryOrigin::Remote {
            prop_assert!(!ctx.permits_classification(&g1));
        }

        let authority = FixedAuthority {
            allow_all: base_allow,
            generation: base_gen,
        };
        let policy_a = ClassifiedGraphPolicy {
            authority: &authority,
            classifications: &map_a,
            clearance,
            origin,
        };
        let policy_b = ClassifiedGraphPolicy {
            authority: &authority,
            classifications: &map_b,
            clearance,
            origin,
        };

        // Always LowDisclosure and insertion-order-independent generation.
        prop_assert_eq!(policy_a.disclosure_profile(), DisclosureProfile::LowDisclosure);
        prop_assert_eq!(policy_a.authority_generation(), policy_b.authority_generation());

        // `may_read` agrees with base authority AND context classification check.
        prop_assert_eq!(
            policy_a.may_read(&g1),
            base_allow && ctx.permits_classification(&g1)
        );
    }

    #[test]
    fn world_agents_concurrency_caps_refusals_and_leave_lifecycle(
        a_byte in 1_u8..120_u8,
        b_byte in 121_u8..250_u8,
        host_seed in any::<[u8; 32]>(),
        now in 1_000_u64..10_000_000_u64,
    ) {
        let world = "prop-world";
        let role = "player";
        let mut agents = WorldAgents::new(world, ConcurrencyCaps::none().with(role, 1));
        let mut store = QuotaLedgerStore::default();
        let host_key = SigningKey::from_bytes(&host_seed);

        let key_a = [a_byte; 32];
        let key_b = [b_byte; 32];

        // WrongWorld refusal.
        let wrong_world_grant = make_grant(key_a, "other-world", "other-world", role);
        let bridge_w = BridgeSession::start(&v1_tool_definitions()).unwrap();
        let res_w = agents.join(wrong_world_grant, bridge_w, host_key.clone(), &mut store, now);
        prop_assert_eq!(
            res_w,
            Err(JoinRefusal::WrongWorld {
                granted: "other-world".to_owned(),
            })
        );

        // OutsideCeiling refusal.
        let outside_grant = make_grant(key_a, world, "different-ceiling", role);
        let bridge_o = BridgeSession::start(&v1_tool_definitions()).unwrap();
        let res_o = agents.join(outside_grant, bridge_o, host_key.clone(), &mut store, now + 1);
        prop_assert_eq!(res_o, Err(JoinRefusal::OutsideCeiling));

        // Valid join succeeds and increments holding to 1.
        let grant_a = make_grant(key_a, world, world, role);
        let bridge_a = BridgeSession::start(&v1_tool_definitions()).unwrap();
        prop_assert_eq!(
            agents.join(grant_a.clone(), bridge_a, host_key.clone(), &mut store, now + 2),
            Ok(())
        );
        prop_assert_eq!(agents.holding(role), 1);

        // Duplicate join is AlreadyPresent.
        let bridge_dup = BridgeSession::start(&v1_tool_definitions()).unwrap();
        prop_assert_eq!(
            agents.join(grant_a, bridge_dup, host_key.clone(), &mut store, now + 3),
            Err(JoinRefusal::AlreadyPresent)
        );

        // Second distinct agent hits RoleAtCap(1).
        let grant_b = make_grant(key_b, world, world, role);
        let bridge_b1 = BridgeSession::start(&v1_tool_definitions()).unwrap();
        prop_assert_eq!(
            agents.join(grant_b.clone(), bridge_b1, host_key.clone(), &mut store, now + 4),
            Err(JoinRefusal::RoleAtCap {
                role: role.to_owned(),
                cap: 1,
            })
        );

        // Leave frees the slot and lets agent B join.
        let left = agents.leave(&key_a, &mut store, now + 5);
        prop_assert!(left.is_ok());
        prop_assert_eq!(agents.holding(role), 0);

        let bridge_b2 = BridgeSession::start(&v1_tool_definitions()).unwrap();
        prop_assert_eq!(
            agents.join(grant_b, bridge_b2, host_key, &mut store, now + 6),
            Ok(())
        );
        prop_assert_eq!(agents.holding(role), 1);

        // Events have strictly sequential `seq` and expected kinds.
        let events = agents.events();
        for (idx, ev) in events.iter().enumerate() {
            prop_assert_eq!(ev.seq, idx as u64);
        }
        prop_assert_eq!(events[0].kind.as_str(), EVENT_AGENT_JOIN_REFUSED);
        prop_assert_eq!(events[2].kind.as_str(), EVENT_AGENT_JOIN);
        prop_assert_eq!(events[5].kind.as_str(), EVENT_AGENT_LEAVE);
    }

    #[test]
    fn cross_module_world_presence_and_query_policy_gating(
        agent_byte in 1_u8..250_u8,
        graph_byte in any::<u8>(),
        clearance in sensitivity_strategy(),
        origin in origin_strategy(),
    ) {
        let world = "gated-world";
        let agent_key = [agent_byte; 32];
        let mut agents = WorldAgents::new(world, ConcurrencyCaps::none());
        let mut store = QuotaLedgerStore::default();
        let host_key = SigningKey::from_bytes(&[9_u8; 32]);
        let bridge = BridgeSession::start(&v1_tool_definitions()).unwrap();
        let grant = make_grant(agent_key, world, world, "archivist");

        prop_assert!(agents.session(&agent_key).is_none());
        prop_assert_eq!(agents.join(grant, bridge, host_key, &mut store, 1_700_000_000), Ok(()));
        prop_assert!(agents.session(&agent_key).is_some());

        let graph = LogicalGraphId::new([graph_byte; 32]);
        let mut classifications = HashMap::new();
        classifications.insert(graph, QuerySensitivity::S3);
        let ctx = ClassifiedQueryContext::new(&classifications, clearance, origin);

        let effective_allow = agents.session(&agent_key).is_some() && ctx.permits_classification(&graph);
        prop_assert_eq!(
            effective_allow,
            clearance == QuerySensitivity::S3 && origin == QueryOrigin::Local
        );
    }
}
