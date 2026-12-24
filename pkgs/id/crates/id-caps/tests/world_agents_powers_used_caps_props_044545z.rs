#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::agent_quota_ledger::QuotaLedgerStore;
use id_caps::mcp_bridge::{BridgeSession, v1_tool_definitions};
use id_caps::mcp_policy::{CapabilityCeiling, Quota, RoleGrant};
use id_caps::role_config::QuotaClass;
use id_caps::used_caps::{UsedCaps, UsedCapsError};
use id_caps::world_agents::{
    ConcurrencyCaps, EVENT_AGENT_JOIN, EVENT_AGENT_JOIN_REFUSED, EVENT_AGENT_LEAVE, JoinRefusal,
    WorldAgents,
};
use id_caps::world_powers::{MUTED_TAG, WorldPowers, power_to_change_tag};
use proptest::prelude::*;

fn make_grant(agent: [u8; 32], world: &str, role: &str) -> RoleGrant {
    RoleGrant {
        agent_key: agent,
        agent_label: format!("{role}-{}", agent[0]),
        owner: "owner-1".to_owned(),
        world: world.to_owned(),
        capability_ref: format!("cap-ref-{}", agent[0]),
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

fn start_bridge() -> BridgeSession {
    BridgeSession::start(&v1_tool_definitions()).unwrap()
}

proptest! {
    #[test]
    fn world_powers_bitmask_lattice_and_names_roundtrip(
        raw_a in any::<u16>(),
        raw_b in any::<u16>(),
        tag in "[a-z0-9_-]{1,12}",
    ) {
        let all_bits = WorldPowers::all_recognized().bits();
        let parsed_a = WorldPowers::from_bits(raw_a);
        if raw_a & !all_bits != 0 {
            prop_assert!(parsed_a.is_none());
        } else {
            let pa = parsed_a.unwrap();
            prop_assert_eq!(pa.bits(), raw_a);
            prop_assert_eq!(pa.is_empty(), raw_a == 0);

            // Round-trip through names() and from_names().
            let names: Vec<&str> = pa.names().collect();
            prop_assert_eq!(WorldPowers::from_names(names), Some(pa));

            let pb = WorldPowers::from_bits(raw_b & all_bits).unwrap();
            // Lattice laws: commutativity, idempotence, absorption, containment.
            prop_assert_eq!(pa.union(pb), pb.union(pa));
            prop_assert_eq!(pa.intersect(pb), pb.intersect(pa));
            prop_assert_eq!(pa.union(pa), pa);
            prop_assert_eq!(pa.intersect(pa), pa);
            prop_assert_eq!(pa.union(pa.intersect(pb)), pa);
            prop_assert!(pa.union(pb).contains(pa));
            prop_assert!(pa.contains(pa.intersect(pb)));
        }

        // Tag-change authority rule.
        if tag == MUTED_TAG {
            prop_assert_eq!(power_to_change_tag(&tag), WorldPowers::MUTE);
        } else {
            prop_assert_eq!(power_to_change_tag(&tag), WorldPowers::TAG);
        }
    }

    #[test]
    fn world_agents_join_cap_isolation_and_leave_slot_recovery(
        cap in 1_u32..=4,
        base_time in 100_u64..10_000,
    ) {
        let caps = ConcurrencyCaps::none().with("builder", cap);
        let mut world = WorldAgents::new("world-alpha", caps);
        let mut store = QuotaLedgerStore::new();

        // Wrong world is always refused and logged.
        let wrong = world.join(
            make_grant([200; 32], "world-beta", "builder"),
            start_bridge(),
            SigningKey::from_bytes(&[9; 32]),
            &mut store,
            base_time,
        );
        prop_assert!(matches!(wrong, Err(JoinRefusal::WrongWorld { .. })), "expected Err");
        prop_assert_eq!(world.events().last().unwrap().kind.as_str(), EVENT_AGENT_JOIN_REFUSED);

        // Fill up to cap distinct agents.
        for i in 0..cap {
            let agent = [(i + 1) as u8; 32];
            world
                .join(
                    make_grant(agent, "world-alpha", "builder"),
                    start_bridge(),
                    SigningKey::from_bytes(&[7; 32]),
                    &mut store,
                    base_time + u64::from(i) + 1,
                )
                .unwrap();
        }
        prop_assert_eq!(world.holding("builder"), u64::from(cap));
        prop_assert_eq!(world.presence().len(), cap as usize);
        prop_assert_eq!(world.events().last().unwrap().kind.as_str(), EVENT_AGENT_JOIN);

        // Duplicate join by first agent is refused as AlreadyPresent.
        let dup = world.join(
            make_grant([1; 32], "world-alpha", "builder"),
            start_bridge(),
            SigningKey::from_bytes(&[7; 32]),
            &mut store,
            base_time + 50,
        );
        prop_assert_eq!(dup, Err(JoinRefusal::AlreadyPresent));

        // Additional distinct agent beyond cap is refused as RoleAtCap.
        let extra = [(cap + 10) as u8; 32];
        let over = world.join(
            make_grant(extra, "world-alpha", "builder"),
            start_bridge(),
            SigningKey::from_bytes(&[7; 32]),
            &mut store,
            base_time + 51,
        );
        prop_assert_eq!(
            over,
            Err(JoinRefusal::RoleAtCap {
                role: "builder".to_owned(),
                cap,
            })
        );

        // Leaving frees a slot and lets the extra agent join.
        world.leave(&[1; 32], &mut store, base_time + 52).unwrap();
        prop_assert_eq!(world.events().last().unwrap().kind.as_str(), EVENT_AGENT_LEAVE);
        prop_assert_eq!(world.holding("builder"), u64::from(cap - 1));

        world
            .join(
                make_grant(extra, "world-alpha", "builder"),
                start_bridge(),
                SigningKey::from_bytes(&[7; 32]),
                &mut store,
                base_time + 53,
            )
            .unwrap();
        prop_assert_eq!(world.holding("builder"), u64::from(cap));
    }

    #[test]
    fn used_caps_record_roundtrip_sealed_certification_and_pairing(
        // UsedCaps::new validates used names against the catalog at
        // construction, so draw from real catalog names.
        used_items in prop::collection::btree_set(
            prop::sample::select(vec![
                "time.now", "chat.say", "records.read", "http.fetch", "world.join", "storage.kv",
            ])
            .prop_map(|s| s.to_owned()),
            0..6,
        ),
        declared_items in prop::collection::btree_set("[a-z]{3,8}\\.[a-z]{3,8}", 0..6),
        partial in any::<bool>(),
        subject in "[a-z0-9_-]{3,12}",
    ) {
        // Analyzer-sealed invariant (#25003): public constructor forbids certified = true.
        let sealed = UsedCaps::new(
            used_items.clone(),
            true,
            BTreeSet::from(["main.init".to_owned()]),
            false,
            BTreeSet::new(),
        );
        prop_assert!(matches!(sealed, Err(UsedCapsError::InvalidRecord(_))));

        // Uncertified record constructs cleanly, round-trips via JSON record, and fails closed on purity.
        let caps = UsedCaps::new(
            used_items.clone(),
            false,
            BTreeSet::from(["main.init".to_owned()]),
            partial,
            BTreeSet::new(),
        )
        .unwrap();
        prop_assert!(!caps.certified());
        prop_assert!(!caps.is_certified_pure());

        let encoded = caps.to_record_string(&subject);
        let (decoded_subject, decoded) = UsedCaps::parse_record(&encoded).unwrap();
        prop_assert_eq!(decoded_subject, subject);
        prop_assert_eq!(decoded.used(), caps.used());
        prop_assert_eq!(decoded.certified(), false);
        prop_assert_eq!(decoded.partial(), partial);

        let partition = decoded.partition_by_purity();
        prop_assert!(!partition.certified_pure);

        // Pairing reports under_declared = used - declared and suppresses over_declared when uncertified.
        let pairing = decoded.pair_with_declared(&declared_items);
        let expected_under: BTreeSet<String> = used_items.difference(&declared_items).cloned().collect();
        prop_assert_eq!(pairing.under_declared, expected_under);
        prop_assert!(pairing.over_declared.is_none());
        prop_assert_eq!(pairing.partial, partial);
    }
}
