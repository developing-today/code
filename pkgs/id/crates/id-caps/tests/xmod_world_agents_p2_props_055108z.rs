//! Pass-2 property-based tests for `id_caps::world_agents`.
//!
//! Covers:
//! 1. `ConcurrencyCaps` serde round-trip, unknown-field rejection, and role lookup.
//! 2. `JoinRefusal`, `PresenceEvent`, and `AgentPresence` serde round-trip and strictness.
//! 3. `WorldAgents::join` refusal precedence (`WrongWorld` > `OutsideCeiling` > `AlreadyPresent` > `RoleAtCap`)
//!    and strictly monotonic `PresenceEvent.seq`.
//! 4. Per-role concurrency cap enforcement, ascending `presence()` ordering, and slot release on `leave`.
//! 5. `set_caps` governing future joins without evicting already-present agents.
//! 6. `NotPresent` error invariants across `act`, `refresh_ceiling`, `offer_review`, `leave`, `session`, and `spend`.
//! 7. `LedgerCheckedOut` isolation across twin `WorldAgents` instances sharing a `QuotaLedgerStore`,
//!    followed by successful handoff after `leave`.
//! 8. `observe_frame` and `review` invariants across multi-agent worlds.
//!
//! Refs #10049, #10050, #6302.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::agent_quota_ledger::QuotaLedgerStore;
use id_caps::mcp_bridge::{BridgeSession, v1_tool_definitions};
use id_caps::mcp_policy::{CapabilityCeiling, PolicyOutcome, Quota, RoleGrant};
use id_caps::owner_review::ReviewQueue;
use id_caps::role_config::{QuotaClass, ReviewPolicy};
use id_caps::world_agents::{
    AgentPresence, ConcurrencyCaps, EVENT_AGENT_JOIN, EVENT_AGENT_JOIN_REFUSED, EVENT_AGENT_LEAVE,
    JoinRefusal, NotPresent, PresenceEvent, WorldAgents,
};
use proptest::prelude::*;
use serde_json::json;

const BASE_NOW: u64 = 1_700_000_000;

fn host_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn make_bridge() -> Result<BridgeSession, String> {
    BridgeSession::start(&v1_tool_definitions()).map_err(|err| format!("bridge start failed: {err}"))
}

fn make_grant(
    agent_key: [u8; 32],
    world: &str,
    ceiling_worlds: BTreeSet<String>,
    role: &str,
    owner: &str,
) -> RoleGrant {
    RoleGrant {
        agent_key,
        agent_label: format!("{role}-{}", agent_key[0]),
        owner: owner.to_owned(),
        world: world.to_owned(),
        capability_ref: format!("grant-{}-{}", role, agent_key[0]),
        ceiling: CapabilityCeiling {
            tools: BTreeSet::from([
                "world.join".to_owned(),
                "world.leave".to_owned(),
                "screen.read".to_owned(),
            ]),
            worlds: ceiling_worlds,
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

fn ident_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,12}"
}

fn join_refusal_strategy() -> impl Strategy<Value = JoinRefusal> {
    prop_oneof![
        ident_strategy().prop_map(|granted| JoinRefusal::WrongWorld { granted }),
        Just(JoinRefusal::OutsideCeiling),
        Just(JoinRefusal::AlreadyPresent),
        (ident_strategy(), 0u32..=16u32).prop_map(|(role, cap)| JoinRefusal::RoleAtCap { role, cap }),
        Just(JoinRefusal::LedgerCheckedOut),
    ]
}

proptest! {
    #[test]
    fn prop_concurrency_caps_serde_roundtrip_and_lookup(
        entries in proptest::collection::btree_map(ident_strategy(), 0u32..=64u32, 0..8),
        missing_role in "[a-z]{1,4}_unconfigured_[0-9]{1,3}",
    ) {
        let mut caps = ConcurrencyCaps::none();
        for (role, max) in &entries {
            caps = caps.with(role.clone(), *max);
        }

        for (role, max) in &entries {
            prop_assert_eq!(caps.cap(role), Some(*max));
        }
        prop_assert_eq!(caps.cap(&missing_role), None);

        let serialized = serde_json::to_value(&caps)
            .map_err(|err| TestCaseError::fail(format!("serialize failed: {err}")))?;
        let decoded: ConcurrencyCaps = serde_json::from_value(serialized.clone())
            .map_err(|err| TestCaseError::fail(format!("deserialize failed: {err}")))?;
        prop_assert_eq!(&decoded, &caps);

        let mut with_extra = serialized;
        if let Some(obj) = with_extra.as_object_mut() {
            obj.insert("unexpected_cap_field".to_owned(), json!(1));
        }
        prop_assert!(serde_json::from_value::<ConcurrencyCaps>(with_extra).is_err());
    }

    #[test]
    fn prop_join_refusal_and_presence_serde_roundtrip(
        seq in 0u64..10_000u64,
        world in ident_strategy(),
        key_byte in any::<u8>(),
        agent_label in ident_strategy(),
        owner in ident_strategy(),
        role in ident_strategy(),
        refusal in proptest::option::of(join_refusal_strategy()),
        at in 0u64..2_000_000_000u64,
    ) {
        let agent_key = [key_byte; 32];
        let kind = if refusal.is_some() {
            EVENT_AGENT_JOIN_REFUSED.to_owned()
        } else {
            EVENT_AGENT_JOIN.to_owned()
        };

        if let Some(ref r) = refusal {
            let text = format!("{r}");
            prop_assert!(!text.is_empty());
            let r_json = serde_json::to_value(r)
                .map_err(|err| TestCaseError::fail(format!("refusal serialize failed: {err}")))?;
            let r_back: JoinRefusal = serde_json::from_value(r_json)
                .map_err(|err| TestCaseError::fail(format!("refusal deserialize failed: {err}")))?;
            prop_assert_eq!(&r_back, r);
        }

        let event = PresenceEvent {
            seq,
            kind,
            world,
            agent_key,
            agent_label: agent_label.clone(),
            owner: owner.clone(),
            role: role.clone(),
            refusal,
            at,
        };
        let ev_val = serde_json::to_value(&event)
            .map_err(|err| TestCaseError::fail(format!("event serialize failed: {err}")))?;
        let ev_back: PresenceEvent = serde_json::from_value(ev_val.clone())
            .map_err(|err| TestCaseError::fail(format!("event deserialize failed: {err}")))?;
        prop_assert_eq!(&ev_back, &event);

        let mut ev_extra = ev_val;
        if let Some(obj) = ev_extra.as_object_mut() {
            obj.insert("extra_unknown".to_owned(), json!(true));
        }
        prop_assert!(serde_json::from_value::<PresenceEvent>(ev_extra).is_err());

        let presence = AgentPresence {
            agent_key,
            agent_label,
            owner,
            role,
        };
        let pr_val = serde_json::to_value(&presence)
            .map_err(|err| TestCaseError::fail(format!("presence serialize failed: {err}")))?;
        let pr_back: AgentPresence = serde_json::from_value(pr_val.clone())
            .map_err(|err| TestCaseError::fail(format!("presence deserialize failed: {err}")))?;
        prop_assert_eq!(&pr_back, &presence);

        let mut pr_extra = pr_val;
        if let Some(obj) = pr_extra.as_object_mut() {
            obj.insert("extra_unknown".to_owned(), json!(true));
        }
        prop_assert!(serde_json::from_value::<AgentPresence>(pr_extra).is_err());
    }

    #[test]
    fn prop_join_refusal_precedence_and_event_seq(
        world_name in ident_strategy(),
        role in ident_strategy(),
        owner in ident_strategy(),
        seed in 1u8..=200u8,
    ) {
        let mut store = QuotaLedgerStore::new();
        let mut world = WorldAgents::new(
            world_name.clone(),
            ConcurrencyCaps::none().with(role.clone(), 1),
        );
        let first_key = [seed; 32];
        let second_key = [seed.wrapping_add(1); 32];
        let other_world = format!("{world_name}-other");

        // Admit first_key so role is at cap (1/1) and first_key is present.
        let valid_grant = make_grant(
            first_key,
            &world_name,
            BTreeSet::from([world_name.clone()]),
            &role,
            &owner,
        );
        let bridge = make_bridge().map_err(TestCaseError::fail)?;
        prop_assert_eq!(
            world.join(valid_grant, bridge, host_key(seed), &mut store, BASE_NOW),
            Ok(())
        );

        // 1) WrongWorld beats OutsideCeiling, AlreadyPresent, and RoleAtCap.
        let wrong_world_grant = make_grant(first_key, &other_world, BTreeSet::new(), &role, &owner);
        let bridge = make_bridge().map_err(TestCaseError::fail)?;
        prop_assert_eq!(
            world.join(wrong_world_grant, bridge, host_key(seed), &mut store, BASE_NOW + 1),
            Err(JoinRefusal::WrongWorld {
                granted: other_world,
            })
        );

        // 2) OutsideCeiling beats AlreadyPresent and RoleAtCap.
        let outside_grant = make_grant(first_key, &world_name, BTreeSet::new(), &role, &owner);
        let bridge = make_bridge().map_err(TestCaseError::fail)?;
        prop_assert_eq!(
            world.join(outside_grant, bridge, host_key(seed), &mut store, BASE_NOW + 2),
            Err(JoinRefusal::OutsideCeiling)
        );

        // 3) AlreadyPresent beats RoleAtCap.
        let dup_grant = make_grant(
            first_key,
            &world_name,
            BTreeSet::from([world_name.clone()]),
            &role,
            &owner,
        );
        let bridge = make_bridge().map_err(TestCaseError::fail)?;
        prop_assert_eq!(
            world.join(dup_grant, bridge, host_key(seed), &mut store, BASE_NOW + 3),
            Err(JoinRefusal::AlreadyPresent)
        );

        // 4) RoleAtCap fires for a distinct second agent.
        let at_cap_grant = make_grant(
            second_key,
            &world_name,
            BTreeSet::from([world_name.clone()]),
            &role,
            &owner,
        );
        let bridge = make_bridge().map_err(TestCaseError::fail)?;
        prop_assert_eq!(
            world.join(at_cap_grant, bridge, host_key(seed), &mut store, BASE_NOW + 4),
            Err(JoinRefusal::RoleAtCap {
                role: role.clone(),
                cap: 1,
            })
        );

        // All 5 events have contiguous seq 0..5, with 1 join and 4 refusals.
        let events = world.events();
        prop_assert_eq!(events.len(), 5);
        for (idx, ev) in events.iter().enumerate() {
            prop_assert_eq!(ev.seq, idx as u64);
            prop_assert_eq!(&ev.world, &world_name);
        }
        prop_assert_eq!(events[0].kind.as_str(), EVENT_AGENT_JOIN);
        prop_assert!(events[1..].iter().all(|e| e.kind == EVENT_AGENT_JOIN_REFUSED));
        prop_assert_eq!(world.presence().len(), 1);
        prop_assert_eq!(world.holding(&role), 1);
    }

    #[test]
    fn prop_role_cap_enforcement_and_leave_frees_slot(
        world_name in ident_strategy(),
        role in ident_strategy(),
        cap in 0u32..=4u32,
        n_agents in 1usize..=7usize,
        base_key in 10u8..=200u8,
    ) {
        let mut store = QuotaLedgerStore::new();
        let mut world = WorldAgents::new(
            world_name.clone(),
            ConcurrencyCaps::none().with(role.clone(), cap),
        );

        let expected_admitted = (cap as usize).min(n_agents);
        let mut admitted_keys = Vec::new();
        let mut refused_keys = Vec::new();

        for i in 0..n_agents {
            let key = [base_key.wrapping_add(i as u8); 32];
            let grant = make_grant(
                key,
                &world_name,
                BTreeSet::from([world_name.clone()]),
                &role,
                "owner",
            );
            let bridge = make_bridge().map_err(TestCaseError::fail)?;
            let res = world.join(grant, bridge, host_key(1), &mut store, BASE_NOW + i as u64);
            if i < expected_admitted {
                prop_assert_eq!(res, Ok(()));
                admitted_keys.push(key);
            } else {
                prop_assert_eq!(
                    res,
                    Err(JoinRefusal::RoleAtCap {
                        role: role.clone(),
                        cap,
                    })
                );
                refused_keys.push(key);
            }
        }

        prop_assert_eq!(world.holding(&role), expected_admitted as u64);
        let presence = world.presence();
        prop_assert_eq!(presence.len(), expected_admitted);
        for pair in presence.windows(2) {
            prop_assert!(pair[0].agent_key < pair[1].agent_key);
        }

        // If at least one agent was admitted and one refused, leaving frees a slot.
        if let (Some(&leaver), Some(&waiter)) = (admitted_keys.first(), refused_keys.first()) {
            let leave_res = world.leave(&leaver, &mut store, BASE_NOW + 100);
            prop_assert!(leave_res.is_ok());
            prop_assert_eq!(world.holding(&role), (expected_admitted - 1) as u64);

            let last_ev = world.events().last();
            prop_assert!(matches!(last_ev, Some(ev) if ev.kind == EVENT_AGENT_LEAVE));

            let grant = make_grant(
                waiter,
                &world_name,
                BTreeSet::from([world_name.clone()]),
                &role,
                "owner",
            );
            let bridge = make_bridge().map_err(TestCaseError::fail)?;
            prop_assert_eq!(
                world.join(grant, bridge, host_key(1), &mut store, BASE_NOW + 101),
                Ok(())
            );
            prop_assert_eq!(world.holding(&role), expected_admitted as u64);
        }
    }

    #[test]
    fn prop_set_caps_governs_future_joins_without_evicting_present(
        world_name in ident_strategy(),
        role in ident_strategy(),
        initial_count in 1usize..=4usize,
    ) {
        let mut store = QuotaLedgerStore::new();
        let mut world = WorldAgents::new(world_name.clone(), ConcurrencyCaps::none());

        for i in 0..initial_count {
            let key = [(i as u8) + 1; 32];
            let grant = make_grant(
                key,
                &world_name,
                BTreeSet::from([world_name.clone()]),
                &role,
                "owner",
            );
            let bridge = make_bridge().map_err(TestCaseError::fail)?;
            prop_assert_eq!(
                world.join(grant, bridge, host_key(2), &mut store, BASE_NOW + i as u64),
                Ok(())
            );
        }

        // Tighten cap to 0: present agents remain, future joins are refused.
        world.set_caps(ConcurrencyCaps::none().with(role.clone(), 0));
        prop_assert_eq!(world.caps().cap(&role), Some(0));
        prop_assert_eq!(world.holding(&role), initial_count as u64);
        prop_assert_eq!(world.presence().len(), initial_count);

        let newcomer = [99u8; 32];
        let newcomer_grant = make_grant(
            newcomer,
            &world_name,
            BTreeSet::from([world_name]),
            &role,
            "owner",
        );
        let bridge = make_bridge().map_err(TestCaseError::fail)?;
        prop_assert_eq!(
            world.join(newcomer_grant, bridge, host_key(2), &mut store, BASE_NOW + 50),
            Err(JoinRefusal::RoleAtCap { role, cap: 0 })
        );
    }

    #[test]
    fn prop_not_present_errors_on_absent_agent_operations(
        world_name in ident_strategy(),
        absent_byte in any::<u8>(),
        now in 0u64..2_000_000_000u64,
    ) {
        let mut store = QuotaLedgerStore::new();
        let mut world = WorldAgents::new(world_name.clone(), ConcurrencyCaps::none());
        let absent = [absent_byte; 32];
        let expected = NotPresent { agent_key: absent };

        prop_assert_eq!(world.world(), world_name.as_str());
        prop_assert!(world.session(&absent).is_none());
        prop_assert!(world.spend(&absent, now).is_none());
        prop_assert_eq!(world.act(&absent, "screen.read", &json!({}), now), Err(expected));

        let ceiling = CapabilityCeiling {
            tools: BTreeSet::new(),
            worlds: BTreeSet::from([world_name]),
            object_classes: BTreeSet::new(),
            program_allowlist: BTreeSet::new(),
        };
        prop_assert_eq!(world.refresh_ceiling(&absent, ceiling), Err(expected));

        let mut queue = ReviewQueue::default();
        let policy = ReviewPolicy {
            queue_above_ceiling: true,
            digest_every_refusals: 3,
        };
        prop_assert_eq!(
            world.offer_review(&mut queue, &absent, &policy, "chat.post", &json!({}), now),
            Err(expected)
        );
        prop_assert_eq!(world.leave(&absent, &mut store, now), Err(expected));
        prop_assert!(world.events().is_empty());
        prop_assert!(!format!("{expected}").is_empty());
    }

    #[test]
    fn prop_ledger_checked_out_across_twin_worlds_and_rejoin_after_leave(
        world_name in ident_strategy(),
        role in ident_strategy(),
        key_byte in 1u8..=250u8,
    ) {
        let mut store = QuotaLedgerStore::new();
        let mut world_a = WorldAgents::new(world_name.clone(), ConcurrencyCaps::none());
        let mut world_b = WorldAgents::new(world_name.clone(), ConcurrencyCaps::none());
        let agent = [key_byte; 32];

        let grant_a = make_grant(
            agent,
            &world_name,
            BTreeSet::from([world_name.clone()]),
            &role,
            "owner",
        );
        let bridge_a = make_bridge().map_err(TestCaseError::fail)?;
        prop_assert_eq!(
            world_a.join(grant_a, bridge_a, host_key(3), &mut store, BASE_NOW),
            Ok(())
        );

        // Twin world cannot check out the same live ledger.
        let grant_b1 = make_grant(
            agent,
            &world_name,
            BTreeSet::from([world_name.clone()]),
            &role,
            "owner",
        );
        let bridge_b1 = make_bridge().map_err(TestCaseError::fail)?;
        prop_assert_eq!(
            world_b.join(grant_b1, bridge_b1, host_key(3), &mut store, BASE_NOW + 1),
            Err(JoinRefusal::LedgerCheckedOut)
        );
        prop_assert_eq!(world_b.events().len(), 1);
        prop_assert_eq!(world_b.events()[0].kind.as_str(), EVENT_AGENT_JOIN_REFUSED);

        // Once world_a returns the ledger via leave, world_b can admit the agent.
        prop_assert!(world_a.leave(&agent, &mut store, BASE_NOW + 2).is_ok());
        let grant_b2 = make_grant(
            agent,
            &world_name,
            BTreeSet::from([world_name]),
            &role,
            "owner",
        );
        let bridge_b2 = make_bridge().map_err(TestCaseError::fail)?;
        prop_assert_eq!(
            world_b.join(grant_b2, bridge_b2, host_key(3), &mut store, BASE_NOW + 3),
            Ok(())
        );
        prop_assert_eq!(world_b.presence().len(), 1);
    }

    #[test]
    fn prop_observe_frame_and_review_scale_with_present_agents(
        world_name in ident_strategy(),
        role in ident_strategy(),
        n_agents in 1usize..=4usize,
        recent in 1usize..=8usize,
    ) {
        let mut store = QuotaLedgerStore::new();
        let mut world = WorldAgents::new(world_name.clone(), ConcurrencyCaps::none());
        let mut keys = Vec::new();

        for i in 0..n_agents {
            let key = [(i as u8) + 20; 32];
            keys.push(key);
            let grant = make_grant(
                key,
                &world_name,
                BTreeSet::from([world_name.clone()]),
                &role,
                "owner",
            );
            let bridge = make_bridge().map_err(TestCaseError::fail)?;
            prop_assert_eq!(
                world.join(grant, bridge, host_key(5), &mut store, BASE_NOW + i as u64),
                Ok(())
            );
            let outcome = world
                .act(&key, "world.join", &json!({ "capability": "cap" }), BASE_NOW + i as u64)
                .map_err(|err| TestCaseError::fail(format!("act failed: {err}")))?;
            prop_assert!(matches!(outcome, PolicyOutcome::Executed(_)));
        }

        let events_before = world.events().len();
        world.observe_frame(&json!({ "kind": "tick", "seq": 1 }));
        prop_assert_eq!(world.events().len(), events_before);
        prop_assert_eq!(world.holding(&role), n_agents as u64);

        let review = world.review(recent);
        prop_assert_eq!(review.world.as_str(), world.world());
        prop_assert_eq!(review.agents.len(), n_agents);
        for key in &keys {
            prop_assert!(review.agent(key).is_some());
        }
    }
}
