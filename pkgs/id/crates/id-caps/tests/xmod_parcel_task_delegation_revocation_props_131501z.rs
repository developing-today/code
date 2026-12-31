//! Cross-module property-based tests for `parcel`, `task_delegation`,
//! and `revocation_freshness` (`Refs #20785`, `Refs #4403`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_caps::parcel::{
    ActorGrant, ParcelMap, ParcelPolicy, ParcelRecord, WorldLayer, account_key_valid,
    control_purpose, domain_ref, effective_at, parcel_id_valid, room_id_valid,
};
use id_caps::revocation_freshness::{
    FreshnessContract, NamespaceContracts, PolicyPosition, decide,
};
use id_caps::task_delegation::{Assignee, DELEGATION_STATES, TaskDelegation, delegation_board};
use id_caps::world_scopes::WorldScopes;
use id_core::freshness::Frontier;
use proptest::prelude::*;

fn valid_hex_key(byte: u8) -> String {
    format!("{:02x}", byte).repeat(32)
}

proptest! {
    #[test]
    fn prop_parcel_effective_narrows_and_records_void_widening(
        actor_byte in 1_u8..=254_u8,
        banned_in_parcel in any::<bool>(),
        expiry_ms in 1_000_u64..100_000_u64,
        check_delta in 0_u64..500_u64,
    ) {
        let actor_key = valid_hex_key(actor_byte);
        let mut banned = BTreeSet::new();
        if banned_in_parcel {
            banned.insert(actor_key.clone());
        }

        // Parcel attempts to widen scopes beyond WorldLayer (adding BUILDER) and caps beyond WorldLayer.
        let parcel = ParcelRecord {
            id: "town-square".to_owned(),
            parent: None,
            rooms: BTreeSet::from(["room-1".to_owned()]),
            policy: ParcelPolicy {
                scopes: Some(WorldScopes::JOIN.union(WorldScopes::BUILDER)),
                script_caps: Some(BTreeSet::from([
                    "world.info".to_owned(),
                    "chat.say".to_owned(),
                ])),
                asset_classes: None,
                banned,
            },
        };
        let map = ParcelMap::new(vec![parcel]).expect("valid parcel map");

        let world = WorldLayer {
            scopes: WorldScopes::JOIN,
            script_caps: BTreeSet::from(["world.info".to_owned()]),
            banned: BTreeSet::new(),
        };
        let actor = ActorGrant {
            key: actor_key,
            scopes: WorldScopes::JOIN.union(WorldScopes::BUILDER),
            expiries_ms: vec![expiry_ms],
        };

        let eff = effective_at(&map, "room-1", &world, &actor);
        // Effective scopes and caps must never exceed the WorldLayer ceiling.
        prop_assert!(world.scopes.contains(eff.scopes));
        prop_assert!(eff.script_caps.is_subset(&world.script_caps));
        // Attempted widening must be recorded in `void`.
        prop_assert!(!eff.void.is_empty());

        let before_expiry = expiry_ms - 1;
        let at_or_after = expiry_ms.saturating_add(check_delta);
        if banned_in_parcel {
            prop_assert!(!eff.allows(WorldScopes::JOIN, before_expiry));
        } else {
            prop_assert!(eff.allows(WorldScopes::JOIN, before_expiry));
            prop_assert!(!eff.allows(WorldScopes::JOIN, at_or_after));
        }
    }

    #[test]
    fn prop_parcel_validators_and_duplicate_room_rejected(
        id in "[a-z][a-z0-9-]{1,16}",
        room in "[a-z][a-z0-9-]{1,16}",
        key_byte in 0_u8..=255_u8,
    ) {
        prop_assert!(parcel_id_valid(&id));
        prop_assert!(room_id_valid(&room));
        let key = valid_hex_key(key_byte);
        prop_assert!(account_key_valid(&key));
        prop_assert_eq!(domain_ref(&id), format!("parcel:{id}"));
        prop_assert!(control_purpose("world-1", &id).contains(&id));

        // Two distinct parcels claiming the same room must fail ParcelMap::new.
        let p1 = ParcelRecord {
            id: format!("{id}-a"),
            parent: None,
            rooms: BTreeSet::from([room.clone()]),
            policy: ParcelPolicy::default(),
        };
        let p2 = ParcelRecord {
            id: format!("{id}-b"),
            parent: None,
            rooms: BTreeSet::from([room]),
            policy: ParcelPolicy::default(),
        };
        prop_assert!(ParcelMap::new(vec![p1, p2]).is_err());
    }

    #[test]
    fn prop_revocation_freshness_max_age_stricter_and_clock_skew_fail_closed(
        max_a in 1_u64..10_000_u64,
        max_b in 1_u64..10_000_u64,
        confirmed_at in 1_000_000_u64..2_000_000_u64,
        age in 0_u64..20_000_u64,
    ) {
        let ca = FreshnessContract::max_age(max_a);
        let cb = FreshnessContract::max_age(max_b);
        let strict_ab = ca.stricter_of(&cb).expect("compatible max_age contracts");
        let strict_ba = cb.stricter_of(&ca).expect("stricter_of is symmetric");
        prop_assert_eq!(&strict_ab, &strict_ba);

        let min_max = max_a.min(max_b);
        let now = confirmed_at.saturating_add(age);
        let pos = PolicyPosition::confirmed(Frontier::default(), confirmed_at);
        let decision = decide("ns-test", &strict_ab, &pos, now);
        if age <= min_max {
            prop_assert!(decision.is_served());
            let rp = decision.position().expect("served has ReadPosition");
            prop_assert_eq!(rp.age_secs, Some(age));
            prop_assert!(!rp.describe().is_empty());
        } else {
            prop_assert!(decision.is_refused());
        }

        // Unconfirmed position under max_age contract must be refused.
        let unconf = PolicyPosition::unconfirmed(Frontier::default());
        prop_assert!(decide("ns-test", &strict_ab, &unconf, now).is_refused());

        // Clock skew (confirmed_at > now) must fail closed under max_age contract.
        let skewed = decide("ns-test", &strict_ab, &pos, confirmed_at - 1);
        prop_assert!(skewed.is_refused());
    }

    #[test]
    fn prop_namespace_contracts_override_default_and_undeclare_restores(
        ns in "[a-z][a-z0-9-]{2,12}",
        max_age in 10_u64..1_000_u64,
        confirmed_at in 1_000_000_u64..2_000_000_u64,
    ) {
        let mut nc = NamespaceContracts::with_default(FreshnessContract::serve_and_name());
        prop_assert_eq!(nc.declared_count(), 0);
        prop_assert!(!nc.is_declared(&ns));

        // Stale read is served under default serve-and-name.
        let stale_now = confirmed_at + max_age + 5;
        let pos = PolicyPosition::confirmed(Frontier::default(), confirmed_at);
        prop_assert!(nc.decide(&ns, &pos, stale_now).is_served());

        // Declaring a strict max_age overrides default and refuses stale read.
        nc.declare(ns.clone(), FreshnessContract::max_age(max_age));
        prop_assert!(nc.is_declared(&ns));
        prop_assert_eq!(nc.declared_count(), 1);
        prop_assert!(nc.decide(&ns, &pos, stale_now).is_refused());

        // Undeclaring restores serve-and-name default.
        prop_assert!(nc.undeclare(&ns).is_some());
        prop_assert!(!nc.is_declared(&ns));
        prop_assert!(nc.decide(&ns, &pos, stale_now).is_served());
    }

    #[test]
    fn prop_xmod_parcel_task_delegation_board_and_freshness_gate(
        parcel_id in "[a-z][a-z0-9-]{2,10}",
        role_name in "[a-z][a-z0-9-]{2,10}",
        max_age in 5_u64..500_u64,
        confirmed_at in 1_000_000_u64..2_000_000_u64,
    ) {
        let board = delegation_board(&parcel_id);
        prop_assert_eq!(board.name.as_str(), parcel_id.as_str());
        prop_assert_eq!(board.states.len(), DELEGATION_STATES.len());

        let assignee = Assignee::role(&role_name);
        prop_assert_eq!(assignee.acting_role(), role_name.as_str());

        let td = TaskDelegation::new("world-xmod");
        prop_assert!(td.events().is_empty());
        prop_assert!(td.assignment(&parcel_id, 1).is_none());

        // Gate reads on the parcel's domain_ref namespace with NamespaceContracts.
        let ns = domain_ref(&parcel_id);
        let mut contracts = NamespaceContracts::new();
        contracts.declare(ns.clone(), FreshnessContract::max_age(max_age));

        let pos = PolicyPosition::confirmed(Frontier::default(), confirmed_at);
        prop_assert!(contracts.decide(&ns, &pos, confirmed_at + max_age).is_served());
        prop_assert!(contracts.decide(&ns, &pos, confirmed_at + max_age + 1).is_refused());
    }
}
