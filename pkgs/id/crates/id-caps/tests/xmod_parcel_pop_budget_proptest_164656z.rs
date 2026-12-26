//! Cross-module property tests for `parcel` x `population_budget`.
//!
//! Run telemetry: model=Gemini, utc=2026-12-25T16:46:56Z,
//! chicago=2026-12-25T10:46:56-06:00,
//! seed=Gemini|2026-12-25T16:46:56Z|2026-12-25T10:46:56-06:00.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use id_caps::parcel::{
    ActorGrant, ParcelError, ParcelMap, ParcelPolicy, ParcelRecord, WORLD_DOMAIN, WorldLayer,
    account_key_valid, control_purpose, domain_ref, effective_at, parcel_id_valid, room_id_valid,
};
use id_caps::population_budget::{
    Charge, EventBudget, EventMeter, MAX_WINDOW_SECS, PopulationPolicy, PopulationRefusal,
    StandingPopulation,
};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn hex_key(byte: u8) -> String {
    format!("{byte:02x}").repeat(32)
}

fn str_set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

proptest! {
    #[test]
    fn prop_nested_parcel_attenuation_never_widens_and_bans_dominate(
        actor_byte in 1u8..=240,
        ban_world in any::<bool>(),
        ban_inner in any::<bool>(),
        exp1 in 100u64..10_000,
        exp2 in 100u64..10_000,
        now_ms in 0u64..12_000,
    ) {
        let key = hex_key(actor_byte);
        prop_assert!(account_key_valid(&key));
        prop_assert!(parcel_id_valid("outer_district"));
        prop_assert!(room_id_valid("room.1"));
        prop_assert_eq!(domain_ref("outer_district"), "parcel:outer_district");
        prop_assert_eq!(
            control_purpose("world-1", "outer_district"),
            "parcel:world-1:outer_district"
        );

        let outer = ParcelRecord {
            id: "outer_district".to_owned(),
            parent: None,
            rooms: str_set(&["room.1", "room.2"]),
            policy: ParcelPolicy {
                scopes: Some(WorldScopes::all_recognized()),
                script_caps: Some(str_set(&["kv.get", "time.now"])),
                asset_classes: Some(str_set(&["mesh", "audio"])),
                banned: BTreeSet::new(),
            },
        };

        let mut inner_banned = BTreeSet::new();
        if ban_inner {
            inner_banned.insert(key.clone());
        }
        // Inner attempts to widen script_caps with "http.fetch" and asset_classes with "script".
        let inner = ParcelRecord {
            id: "inner_booth".to_owned(),
            parent: Some("outer_district".to_owned()),
            rooms: str_set(&["room.1"]),
            policy: ParcelPolicy {
                scopes: Some(WorldScopes::all_recognized()),
                script_caps: Some(str_set(&["kv.get", "http.fetch"])),
                asset_classes: Some(str_set(&["mesh", "script"])),
                banned: inner_banned,
            },
        };

        let map = ParcelMap::new(vec![outer, inner]).unwrap();
        prop_assert_eq!(map.len(), 2);
        prop_assert!(!map.is_empty());

        let chain_r1: Vec<&str> = map.chain("room.1").into_iter().map(|p| p.id.as_str()).collect();
        prop_assert_eq!(chain_r1, vec!["outer_district", "inner_booth"]);
        let chain_r2: Vec<&str> = map.chain("room.2").into_iter().map(|p| p.id.as_str()).collect();
        prop_assert_eq!(chain_r2, vec!["outer_district"]);
        prop_assert!(map.chain("unparcelled").is_empty());

        let mut world_banned = BTreeSet::new();
        if ban_world {
            world_banned.insert(key.clone());
        }
        let world = WorldLayer {
            scopes: WorldScopes::all_recognized(),
            script_caps: str_set(&["kv.get", "time.now", "chat.say"]),
            banned: world_banned,
        };
        let actor = ActorGrant {
            key: key.clone(),
            scopes: WorldScopes::all_recognized(),
            expiries_ms: vec![exp1, exp2],
        };

        let eff = effective_at(&map, "room.1", &world, &actor);
        // Inner widening is voided and recorded.
        prop_assert!(!eff.script_caps.contains("http.fetch"));
        prop_assert!(eff.script_caps.contains("kv.get"));
        prop_assert_eq!(&eff.asset_classes, & Some(str_set(&["mesh"])));
        prop_assert!(!eff.void.is_empty());
        prop_assert_eq!(eff.expires_at_ms, Some(exp1.min(exp2)));

        // Outermost ban dominates.
        if ban_world {
            prop_assert_eq!(eff.banned_by.as_deref(), Some(WORLD_DOMAIN));
            prop_assert_eq!(eff.scopes, WorldScopes::EMPTY);
            prop_assert!(!eff.allows(WorldScopes::EMPTY, now_ms));
        } else if ban_inner {
            prop_assert_eq!(eff.banned_by.as_deref(), Some("parcel:inner_booth"));
            prop_assert_eq!(eff.scopes, WorldScopes::EMPTY);
            prop_assert!(!eff.allows(WorldScopes::EMPTY, now_ms));
        } else {
            prop_assert_eq!(&eff.banned_by, &None);
            prop_assert_eq!(eff.allows(WorldScopes::EMPTY, now_ms), now_ms < exp1.min(exp2));
        }
    }

    #[test]
    fn prop_parcel_map_rejects_sibling_overlap_and_outside_parent(
        shared_room in "[a-z]{3,6}",
    ) {
        let a = ParcelRecord {
            id: "alpha".to_owned(),
            parent: None,
            rooms: str_set(&[shared_room.as_str()]),
            policy: ParcelPolicy::default(),
        };
        let b = ParcelRecord {
            id: "beta".to_owned(),
            parent: None,
            rooms: str_set(&[shared_room.as_str()]),
            policy: ParcelPolicy::default(),
        };
        prop_assert!(matches!(
            ParcelMap::new(vec![a.clone(), b]),
            Err(ParcelError::Overlap { .. })
        ), "expected Overlap");

        let child_outside = ParcelRecord {
            id: "child".to_owned(),
            parent: Some("alpha".to_owned()),
            rooms: str_set(&["other_room"]),
            policy: ParcelPolicy::default(),
        };
        prop_assert!(matches!(
            ParcelMap::new(vec![a, child_outside]),
            Err(ParcelError::OutsideParent { .. })
        ), "expected OutsideParent");
    }

    #[test]
    fn prop_standing_population_cap_and_event_meter_window_invariants(
        cap in 0u32..8,
        member_count in 1usize..12,
        event_limit in 1u32..10,
        window_secs in 1u64..=3600,
        base_now in 0u64..1_000_000,
    ) {
        prop_assert!(window_secs <= MAX_WINDOW_SECS);

        let mut policy = PopulationPolicy::default();
        prop_assert!(policy.is_unlimited());
        policy.population_caps.insert("agent".to_owned(), cap);
        policy.event_budgets.insert(
            "agent".to_owned(),
            EventBudget {
                events: event_limit,
                window_secs,
            },
        );
        prop_assert!(!policy.is_unlimited());

        let mut pop = StandingPopulation::new();
        let mut admitted = Vec::new();
        for idx in 0..member_count {
            let member = format!("key-{idx}");
            let res = pop.admit(&policy, "agent", &member);
            if admitted.len() < cap as usize {
                prop_assert!(res.is_ok());
                // Re-admitting an already standing member is idempotent.
                prop_assert!(pop.admit(&policy, "agent", &member).is_ok());
                admitted.push(member);
            } else {
                prop_assert_eq!(
                    res,
                    Err(PopulationRefusal::CapReached {
                        role: "agent".to_owned(),
                        cap,
                    })
                );
            }
        }
        prop_assert_eq!(pop.count("agent"), admitted.len());
        prop_assert_eq!(pop.total_members(), admitted.len());
        prop_assert_eq!(
            pop.remaining_capacity(&policy, "agent"),
            Some((cap as usize).saturating_sub(admitted.len()))
        );

        // Lowering cap reports over_cap without evicting existing members.
        if admitted.len() > 1 {
            let mut tighter = policy.clone();
            tighter.population_caps.insert("agent".to_owned(), 1);
            let over = pop.over_cap(&tighter);
            prop_assert_eq!(over, vec![("agent".to_owned(), admitted.len(), 1)]);
        }

        // EventMeter charges up to event_limit in aligned window, then exhausts, then resets next window.
        let mut meter = EventMeter::new();
        let aligned_start = base_now - base_now % window_secs;
        for step in 0..event_limit {
            let c = meter.charge(&policy, "agent", aligned_start);
            prop_assert!(c.is_allowed());
            prop_assert_eq!(
                c,
                Charge::Charged {
                    remaining: event_limit - step - 1
                }
            );
        }
        prop_assert_eq!(meter.remaining(&policy, "agent", aligned_start), Some(0));

        let exhausted = meter.charge(&policy, "agent", aligned_start);
        prop_assert!(exhausted.is_exhausted());
        prop_assert_eq!(meter.exhausted(&policy, aligned_start).len(), 1);

        // Unconfigured role is always Unlimited.
        prop_assert_eq!(
            meter.charge(&policy, "guest", aligned_start),
            Charge::Unlimited
        );

        // Next window resets allowance and prune_expired evicts stale windows.
        let next_window = aligned_start.saturating_add(window_secs);
        prop_assert_eq!(meter.remaining(&policy, "agent", next_window), Some(event_limit));
        let pruned = meter.prune_expired(&policy, next_window);
        prop_assert_eq!(pruned, 1);
        prop_assert_eq!(meter.tracked_roles(), 0);

        // Releasing all standing members empties the role map.
        for member in admitted {
            prop_assert!(pop.release("agent", &member));
            prop_assert!(!pop.contains("agent", &member));
        }
        prop_assert_eq!(pop.role_count(), 0);
        let _unused: BTreeMap<String, u32> = BTreeMap::new();
    }
}
