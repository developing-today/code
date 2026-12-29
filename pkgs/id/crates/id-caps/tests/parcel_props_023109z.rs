//! Property-based tests for `id_caps::parcel` invariants.
//!
//! Covers identifier validation, canonical purpose/domain formatting, serde
//! round-trips (`deny_unknown_fields`), `ParcelMap` topology validation, and
//! monotonic narrowing / widening-void / ban / expiry semantics in
//! `effective_at`.

use std::collections::BTreeSet;

use id_caps::parcel::{
    ActorGrant, MAX_NAME_BYTES, MAX_PARCEL_ID_BYTES, MAX_ROOM_ID_BYTES, ParcelError, ParcelMap,
    ParcelPolicy, ParcelRecord, WORLD_DOMAIN, WorldLayer, account_key_valid, control_purpose,
    domain_ref, effective_at, parcel_id_valid, room_id_valid,
};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn valid_id_strat(max_len: usize) -> impl Strategy<Value = String> {
    proptest::collection::vec(
        prop_oneof![
            prop::char::range('a', 'z'),
            prop::char::range('A', 'Z'),
            prop::char::range('0', '9'),
            Just('.'),
            Just('_'),
            Just('-'),
        ],
        1..=max_len,
    )
    .prop_map(|chars| chars.into_iter().collect())
}

fn hex64_strat() -> impl Strategy<Value = String> {
    proptest::collection::vec(
        prop_oneof![prop::char::range('0', '9'), prop::char::range('a', 'f')],
        64..=64,
    )
    .prop_map(|chars| chars.into_iter().collect())
}

fn scopes_strat() -> impl Strategy<Value = WorldScopes> {
    (0u8..=WorldScopes::all_recognized().bits())
        .prop_filter_map("valid WorldScopes bits", WorldScopes::from_bits)
}

fn cap_set_strat() -> impl Strategy<Value = BTreeSet<String>> {
    proptest::collection::btree_set(
        prop_oneof![
            Just("chat.say".to_owned()),
            Just("records.read".to_owned()),
            Just("schedule.at".to_owned()),
            Just("loc.position".to_owned()),
            Just("time.now".to_owned()),
        ],
        0..=5,
    )
}

fn asset_set_strat() -> impl Strategy<Value = BTreeSet<String>> {
    proptest::collection::btree_set(
        prop_oneof![
            Just("mesh".to_owned()),
            Just("audio".to_owned()),
            Just("script".to_owned()),
            Just("texture".to_owned()),
        ],
        0..=4,
    )
}

proptest! {
    #[test]
    fn prop_valid_ids_and_keys_accepted(
        pid in valid_id_strat(MAX_PARCEL_ID_BYTES),
        rid in valid_id_strat(MAX_ROOM_ID_BYTES),
        key in hex64_strat(),
    ) {
        prop_assert!(parcel_id_valid(&pid));
        prop_assert!(room_id_valid(&rid));
        prop_assert!(account_key_valid(&key));
        prop_assert_eq!(domain_ref(&pid), format!("parcel:{pid}"));
        prop_assert_eq!(control_purpose(&rid, &pid), format!("parcel:{rid}:{pid}"));
    }

    #[test]
    fn prop_id_and_key_boundaries_rejected(
        extra_pid in valid_id_strat(8),
        extra_rid in valid_id_strat(8),
        bad_char in prop_oneof![Just(' '), Just('/'), Just(':'), Just('@'), Just('!')],
        short_len in 0usize..64,
    ) {
        prop_assert!(!parcel_id_valid(""));
        prop_assert!(!room_id_valid(""));
        let over_pid = format!("{}{}", "a".repeat(MAX_PARCEL_ID_BYTES), extra_pid);
        let over_rid = format!("{}{}", "r".repeat(MAX_ROOM_ID_BYTES), extra_rid);
        prop_assert!(!parcel_id_valid(&over_pid));
        prop_assert!(!room_id_valid(&over_rid));

        let bad_id = format!("ok{bad_char}bad");
        prop_assert!(!parcel_id_valid(&bad_id));
        prop_assert!(!room_id_valid(&bad_id));

        let short_key = "a".repeat(short_len);
        prop_assert!(!account_key_valid(&short_key));
        let upper_key = "A".repeat(64);
        prop_assert!(!account_key_valid(&upper_key));
    }

    #[test]
    fn prop_parcel_record_serde_roundtrip_and_deny_unknown(
        id in valid_id_strat(16),
        room in valid_id_strat(16),
        scopes in proptest::option::of(scopes_strat()),
        script_caps in proptest::option::of(cap_set_strat()),
        asset_classes in proptest::option::of(asset_set_strat()),
        ban_key in proptest::option::of(hex64_strat()),
    ) {
        let mut banned = BTreeSet::new();
        if let Some(k) = ban_key {
            banned.insert(k);
        }
        let record = ParcelRecord {
            id,
            parent: None,
            rooms: BTreeSet::from([room]),
            policy: ParcelPolicy {
                scopes,
                script_caps,
                asset_classes,
                banned,
            },
        };
        let json = serde_json::to_string(&record).map_err(|e| TestCaseError::fail(e.to_string()))?;
        let decoded: ParcelRecord = serde_json::from_str(&json).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(decoded, record);

        let bad_json = r#"{"id":"p1","rooms":["r1"],"unknown_field":true}"#;
        prop_assert!(serde_json::from_str::<ParcelRecord>(bad_json).is_err());
    }

    #[test]
    fn prop_nested_chain_monotonically_narrows_and_records_widening(
        world_scopes in scopes_strat(),
        outer_scopes in scopes_strat(),
        inner_scopes in scopes_strat(),
        actor_scopes in scopes_strat(),
        world_caps in cap_set_strat(),
        outer_caps in cap_set_strat(),
        inner_caps in cap_set_strat(),
        outer_assets in asset_set_strat(),
        inner_assets in asset_set_strat(),
        actor_key in hex64_strat(),
        expiries in proptest::collection::vec(1u64..10_000, 0..=4),
        now_ms in 0u64..10_005,
    ) {
        let outer = ParcelRecord {
            id: "outer".to_owned(),
            parent: None,
            rooms: BTreeSet::from(["r1".to_owned(), "r2".to_owned()]),
            policy: ParcelPolicy {
                scopes: Some(outer_scopes),
                script_caps: Some(outer_caps.clone()),
                asset_classes: Some(outer_assets.clone()),
                banned: BTreeSet::new(),
            },
        };
        let inner = ParcelRecord {
            id: "inner".to_owned(),
            parent: Some("outer".to_owned()),
            rooms: BTreeSet::from(["r1".to_owned()]),
            policy: ParcelPolicy {
                scopes: Some(inner_scopes),
                script_caps: Some(inner_caps.clone()),
                asset_classes: Some(inner_assets.clone()),
                banned: BTreeSet::new(),
            },
        };
        let map = ParcelMap::new(vec![outer, inner]).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(map.len(), 2);
        prop_assert!(!map.is_empty());
        let chain_ids: Vec<&str> = map.chain("r1").into_iter().map(|r| r.id.as_str()).collect();
        prop_assert_eq!(chain_ids, vec!["outer", "inner"]);
        prop_assert!(map.chain("unmapped").is_empty());

        let world = WorldLayer {
            scopes: world_scopes,
            script_caps: world_caps.clone(),
            banned: BTreeSet::new(),
        };
        let actor = ActorGrant {
            key: actor_key,
            scopes: actor_scopes,
            expiries_ms: expiries.clone(),
        };
        let eff = effective_at(&map, "r1", &world, &actor);

        let expected_scopes = world_scopes
            .intersect(outer_scopes)
            .intersect(inner_scopes)
            .intersect(actor_scopes);
        prop_assert_eq!(eff.scopes, expected_scopes);

        let expected_caps: BTreeSet<String> = world_caps
            .intersection(&outer_caps)
            .cloned()
            .collect::<BTreeSet<_>>()
            .intersection(&inner_caps)
            .cloned()
            .collect();
        prop_assert_eq!(eff.script_caps.clone(), expected_caps);

        let expected_assets: BTreeSet<String> = outer_assets
            .intersection(&inner_assets)
            .cloned()
            .collect();
        prop_assert_eq!(eff.asset_classes.clone(), Some(expected_assets));

        // Any scope bit named by outer beyond world or by inner beyond world&outer must be voided.
        let outer_extra_scopes = outer_scopes.bits() & !world_scopes.bits();
        let inner_extra_scopes = inner_scopes.bits() & !(world_scopes.intersect(outer_scopes).bits());
        if outer_extra_scopes != 0 {
            prop_assert!(eff.void.iter().any(|w| w.domain == "parcel:outer" && w.scopes.bits() == outer_extra_scopes));
        }
        if inner_extra_scopes != 0 {
            prop_assert!(eff.void.iter().any(|w| w.domain == "parcel:inner" && w.scopes.bits() == inner_extra_scopes));
        }

        let expected_exp = expiries.iter().copied().min();
        prop_assert_eq!(eff.expires_at_ms, expected_exp);
        let not_expired = expected_exp.is_none_or(|at| now_ms < at);
        prop_assert_eq!(eff.allows(WorldScopes::JOIN, now_ms), not_expired && expected_scopes.contains(WorldScopes::JOIN));
    }

    #[test]
    fn prop_ban_precedence_and_invalid_key_fail_closed(
        actor_key in hex64_strat(),
        ban_world in any::<bool>(),
        ban_outer in any::<bool>(),
        ban_inner in any::<bool>(),
    ) {
        let mut outer_banned = BTreeSet::new();
        if ban_outer {
            outer_banned.insert(actor_key.clone());
        }
        let mut inner_banned = BTreeSet::new();
        if ban_inner {
            inner_banned.insert(actor_key.clone());
        }
        let map = ParcelMap::new(vec![
            ParcelRecord {
                id: "outer".to_owned(),
                parent: None,
                rooms: BTreeSet::from(["r1".to_owned()]),
                policy: ParcelPolicy {
                    banned: outer_banned,
                    ..ParcelPolicy::default()
                },
            },
            ParcelRecord {
                id: "inner".to_owned(),
                parent: Some("outer".to_owned()),
                rooms: BTreeSet::from(["r1".to_owned()]),
                policy: ParcelPolicy {
                    banned: inner_banned,
                    ..ParcelPolicy::default()
                },
            },
        ])
        .map_err(|e| TestCaseError::fail(e.to_string()))?;

        let mut world_banned = BTreeSet::new();
        if ban_world {
            world_banned.insert(actor_key.clone());
        }
        let world = WorldLayer {
            scopes: WorldScopes::ALL,
            script_caps: BTreeSet::new(),
            banned: world_banned,
        };
        let actor = ActorGrant {
            key: actor_key,
            scopes: WorldScopes::ALL,
            expiries_ms: Vec::new(),
        };
        let eff = effective_at(&map, "r1", &world, &actor);

        if ban_world {
            prop_assert_eq!(eff.banned_by.as_deref(), Some(WORLD_DOMAIN));
            prop_assert_eq!(eff.scopes, WorldScopes::EMPTY);
            prop_assert!(!eff.allows(WorldScopes::JOIN, 0));
        } else if ban_outer {
            prop_assert_eq!(eff.banned_by.as_deref(), Some("parcel:outer"));
            prop_assert_eq!(eff.scopes, WorldScopes::EMPTY);
        } else if ban_inner {
            prop_assert_eq!(eff.banned_by.as_deref(), Some("parcel:inner"));
            prop_assert_eq!(eff.scopes, WorldScopes::EMPTY);
        } else {
            prop_assert_eq!(eff.banned_by, None);
            prop_assert_eq!(eff.scopes, WorldScopes::ALL);
        }

        // Invalid actor key must always fail closed to EMPTY scopes.
        let bad_actor = ActorGrant {
            key: "not-a-hex-key".to_owned(),
            scopes: WorldScopes::ALL,
            expiries_ms: Vec::new(),
        };
        let bad_eff = effective_at(&map, "r1", &world, &bad_actor);
        prop_assert_eq!(bad_eff.scopes, WorldScopes::EMPTY);
    }
}

#[test]
fn parcel_map_rejects_topology_and_policy_errors() {
    // UnknownParent
    let err = ParcelMap::new(vec![ParcelRecord {
        id: "child".to_owned(),
        parent: Some("missing".to_owned()),
        rooms: BTreeSet::from(["r1".to_owned()]),
        policy: ParcelPolicy::default(),
    }]);
    assert!(matches!(err, Err(ParcelError::UnknownParent { .. })));

    // ParentCycle
    let err = ParcelMap::new(vec![
        ParcelRecord {
            id: "a".to_owned(),
            parent: Some("b".to_owned()),
            rooms: BTreeSet::from(["r1".to_owned()]),
            policy: ParcelPolicy::default(),
        },
        ParcelRecord {
            id: "b".to_owned(),
            parent: Some("a".to_owned()),
            rooms: BTreeSet::from(["r1".to_owned()]),
            policy: ParcelPolicy::default(),
        },
    ]);
    assert!(matches!(err, Err(ParcelError::ParentCycle(_))));

    // DuplicateId
    let err = ParcelMap::new(vec![
        ParcelRecord {
            id: "dup".to_owned(),
            parent: None,
            rooms: BTreeSet::from(["r1".to_owned()]),
            policy: ParcelPolicy::default(),
        },
        ParcelRecord {
            id: "dup".to_owned(),
            parent: None,
            rooms: BTreeSet::from(["r2".to_owned()]),
            policy: ParcelPolicy::default(),
        },
    ]);
    assert!(matches!(err, Err(ParcelError::DuplicateId(_))));

    // BadExtentSize (empty rooms)
    let err = ParcelMap::new(vec![ParcelRecord {
        id: "empty".to_owned(),
        parent: None,
        rooms: BTreeSet::new(),
        policy: ParcelPolicy::default(),
    }]);
    assert!(matches!(err, Err(ParcelError::BadExtentSize(_))));

    // OutsideParent
    let err = ParcelMap::new(vec![
        ParcelRecord {
            id: "p".to_owned(),
            parent: None,
            rooms: BTreeSet::from(["r1".to_owned()]),
            policy: ParcelPolicy::default(),
        },
        ParcelRecord {
            id: "c".to_owned(),
            parent: Some("p".to_owned()),
            rooms: BTreeSet::from(["r2".to_owned()]),
            policy: ParcelPolicy::default(),
        },
    ]);
    assert!(matches!(err, Err(ParcelError::OutsideParent { .. })));

    // Overlap
    let err = ParcelMap::new(vec![
        ParcelRecord {
            id: "s1".to_owned(),
            parent: None,
            rooms: BTreeSet::from(["r1".to_owned()]),
            policy: ParcelPolicy::default(),
        },
        ParcelRecord {
            id: "s2".to_owned(),
            parent: None,
            rooms: BTreeSet::from(["r1".to_owned()]),
            policy: ParcelPolicy::default(),
        },
    ]);
    assert!(matches!(err, Err(ParcelError::Overlap { .. })));

    // InvalidBan
    let err = ParcelMap::new(vec![ParcelRecord {
        id: "b1".to_owned(),
        parent: None,
        rooms: BTreeSet::from(["r1".to_owned()]),
        policy: ParcelPolicy {
            banned: BTreeSet::from(["bad-key".to_owned()]),
            ..ParcelPolicy::default()
        },
    }]);
    assert!(matches!(err, Err(ParcelError::InvalidBan { .. })));

    // InvalidName (overlong script cap name)
    let err = ParcelMap::new(vec![ParcelRecord {
        id: "n1".to_owned(),
        parent: None,
        rooms: BTreeSet::from(["r1".to_owned()]),
        policy: ParcelPolicy {
            script_caps: Some(BTreeSet::from(["x".repeat(MAX_NAME_BYTES + 1)])),
            ..ParcelPolicy::default()
        },
    }]);
    assert!(matches!(err, Err(ParcelError::InvalidName { .. })));
}
