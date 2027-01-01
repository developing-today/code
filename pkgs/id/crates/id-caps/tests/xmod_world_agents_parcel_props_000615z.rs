//! Additive cross-module property tests for `id_caps::world_agents` and
//! `id_caps::parcel` (Run 159, 000615z; Refs #20785, #4403, #25105).

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::agent_quota_ledger::QuotaLedgerStore;
use id_caps::mcp_bridge::{BridgeSession, v1_tool_definitions};
use id_caps::mcp_policy::{CapabilityCeiling, Quota, RoleGrant};
use id_caps::parcel::{
    ActorGrant, MAX_PARCEL_ID_BYTES, MAX_ROOM_ID_BYTES, ParcelError, ParcelMap, ParcelPolicy,
    ParcelRecord, WORLD_DOMAIN, WorldLayer, account_key_valid, control_purpose, domain_ref,
    effective_at, parcel_id_valid, room_id_valid,
};
use id_caps::role_config::QuotaClass;
use id_caps::world_agents::{
    AgentPresence, ConcurrencyCaps, EVENT_AGENT_JOIN, EVENT_AGENT_JOIN_REFUSED, EVENT_AGENT_LEAVE,
    JoinRefusal, NotPresent, PresenceEvent, WorldAgents,
};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn host_key() -> SigningKey {
    SigningKey::from_bytes(&[9; 32])
}

fn make_grant(agent: [u8; 32], world: &str, ceiling_world: &str, role: &str) -> RoleGrant {
    RoleGrant {
        agent_key: agent,
        agent_label: format!("agent-{}", agent[0]),
        owner: "owner-1".to_owned(),
        world: world.to_owned(),
        capability_ref: format!("ref-{}", agent[0]),
        ceiling: CapabilityCeiling {
            tools: BTreeSet::from(["world.join".to_owned(), "screen.read".to_owned()]),
            worlds: BTreeSet::from([ceiling_world.to_owned()]),
            object_classes: BTreeSet::new(),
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

fn arb_scopes() -> impl Strategy<Value = WorldScopes> {
    any::<u8>().prop_map(|raw| {
        WorldScopes::from_bits(raw & WorldScopes::all_recognized().bits())
            .unwrap_or(WorldScopes::EMPTY)
    })
}

fn arb_hex_key() -> impl Strategy<Value = String> {
    prop::collection::vec(prop_oneof![Just('a'), Just('b'), Just('0'), Just('9')], 64)
        .prop_map(|chars| chars.into_iter().collect())
}

fn arb_cap_subset() -> impl Strategy<Value = BTreeSet<String>> {
    prop::collection::btree_set(
        prop_oneof![
            Just("chat.send".to_owned()),
            Just("kv.get".to_owned()),
            Just("kv.put".to_owned()),
            Just("http.fetch".to_owned()),
        ],
        0..=4,
    )
}

fn make_parcel(
    id: &str,
    parent: Option<&str>,
    rooms: &[&str],
    policy: ParcelPolicy,
) -> ParcelRecord {
    ParcelRecord {
        id: id.to_owned(),
        parent: parent.map(str::to_owned),
        rooms: rooms.iter().map(|r| (*r).to_owned()).collect(),
        policy,
    }
}

proptest! {
    #[test]
    fn world_agents_join_refusal_precedence_and_event_log_monotonicity(
        seed in any::<u8>(),
        now in 1_000u64..=100_000,
    ) {
        let agent = [seed; 32];
        let mut store = QuotaLedgerStore::new();
        let mut world = WorldAgents::new("world-alpha", ConcurrencyCaps::none());
        let Ok(b1) = BridgeSession::start(&v1_tool_definitions()) else {
            return Err(TestCaseError::fail("BridgeSession::start must succeed"));
        };
        let Ok(b2) = BridgeSession::start(&v1_tool_definitions()) else {
            return Err(TestCaseError::fail("BridgeSession::start must succeed"));
        };
        let Ok(b3) = BridgeSession::start(&v1_tool_definitions()) else {
            return Err(TestCaseError::fail("BridgeSession::start must succeed"));
        };
        let Ok(b4) = BridgeSession::start(&v1_tool_definitions()) else {
            return Err(TestCaseError::fail("BridgeSession::start must succeed"));
        };

        // 1. WrongWorld refusal.
        let wrong_world = make_grant(agent, "other-world", "other-world", "scout");
        prop_assert_eq!(
            world.join(wrong_world, b1, host_key(), &mut store, now),
            Err(JoinRefusal::WrongWorld {
                granted: "other-world".to_owned(),
            })
        );

        // 2. OutsideCeiling refusal.
        let outside = make_grant(agent, "world-alpha", "other-world", "scout");
        prop_assert_eq!(
            world.join(outside, b2, host_key(), &mut store, now + 1),
            Err(JoinRefusal::OutsideCeiling)
        );

        // 3. Valid join succeeds.
        let valid = make_grant(agent, "world-alpha", "world-alpha", "scout");
        prop_assert_eq!(
            world.join(valid.clone(), b3, host_key(), &mut store, now + 2),
            Ok(())
        );
        prop_assert_eq!(world.holding("scout"), 1);
        prop_assert_eq!(world.presence().len(), 1);

        // 4. Duplicate join refuses with AlreadyPresent.
        prop_assert_eq!(
            world.join(valid, b4, host_key(), &mut store, now + 3),
            Err(JoinRefusal::AlreadyPresent)
        );

        // Event log has monotonic 0-based seq numbers and exact kinds.
        let events = world.events();
        prop_assert_eq!(events.len(), 4);
        prop_assert_eq!(events[0].kind.as_str(), EVENT_AGENT_JOIN_REFUSED);
        prop_assert_eq!(events[1].kind.as_str(), EVENT_AGENT_JOIN_REFUSED);
        prop_assert_eq!(events[2].kind.as_str(), EVENT_AGENT_JOIN);
        prop_assert_eq!(events[3].kind.as_str(), EVENT_AGENT_JOIN_REFUSED);
        for (idx, ev) in events.iter().enumerate() {
            let Ok(expected_seq) = u64::try_from(idx) else {
                return Err(TestCaseError::fail("idx fits in u64"));
            };
            prop_assert_eq!(ev.seq, expected_seq);
        }
    }

    #[test]
    fn world_agents_concurrency_cap_enforced_and_freed_on_leave(
        cap in 0u32..=3,
        base_seed in 1u8..=200,
    ) {
        let mut store = QuotaLedgerStore::new();
        let caps = ConcurrencyCaps::none().with("worker", cap);
        let mut world = WorldAgents::new("world-cap", caps);

        for offset in 0..cap {
            let Ok(off_u8) = u8::try_from(offset) else {
                return Err(TestCaseError::fail("offset fits in u8"));
            };
            let agent = [base_seed.wrapping_add(off_u8); 32];
            let Ok(bridge) = BridgeSession::start(&v1_tool_definitions()) else {
                return Err(TestCaseError::fail("BridgeSession::start must succeed"));
            };
            let g = make_grant(agent, "world-cap", "world-cap", "worker");
            prop_assert_eq!(world.join(g, bridge, host_key(), &mut store, 100), Ok(()));
        }
        prop_assert_eq!(world.holding("worker"), u64::from(cap));

        // Next agent past the cap must be refused with RoleAtCap.
        let overflow_agent = [base_seed.wrapping_add(10); 32];
        let Ok(b_over) = BridgeSession::start(&v1_tool_definitions()) else {
            return Err(TestCaseError::fail("BridgeSession::start must succeed"));
        };
        let g_over = make_grant(overflow_agent, "world-cap", "world-cap", "worker");
        prop_assert_eq!(
            world.join(g_over.clone(), b_over, host_key(), &mut store, 101),
            Err(JoinRefusal::RoleAtCap {
                role: "worker".to_owned(),
                cap,
            })
        );

        // If cap > 0, leaving frees a slot so the previously refused agent can join.
        if cap > 0 {
            let first_agent = [base_seed; 32];
            prop_assert!(world.leave(&first_agent, &mut store, 102).is_ok());
            prop_assert_eq!(
                world.events().last().map(|e| e.kind.as_str()),
                Some(EVENT_AGENT_LEAVE)
            );
            let Ok(b_retry) = BridgeSession::start(&v1_tool_definitions()) else {
                return Err(TestCaseError::fail("BridgeSession::start must succeed"));
            };
            prop_assert_eq!(world.join(g_over, b_retry, host_key(), &mut store, 103), Ok(()));
            prop_assert_eq!(world.holding("worker"), u64::from(cap));
        }
    }

    #[test]
    fn world_agents_ledger_checked_out_refuses_and_not_present_errors(
        seed in any::<u8>(),
    ) {
        let agent = [seed; 32];
        let mut store = QuotaLedgerStore::new();
        let mut world = WorldAgents::new("world-lock", ConcurrencyCaps::none());
        let g = make_grant(agent, "world-lock", "world-lock", "scout");

        // Pre-checkout the agent's ledger in store.
        prop_assert!(store.open(agent, "world-lock", "scout", g.quota_class, 10).is_ok());
        let Ok(bridge) = BridgeSession::start(&v1_tool_definitions()) else {
            return Err(TestCaseError::fail("BridgeSession::start must succeed"));
        };
        prop_assert_eq!(
            world.join(g, bridge, host_key(), &mut store, 11),
            Err(JoinRefusal::LedgerCheckedOut)
        );

        // Absent agent calls return NotPresent / None.
        prop_assert!(world.session(&agent).is_none());
        prop_assert!(world.spend(&agent, 12).is_none());
        prop_assert_eq!(
            world.act(&agent, "screen.read", &serde_json::json!({}), 12),
            Err(NotPresent { agent_key: agent })
        );
        prop_assert_eq!(
            world.leave(&agent, &mut store, 12),
            Err(NotPresent { agent_key: agent })
        );
    }

    #[test]
    fn world_agents_serde_roundtrip_and_deny_unknown_fields(
        seed in any::<u8>(),
        cap in 0u32..=100,
        seq in 0u64..=1_000,
    ) {
        let caps = ConcurrencyCaps::none().with("editor", cap);
        let Ok(mut caps_val) = serde_json::to_value(&caps) else {
            return Err(TestCaseError::fail("ConcurrencyCaps must serialize"));
        };
        let Ok(caps_rt) = serde_json::from_value::<ConcurrencyCaps>(caps_val.clone()) else {
            return Err(TestCaseError::fail("ConcurrencyCaps must deserialize"));
        };
        prop_assert_eq!(caps_rt, caps);
        if let Some(obj) = caps_val.as_object_mut() {
            obj.insert("extra".to_owned(), serde_json::json!(1));
        }
        prop_assert!(serde_json::from_value::<ConcurrencyCaps>(caps_val).is_err());

        let presence = AgentPresence {
            agent_key: [seed; 32],
            agent_label: "lbl".to_owned(),
            owner: "owner".to_owned(),
            role: "editor".to_owned(),
        };
        let Ok(mut p_val) = serde_json::to_value(&presence) else {
            return Err(TestCaseError::fail("AgentPresence must serialize"));
        };
        let Ok(p_rt) = serde_json::from_value::<AgentPresence>(p_val.clone()) else {
            return Err(TestCaseError::fail("AgentPresence must deserialize"));
        };
        prop_assert_eq!(p_rt, presence);
        if let Some(obj) = p_val.as_object_mut() {
            obj.insert("extra".to_owned(), serde_json::json!(true));
        }
        prop_assert!(serde_json::from_value::<AgentPresence>(p_val).is_err());

        let ev = PresenceEvent {
            seq,
            kind: EVENT_AGENT_JOIN.to_owned(),
            world: "w".to_owned(),
            agent_key: [seed; 32],
            agent_label: "lbl".to_owned(),
            owner: "owner".to_owned(),
            role: "editor".to_owned(),
            refusal: None,
            at: 42,
        };
        let Ok(mut ev_val) = serde_json::to_value(&ev) else {
            return Err(TestCaseError::fail("PresenceEvent must serialize"));
        };
        let Ok(ev_rt) = serde_json::from_value::<PresenceEvent>(ev_val.clone()) else {
            return Err(TestCaseError::fail("PresenceEvent must deserialize"));
        };
        prop_assert_eq!(ev_rt, ev);
        if let Some(obj) = ev_val.as_object_mut() {
            obj.insert("extra".to_owned(), serde_json::json!("x"));
        }
        prop_assert!(serde_json::from_value::<PresenceEvent>(ev_val).is_err());
    }

    #[test]
    fn parcel_id_room_id_and_account_key_validators(
        valid_id in "[A-Za-z0-9._-]{1,64}",
        valid_room in "[A-Za-z0-9._-]{1,128}",
        valid_key in arb_hex_key(),
    ) {
        prop_assert!(parcel_id_valid(&valid_id));
        prop_assert!(!parcel_id_valid(""));
        prop_assert!(!parcel_id_valid(&"a".repeat(MAX_PARCEL_ID_BYTES + 1)));
        prop_assert!(!parcel_id_valid("bad/id"));

        prop_assert!(room_id_valid(&valid_room));
        prop_assert!(!room_id_valid(""));
        prop_assert!(!room_id_valid(&"r".repeat(MAX_ROOM_ID_BYTES + 1)));
        prop_assert!(!room_id_valid("bad room"));

        prop_assert!(account_key_valid(&valid_key));
        prop_assert!(!account_key_valid(&valid_key.to_ascii_uppercase()));
        prop_assert!(!account_key_valid(&valid_key[..63]));

        prop_assert_eq!(control_purpose("w1", &valid_id), format!("parcel:w1:{valid_id}"));
        prop_assert_eq!(domain_ref(&valid_id), format!("parcel:{valid_id}"));
    }

    #[test]
    fn parcel_map_tree_invariants_and_rejection_paths(
        room_a in "[a-z][a-z0-9]{1,8}",
        room_b in "[a-z][a-z0-9]{1,8}",
    ) {
        prop_assume!(room_a != room_b);

        // Duplicate ID rejected.
        let dup = vec![
            make_parcel("p1", None, &[&room_a], ParcelPolicy::default()),
            make_parcel("p1", None, &[&room_b], ParcelPolicy::default()),
        ];
        prop_assert_eq!(ParcelMap::new(dup), Err(ParcelError::DuplicateId("p1".to_owned())));

        // Unknown parent rejected.
        let orphan = vec![make_parcel("p1", Some("ghost"), &[&room_a], ParcelPolicy::default())];
        prop_assert_eq!(
            ParcelMap::new(orphan),
            Err(ParcelError::UnknownParent {
                parcel: "p1".to_owned(),
                parent: "ghost".to_owned(),
            })
        );

        // 2-node parent cycle rejected.
        let cycle = vec![
            make_parcel("a", Some("b"), &[&room_a], ParcelPolicy::default()),
            make_parcel("b", Some("a"), &[&room_a], ParcelPolicy::default()),
        ];
        prop_assert!(matches!(ParcelMap::new(cycle), Err(ParcelError::ParentCycle(_))));

        // Child covering room outside parent rejected.
        let outside = vec![
            make_parcel("outer", None, &[&room_a], ParcelPolicy::default()),
            make_parcel("inner", Some("outer"), &[&room_b], ParcelPolicy::default()),
        ];
        prop_assert_eq!(
            ParcelMap::new(outside),
            Err(ParcelError::OutsideParent {
                parcel: "inner".to_owned(),
                room: room_b.clone(),
            })
        );

        // Sibling overlap on same room rejected.
        let overlap = vec![
            make_parcel("s1", None, &[&room_a], ParcelPolicy::default()),
            make_parcel("s2", None, &[&room_a], ParcelPolicy::default()),
        ];
        prop_assert!(matches!(ParcelMap::new(overlap), Err(ParcelError::Overlap { .. })), "expected Overlap");

        // Empty room extent rejected.
        let empty = vec![make_parcel("empty", None, &[], ParcelPolicy::default())];
        prop_assert_eq!(ParcelMap::new(empty), Err(ParcelError::BadExtentSize("empty".to_owned())));
    }

    #[test]
    fn parcel_effective_attenuation_only_narrows_and_records_void_widenings(
        world_scopes in arb_scopes(),
        outer_scopes in arb_scopes(),
        inner_scopes in arb_scopes(),
        actor_scopes in arb_scopes(),
        world_caps in arb_cap_subset(),
        outer_caps in arb_cap_subset(),
        inner_caps in arb_cap_subset(),
        actor_key in arb_hex_key(),
    ) {
        let outer = make_parcel(
            "outer",
            None,
            &["r1", "r2"],
            ParcelPolicy {
                scopes: Some(outer_scopes),
                script_caps: Some(outer_caps.clone()),
                asset_classes: None,
                banned: BTreeSet::new(),
            },
        );
        let inner = make_parcel(
            "inner",
            Some("outer"),
            &["r2"],
            ParcelPolicy {
                scopes: Some(inner_scopes),
                script_caps: Some(inner_caps.clone()),
                asset_classes: None,
                banned: BTreeSet::new(),
            },
        );
        let Ok(map) = ParcelMap::new(vec![outer, inner]) else {
            return Err(TestCaseError::fail("valid nested parcel map must build"));
        };
        prop_assert_eq!(map.len(), 2);
        prop_assert!(!map.is_empty());

        let world = WorldLayer {
            scopes: world_scopes,
            script_caps: world_caps.clone(),
            banned: BTreeSet::new(),
        };
        let actor = ActorGrant {
            key: actor_key,
            scopes: actor_scopes,
            expiries_ms: Vec::new(),
        };

        let eff = effective_at(&map, "r2", &world, &actor);

        // Effective scopes equal exact intersection of all layers.
        let expected_scopes = world_scopes
            .intersect(outer_scopes)
            .intersect(inner_scopes)
            .intersect(actor_scopes);
        prop_assert_eq!(eff.scopes, expected_scopes);
        prop_assert!(world_scopes.contains(eff.scopes));
        prop_assert!(outer_scopes.contains(eff.scopes));
        prop_assert!(inner_scopes.contains(eff.scopes));
        prop_assert!(actor_scopes.contains(eff.scopes));

        // Effective script_caps equal exact intersection of world, outer, and inner.
        for cap in &eff.script_caps {
            prop_assert!(world_caps.contains(cap));
            prop_assert!(outer_caps.contains(cap));
            prop_assert!(inner_caps.contains(cap));
        }

        // If inner requested any script cap outside (world ∩ outer), void must record inner.
        let outer_eff_caps: BTreeSet<String> = world_caps.intersection(&outer_caps).cloned().collect();
        let inner_extra_caps: BTreeSet<String> = inner_caps.difference(&outer_eff_caps).cloned().collect();
        if !inner_extra_caps.is_empty() {
            let inner_void = eff.void.iter().find(|w| w.domain == domain_ref("inner"));
            prop_assert!(inner_void.is_some());
            if let Some(w) = inner_void {
                prop_assert_eq!(&w.script_caps, &inner_extra_caps);
            }
        }
    }

    #[test]
    fn parcel_bans_dominate_and_expiry_composes_by_minimum(
        actor_key in arb_hex_key(),
        ban_world in any::<bool>(),
        ban_outer in any::<bool>(),
        ban_inner in any::<bool>(),
        expiries in prop::collection::vec(10u64..=10_000, 0..=4),
        now_ms in 0u64..=12_000,
    ) {
        let mut outer_banned = BTreeSet::new();
        if ban_outer {
            outer_banned.insert(actor_key.clone());
        }
        let mut inner_banned = BTreeSet::new();
        if ban_inner {
            inner_banned.insert(actor_key.clone());
        }
        let outer = make_parcel(
            "outer",
            None,
            &["r1"],
            ParcelPolicy {
                banned: outer_banned,
                ..ParcelPolicy::default()
            },
        );
        let inner = make_parcel(
            "inner",
            Some("outer"),
            &["r1"],
            ParcelPolicy {
                banned: inner_banned,
                ..ParcelPolicy::default()
            },
        );
        let Ok(map) = ParcelMap::new(vec![outer, inner]) else {
            return Err(TestCaseError::fail("valid ban parcel map must build"));
        };

        let mut world_banned = BTreeSet::new();
        if ban_world {
            world_banned.insert(actor_key.clone());
        }
        let world = WorldLayer {
            scopes: WorldScopes::all_recognized(),
            script_caps: BTreeSet::new(),
            banned: world_banned,
        };
        let actor = ActorGrant {
            key: actor_key,
            scopes: WorldScopes::GUEST,
            expiries_ms: expiries.clone(),
        };

        let eff = effective_at(&map, "r1", &world, &actor);
        let expected_ban = if ban_world {
            Some(WORLD_DOMAIN.to_owned())
        } else if ban_outer {
            Some(domain_ref("outer"))
        } else if ban_inner {
            Some(domain_ref("inner"))
        } else {
            None
        };
        prop_assert_eq!(&eff.banned_by, &expected_ban);

        let expected_expiry = expiries.into_iter().min();
        prop_assert_eq!(eff.expires_at_ms, expected_expiry);

        if expected_ban.is_some() {
            prop_assert_eq!(eff.scopes, WorldScopes::EMPTY);
            prop_assert!(!eff.allows(WorldScopes::EMPTY, now_ms));
        } else {
            let not_expired = expected_expiry.is_none_or(|at| now_ms < at);
            prop_assert_eq!(eff.allows(WorldScopes::JOIN, now_ms), not_expired);
        }
    }

    #[test]
    fn parcel_invalid_actor_key_fails_closed_and_serde_denies_unknown(
        bad_key in "[A-Z]{64}",
    ) {
        prop_assert!(!account_key_valid(&bad_key));
        let map = ParcelMap::default();
        let world = WorldLayer {
            scopes: WorldScopes::all_recognized(),
            script_caps: BTreeSet::new(),
            banned: BTreeSet::new(),
        };
        let actor = ActorGrant {
            key: bad_key,
            scopes: WorldScopes::GUEST,
            expiries_ms: Vec::new(),
        };
        let eff = effective_at(&map, "any-room", &world, &actor);
        prop_assert_eq!(eff.scopes, WorldScopes::EMPTY);

        let rec = make_parcel("p-json", None, &["r1"], ParcelPolicy::default());
        let Ok(mut val) = serde_json::to_value(&rec) else {
            return Err(TestCaseError::fail("ParcelRecord must serialize"));
        };
        let Ok(rt) = serde_json::from_value::<ParcelRecord>(val.clone()) else {
            return Err(TestCaseError::fail("ParcelRecord must deserialize"));
        };
        prop_assert_eq!(rt, rec);
        if let Some(obj) = val.as_object_mut() {
            obj.insert("rogue".to_owned(), serde_json::json!(1));
        }
        prop_assert!(serde_json::from_value::<ParcelRecord>(val).is_err());
    }
}
