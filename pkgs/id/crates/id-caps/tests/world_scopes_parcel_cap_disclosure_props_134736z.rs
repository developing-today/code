//! Property-based tests for `world_scopes`, `parcel`, and `cap_disclosure`.
//!
//! Producer batch `20261223-134736z` (Refs #4403, Refs #25105).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_caps::cap_disclosure::CapabilityDisclosure;
use id_caps::parcel::{
    ActorGrant, MAX_PARCEL_ID_BYTES, ParcelMap, ParcelPolicy, ParcelRecord, WorldLayer,
    account_key_valid, effective_at, parcel_id_valid,
};
use id_caps::used_caps::UsedCaps;
use id_caps::world_caps::WANTS_VERSION;
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn hex_key(byte: u8) -> String {
    format!("{byte:02x}").repeat(32)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn world_scopes_lattice_and_attenuation_invariants(
        raw_a in any::<u8>(),
        raw_b in any::<u8>(),
    ) {
        let mask = WorldScopes::all_recognized().bits();
        let a_bits = raw_a & mask;
        let b_bits = raw_b & mask;
        let a = WorldScopes::from_bits(a_bits).expect("masked bits are recognized");
        let b = WorldScopes::from_bits(b_bits).expect("masked bits are recognized");

        prop_assert_eq!(a.bits(), a_bits);
        prop_assert_eq!(a.union(b), b.union(a));
        prop_assert_eq!(a.intersect(b), b.intersect(a));
        prop_assert!(a.union(b).contains(a));
        prop_assert!(a.contains(a.intersect(b)));

        // Unrecognized high bit must be rejected by from_bits.
        if (raw_a & !mask) != 0 {
            prop_assert!(WorldScopes::from_bits(raw_a).is_none());
        }

        // Attenuation succeeds iff self holds DELEGATE, the request keeps
        // JOIN, and requested is contained in self.implied()
        // (world_scopes.rs `attenuate`).
        let att = a.attenuate(b);
        if a.contains(WorldScopes::DELEGATE)
            && b.contains(WorldScopes::JOIN)
            && a.implied().contains(b)
        {
            prop_assert_eq!(att, Some(b));
        } else {
            prop_assert!(att.is_none());
        }

        // All named roles resolve cleanly.
        for role in WorldScopes::ROLES {
            prop_assert!(WorldScopes::from_role(role).is_some());
        }
    }

    #[test]
    fn parcel_attenuation_ban_propagation_and_id_bounds(
        actor_byte in any::<u8>(),
        ban_world in any::<bool>(),
        extra_len in 1usize..16,
        now_ms in 0u64..100_000,
    ) {
        let key = hex_key(actor_byte);
        prop_assert!(account_key_valid(&key));
        prop_assert!(!parcel_id_valid(&"a".repeat(MAX_PARCEL_ID_BYTES + extra_len)));

        let records = vec![
            ParcelRecord {
                id: "market".to_owned(),
                parent: None,
                rooms: BTreeSet::from(["m1".to_owned(), "s1".to_owned()]),
                policy: ParcelPolicy::default(),
            },
            ParcelRecord {
                id: "stall".to_owned(),
                parent: Some("market".to_owned()),
                rooms: BTreeSet::from(["s1".to_owned()]),
                policy: ParcelPolicy::default(),
            },
        ];
        let map = ParcelMap::new(records).expect("valid parcel hierarchy");
        prop_assert_eq!(map.len(), 2);
        prop_assert_eq!(map.chain("s1").len(), 2);
        prop_assert_eq!(map.chain("m1").len(), 1);

        let mut banned = BTreeSet::new();
        if ban_world {
            banned.insert(key.clone());
        }
        let world = WorldLayer {
            scopes: WorldScopes::GUEST,
            script_caps: BTreeSet::from(["chat.send".to_owned()]),
            banned,
        };
        let actor = ActorGrant {
            key,
            scopes: WorldScopes::GUEST,
            expiries_ms: Vec::new(),
        };
        let eff = effective_at(&map, "s1", &world, &actor);
        if ban_world {
            prop_assert!(!eff.allows(WorldScopes::JOIN, now_ms));
        } else {
            prop_assert!(eff.allows(WorldScopes::JOIN, now_ms));
        }
    }

    #[test]
    fn cap_disclosure_requested_not_observed_requires_certified_scan(
        has_time in any::<bool>(),
        has_chat in any::<bool>(),
        certified in any::<bool>(),
    ) {
        let mut requested = BTreeSet::new();
        requested.insert("time.now".to_owned());
        requested.insert("chat.say".to_owned());

        let mut observed = BTreeSet::new();
        if has_time {
            observed.insert("time.now".to_owned());
        }
        if has_chat {
            observed.insert("chat.say".to_owned());
        }

        // `new_analyzer` is crate-private and `UsedCaps::new` seals
        // certification (#25003), so a certified scan is restored through
        // the public `parse_record` boundary (the pattern used by
        // `factory_discreetness_offline_replay.rs`); uncertified scans use
        // the public constructor directly.
        let scan = if certified {
            let record = serde_json::json!({
                "v": WANTS_VERSION,
                "subject": "worlds/test",
                "used": observed.iter().collect::<Vec<_>>(),
                "certified": true,
                "entry_points": ["Main.main"],
                "scope": "whole-world",
            });
            let (_subject, scan) = UsedCaps::parse_record(&record.to_string())
                .expect("valid certified UsedCaps scan");
            scan
        } else {
            UsedCaps::new(
                observed.clone(),
                false,
                BTreeSet::from(["Main.main".to_owned()]),
                true,
                BTreeSet::new(),
            )
            .expect("valid UsedCaps scan")
        };

        let disc = CapabilityDisclosure::from_scan(requested.clone(), Some(&scan))
            .expect("disclosure builds");
        let missing = disc.requested_not_observed();
        if certified {
            let expected: BTreeSet<String> = requested.difference(&observed).cloned().collect();
            prop_assert_eq!(missing, Some(expected));
        } else {
            prop_assert!(missing.is_none());
        }

        // Absent scan produces unknown state, never certified empty.
        let none_disc = CapabilityDisclosure::from_scan(requested, None).expect("unknown disclosure");
        prop_assert!(none_disc.requested_not_observed().is_none());
    }
}
