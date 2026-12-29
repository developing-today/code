//! Property-based tests for `parcel` and `composition_purity` invariants.
//!
//! Covers parcel id/room/account-key bounds, nested attenuation and ban
//! dominance in `ParcelMap` / `effective_at`, and `Embed` isolation vs
//! `Integrate` upsert-union algebra in `composition_purity`.

use std::collections::BTreeSet;

use id_caps::composition_purity::{
    CapabilityProfile, CompositionMode, ISOLATION_BOUNDARY_VIOLATION, check_cross_boundary_call,
    evaluate,
};
use id_caps::parcel::{
    ActorGrant, MAX_PARCEL_ID_BYTES, MAX_ROOM_ID_BYTES, ParcelError, ParcelMap, ParcelPolicy,
    ParcelRecord, WORLD_DOMAIN, WorldLayer, account_key_valid, control_purpose, domain_ref,
    effective_at, parcel_id_valid, room_id_valid,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, UNKNOWN_CAP_USAGE_KEY};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn valid_hex_key(byte_seed: u8) -> String {
    format!("{byte_seed:02x}").repeat(32)
}

fn scopes_from_u8(bits: u8) -> WorldScopes {
    WorldScopes::from_bits(bits & 0b0111_1111).unwrap_or(WorldScopes::EMPTY)
}

fn sample_cap_names() -> Vec<&'static str> {
    PROVIDER_REGISTRY
        .entries()
        .iter()
        .filter(|entry| entry.name != "RegistryProbe")
        .take(12)
        .map(|entry| entry.name)
        .collect()
}

proptest! {
    #[test]
    fn parcel_id_room_id_and_account_key_bounds(
        valid_parcel in "[A-Za-z0-9._-]{1,64}",
        valid_room in "[A-Za-z0-9._-]{1,128}",
        extra_parcel in "[A-Za-z0-9._-]{65,96}",
        extra_room in "[A-Za-z0-9._-]{129,160}",
        bad_char in "[^A-Za-z0-9._-]",
        key_byte in any::<u8>(),
    ) {
        prop_assert!(parcel_id_valid(&valid_parcel));
        prop_assert!(room_id_valid(&valid_room));
        prop_assert!(!parcel_id_valid(""));
        prop_assert!(!room_id_valid(""));
        prop_assert!(extra_parcel.len() > MAX_PARCEL_ID_BYTES);
        prop_assert!(extra_room.len() > MAX_ROOM_ID_BYTES);
        prop_assert!(!parcel_id_valid(&extra_parcel));
        prop_assert!(!room_id_valid(&extra_room));

        let with_bad = format!("p{bad_char}x");
        prop_assert!(!parcel_id_valid(&with_bad));
        prop_assert!(!room_id_valid(&with_bad));

        let key = valid_hex_key(key_byte);
        prop_assert!(account_key_valid(&key));
        prop_assert!(!account_key_valid(&key.to_ascii_uppercase()) || key.bytes().all(|b| b.is_ascii_digit()));
        prop_assert!(!account_key_valid(&key[..63]));
        prop_assert_eq!(domain_ref(&valid_parcel), format!("parcel:{valid_parcel}"));
        prop_assert_eq!(
            control_purpose("world-1", &valid_parcel),
            format!("parcel:world-1:{valid_parcel}")
        );
    }

    #[test]
    fn parcel_attenuation_only_narrows_and_bans_dominate(
        world_bits in 0u8..=127u8,
        outer_bits in 0u8..=127u8,
        inner_bits in 0u8..=127u8,
        actor_bits in 0u8..=127u8,
        ban_world in any::<bool>(),
        ban_outer in any::<bool>(),
        ban_inner in any::<bool>(),
        expiries in prop::collection::vec(1u64..=10_000u64, 0..5),
        now_ms in 0u64..=12_000u64,
        key_byte in any::<u8>(),
    ) {
        let actor_key = valid_hex_key(key_byte);
        let world_scopes = scopes_from_u8(world_bits);
        let outer_scopes = scopes_from_u8(outer_bits);
        let inner_scopes = scopes_from_u8(inner_bits);
        let actor_scopes = scopes_from_u8(actor_bits);

        let mut outer_banned = BTreeSet::new();
        if ban_outer {
            outer_banned.insert(actor_key.clone());
        }
        let mut inner_banned = BTreeSet::new();
        if ban_inner {
            inner_banned.insert(actor_key.clone());
        }

        let outer = ParcelRecord {
            id: "outer".to_owned(),
            parent: None,
            rooms: BTreeSet::from(["r1".to_owned(), "r2".to_owned()]),
            policy: ParcelPolicy {
                scopes: Some(outer_scopes),
                script_caps: Some(BTreeSet::from(["time.now".to_owned(), "http.fetch".to_owned()])),
                asset_classes: Some(BTreeSet::from(["mesh".to_owned(), "audio".to_owned()])),
                banned: outer_banned,
            },
        };
        let inner = ParcelRecord {
            id: "inner".to_owned(),
            parent: Some("outer".to_owned()),
            rooms: BTreeSet::from(["r1".to_owned()]),
            policy: ParcelPolicy {
                scopes: Some(inner_scopes),
                script_caps: Some(BTreeSet::from(["time.now".to_owned(), "random.u64".to_owned()])),
                asset_classes: Some(BTreeSet::from(["mesh".to_owned(), "video".to_owned()])),
                banned: inner_banned,
            },
        };

        let map = match ParcelMap::build(vec![outer, inner]) {
            Ok(map) => map,
            Err(err) => return Err(TestCaseError::fail(format!("unexpected ParcelMap error: {err}"))),
        };

        let mut world_banned = BTreeSet::new();
        if ban_world {
            world_banned.insert(actor_key.clone());
        }
        let world = WorldLayer {
            scopes: world_scopes,
            script_caps: BTreeSet::from(["time.now".to_owned()]),
            banned: world_banned,
        };
        let actor = ActorGrant {
            key: actor_key,
            scopes: actor_scopes,
            expiries_ms: expiries.clone(),
        };

        let eff = effective_at(&map, "r1", &world, &actor);

        // Effective scopes never widen beyond any layer.
        prop_assert_eq!(eff.scopes.bits() & !world_scopes.bits(), 0);
        prop_assert_eq!(eff.scopes.bits() & !outer_scopes.bits(), 0);
        prop_assert_eq!(eff.scopes.bits() & !inner_scopes.bits(), 0);
        prop_assert_eq!(eff.scopes.bits() & !actor_scopes.bits(), 0);

        // Script caps only narrow against world ceiling.
        prop_assert!(eff.script_caps.is_subset(&world.script_caps));

        // Bans dominate and report outermost banning domain.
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
        if expected_ban.is_some() {
            prop_assert_eq!(eff.scopes, WorldScopes::EMPTY);
            prop_assert!(!eff.allows(WorldScopes::EMPTY, now_ms));
        } else {
            let expected_scopes = world_scopes
                .intersect(outer_scopes)
                .intersect(inner_scopes)
                .intersect(actor_scopes);
            prop_assert_eq!(eff.scopes, expected_scopes);
        }

        // Expiry composes by minimum.
        let expected_exp = expiries.iter().copied().min();
        prop_assert_eq!(eff.expires_at_ms, expected_exp);
        if let Some(exp) = expected_exp
            && now_ms >= exp
        {
            prop_assert!(!eff.allows(WorldScopes::EMPTY, now_ms));
        }

        // Widening attempts (http.fetch in outer, random.u64 & video in inner) are recorded.
        prop_assert!(!eff.void.is_empty());
    }

    #[test]
    fn parcel_map_rejects_overlap_and_outside_parent(
        room_a in "[a-z0-9]{1,8}",
        room_b in "[a-z0-9]{1,8}",
    ) {
        prop_assume!(room_a != room_b);

        // Sibling overlap at top level.
        let p1 = ParcelRecord {
            id: "p1".to_owned(),
            parent: None,
            rooms: BTreeSet::from([room_a.clone()]),
            policy: ParcelPolicy::default(),
        };
        let p2 = ParcelRecord {
            id: "p2".to_owned(),
            parent: None,
            rooms: BTreeSet::from([room_a.clone()]),
            policy: ParcelPolicy::default(),
        };
        let overlap_res = ParcelMap::build(vec![p1.clone(), p2]);
        prop_assert!(matches!(overlap_res, Err(ParcelError::Overlap { .. })));

        // Child room outside parent extent.
        let child_outside = ParcelRecord {
            id: "child".to_owned(),
            parent: Some("p1".to_owned()),
            rooms: BTreeSet::from([room_b]),
            policy: ParcelPolicy::default(),
        };
        let outside_res = ParcelMap::build(vec![p1, child_outside]);
        prop_assert!(matches!(outside_res, Err(ParcelError::OutsideParent { .. })));
    }

    #[test]
    fn composition_purity_embed_isolation_and_integrate_algebra(
        a_indices in prop::collection::vec(0usize..12usize, 0..6),
        b_indices in prop::collection::vec(0usize..12usize, 0..6),
        c_indices in prop::collection::vec(0usize..12usize, 0..6),
        source_app in "[a-z]{3,10}",
        target_app in "[a-z]{3,10}",
    ) {
        let catalog = sample_cap_names();
        let make_set = |idxs: &[usize]| -> BTreeSet<String> {
            idxs.iter()
                .filter_map(|&i| catalog.get(i % catalog.len()).map(|s| (*s).to_owned()))
                .collect()
        };

        let prof_a = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &make_set(&a_indices));
        let prof_b = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &make_set(&b_indices));
        let prof_c = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &make_set(&c_indices));

        // Partition accounting invariant.
        prop_assert_eq!(prof_a.total_count(), prof_a.pure_count() + prof_a.impure_count());
        prop_assert_eq!(prof_a.is_empty(), prof_a.total_count() == 0);

        // Upsert is commutative, associative, and idempotent.
        prop_assert_eq!(prof_a.upsert(&prof_b), prof_b.upsert(&prof_a));
        prop_assert_eq!(
            prof_a.upsert(&prof_b).upsert(&prof_c),
            prof_a.upsert(&prof_b.upsert(&prof_c))
        );
        prop_assert_eq!(prof_a.upsert(&prof_a), prof_a);
        prop_assert_eq!(prof_a.upsert(&prof_b).is_pure(), prof_a.is_pure() && prof_b.is_pure());

        // Embed preserves strict isolation and fails closed on cross-boundary calls.
        let embed = evaluate(CompositionMode::Embed, &prof_a, &prof_b, &PROVIDER_REGISTRY);
        prop_assert!(embed.is_isolated());
        prop_assert!(!embed.is_unified());
        prop_assert!(!embed.allow_direct_ipc);
        prop_assert_eq!(&embed.parent_effective, &prof_a);
        prop_assert_eq!(&embed.child_effective, &prof_b);
        prop_assert!(embed.unified.is_none());

        let embed_call = check_cross_boundary_call(
            CompositionMode::Embed,
            &source_app,
            &target_app,
            "time.now",
        );
        match embed_call {
            Err(refusal) => prop_assert_eq!(refusal.code, ISOLATION_BOUNDARY_VIOLATION),
            Ok(()) => return Err(TestCaseError::fail("Embed must refuse direct cross-boundary calls")),
        }

        // Integrate produces unified upsert profile and permits direct IPC.
        let integrate = evaluate(CompositionMode::Integrate, &prof_a, &prof_b, &PROVIDER_REGISTRY);
        prop_assert!(!integrate.is_isolated());
        prop_assert!(integrate.is_unified());
        prop_assert!(integrate.allow_direct_ipc);
        let expected_unified = prof_a.upsert(&prof_b);
        prop_assert_eq!(integrate.unified.as_ref(), Some(&expected_unified));
        prop_assert_eq!(&integrate.parent_effective, &expected_unified);
        prop_assert_eq!(&integrate.child_effective, &expected_unified);
        prop_assert!(
            check_cross_boundary_call(
                CompositionMode::Integrate,
                &source_app,
                &target_app,
                "time.now",
            )
            .is_ok()
        );
    }
}

#[test]
fn composition_purity_wildcard_and_unknown_fail_closed() {
    let wildcard = CapabilityProfile::from_names(
        &PROVIDER_REGISTRY,
        &BTreeSet::from(["*".to_owned()]),
    );
    assert!(!wildcard.is_pure());
    assert!(wildcard.impure_count() > 0);

    let unknown = CapabilityProfile::from_names(
        &PROVIDER_REGISTRY,
        &BTreeSet::from([UNKNOWN_CAP_USAGE_KEY.to_owned()]),
    );
    assert!(!unknown.certified);
    assert!(!unknown.is_pure());

    let empty = CapabilityProfile::empty_pure();
    assert!(empty.is_pure());
    assert!(empty.is_empty());
    assert!(!empty.upsert(&unknown).is_pure());
}
