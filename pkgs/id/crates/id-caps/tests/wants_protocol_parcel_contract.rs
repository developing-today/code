//! `WANTS_PROTOCOL.md` vs `id_caps::parcel` drift-check contract tests.
//!
//! Pins the undocumented `id_caps::parcel` public contract (#21495 / #6015):
//! - Size ceilings (`MAX_PARCEL_ID_BYTES`, `MAX_ROOM_ID_BYTES`, `MAX_PARCELS`,
//!   `MAX_ROOMS_PER_PARCEL`, `MAX_NAME_BYTES`) and `WORLD_DOMAIN`.
//! - Validators (`parcel_id_valid`, `room_id_valid`, `account_key_valid`) and
//!   domain formatters (`control_purpose`, `domain_ref`).
//! - `ParcelMap::new` tree/partition validation and all `ParcelError` variants.
//! - `effective_at` §3 attenuation, widening void tracking, ban dominance, and
//!   minimum-expiry fail-closed `Effective::allows` boundary.
//! - `ParcelPolicy` / `ParcelRecord` `serde_json` round-trip and `deny_unknown_fields`.

use std::collections::BTreeSet;
use std::error::Error as StdError;

use id_caps::parcel::{
    ActorGrant, MAX_NAME_BYTES, MAX_PARCEL_ID_BYTES, MAX_PARCELS, MAX_ROOM_ID_BYTES,
    MAX_ROOMS_PER_PARCEL, ParcelError, ParcelMap, ParcelPolicy, ParcelRecord, WORLD_DOMAIN,
    WorldLayer, account_key_valid, control_purpose, domain_ref, effective_at, parcel_id_valid,
    room_id_valid,
};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

const ALICE: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const BOB: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

fn bset(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn make_record(
    id: &str,
    parent: Option<&str>,
    rooms: &[&str],
    policy: ParcelPolicy,
) -> ParcelRecord {
    ParcelRecord {
        id: id.to_owned(),
        parent: parent.map(str::to_owned),
        rooms: bset(rooms),
        policy,
    }
}

#[test]
fn parcel_constants_validators_and_domain_formatters_are_pinned() {
    assert_eq!(MAX_PARCEL_ID_BYTES, 64);
    assert_eq!(MAX_ROOM_ID_BYTES, 128);
    assert_eq!(MAX_PARCELS, 1024);
    assert_eq!(MAX_ROOMS_PER_PARCEL, 4096);
    assert_eq!(MAX_NAME_BYTES, 64);
    assert_eq!(WORLD_DOMAIN, "world");

    assert_eq!(control_purpose("w1", "p1"), "parcel:w1:p1");
    assert_eq!(domain_ref("p1"), "parcel:p1");

    assert!(parcel_id_valid("parcel_01.a-b"));
    assert!(!parcel_id_valid(""));
    assert!(!parcel_id_valid("bad/slash"));
    assert!(!parcel_id_valid(&"a".repeat(MAX_PARCEL_ID_BYTES + 1)));

    assert!(room_id_valid("room.01_a-b"));
    assert!(!room_id_valid(""));
    assert!(!room_id_valid("bad space"));
    assert!(!room_id_valid(&"r".repeat(MAX_ROOM_ID_BYTES + 1)));

    assert!(account_key_valid(ALICE));
    assert!(!account_key_valid(&ALICE.to_ascii_uppercase()));
    assert!(!account_key_valid("deadbeef"));
}

#[test]
fn parcel_map_enforces_tree_nesting_partition_and_error_traits() {
    assert!(matches!(
        ParcelMap::new(vec![make_record(
            "bad id",
            None,
            &["r1"],
            ParcelPolicy::default()
        )]),
        Err(ParcelError::InvalidId(_))
    ));
    assert!(matches!(
        ParcelMap::new(vec![
            make_record("p1", None, &["r1"], ParcelPolicy::default()),
            make_record("p1", None, &["r2"], ParcelPolicy::default()),
        ]),
        Err(ParcelError::DuplicateId(_))
    ));
    assert!(matches!(
        ParcelMap::new(vec![make_record(
            "p1",
            Some("missing"),
            &["r1"],
            ParcelPolicy::default()
        )]),
        Err(ParcelError::UnknownParent { .. })
    ));
    assert!(matches!(
        ParcelMap::new(vec![
            make_record("a", Some("b"), &["r1"], ParcelPolicy::default()),
            make_record("b", Some("a"), &["r1"], ParcelPolicy::default()),
        ]),
        Err(ParcelError::ParentCycle(_))
    ));
    assert!(matches!(
        ParcelMap::new(vec![make_record("p1", None, &[], ParcelPolicy::default())]),
        Err(ParcelError::BadExtentSize(_))
    ));
    assert!(matches!(
        ParcelMap::new(vec![make_record(
            "p1",
            None,
            &["bad room"],
            ParcelPolicy::default()
        )]),
        Err(ParcelError::InvalidRoom { .. })
    ));
    assert!(matches!(
        ParcelMap::new(vec![
            make_record("outer", None, &["r1"], ParcelPolicy::default()),
            make_record(
                "inner",
                Some("outer"),
                &["r1", "r2"],
                ParcelPolicy::default()
            ),
        ]),
        Err(ParcelError::OutsideParent { .. })
    ));
    assert!(matches!(
        ParcelMap::new(vec![
            make_record("p1", None, &["r1"], ParcelPolicy::default()),
            make_record("p2", None, &["r1"], ParcelPolicy::default()),
        ]),
        Err(ParcelError::Overlap { .. })
    ));

    let bad_ban = ParcelPolicy {
        banned: bset(&["not-a-64-hex-key"]),
        ..ParcelPolicy::default()
    };
    assert!(matches!(
        ParcelMap::new(vec![make_record("p1", None, &["r1"], bad_ban)]),
        Err(ParcelError::InvalidBan { .. })
    ));

    let bad_name = ParcelPolicy {
        script_caps: Some(bset(&[""])),
        ..ParcelPolicy::default()
    };
    let err = ParcelMap::new(vec![make_record("p1", None, &["r1"], bad_name)]);
    match err {
        Err(e) => {
            assert!(matches!(e, ParcelError::InvalidName { .. }));
            let msg = format!("{e}");
            assert!(!msg.is_empty());
            let _: &dyn StdError = &e;
        }
        Ok(_) => assert_eq!(0, 1, "expected ParcelMap::new to return Err"),
    }
}

#[test]
fn effective_at_enforces_attenuation_void_tracking_bans_and_expiry() {
    let outer_policy = ParcelPolicy {
        scopes: Some(WorldScopes::GUEST),
        script_caps: Some(bset(&["Ui", "Line"])),
        asset_classes: Some(bset(&["prop", "decal"])),
        banned: BTreeSet::new(),
    };
    let inner_policy = ParcelPolicy {
        scopes: Some(WorldScopes::GUEST.union(WorldScopes::BUILDER)),
        script_caps: Some(bset(&["Ui", "HttpFetch"])),
        asset_classes: Some(bset(&["prop", "vehicle"])),
        banned: bset(&[BOB]),
    };

    let map = match ParcelMap::new(vec![
        make_record("outer", None, &["r1", "r2"], outer_policy),
        make_record("inner", Some("outer"), &["r1"], inner_policy),
    ]) {
        Ok(m) => m,
        Err(e) => {
            assert_eq!(format!("{e}"), "", "valid nested parcel map must succeed");
            return;
        }
    };

    assert_eq!(map.len(), 2);
    assert!(!map.is_empty());
    let chain_ids: Vec<&str> = map.chain("r1").iter().map(|r| r.id.as_str()).collect();
    assert_eq!(chain_ids, vec!["outer", "inner"]);
    assert!(map.chain("uncovered").is_empty());

    let world = WorldLayer {
        scopes: WorldScopes::all_recognized(),
        script_caps: bset(&["Ui", "Line"]),
        banned: BTreeSet::new(),
    };
    let alice = ActorGrant {
        key: ALICE.to_owned(),
        scopes: WorldScopes::all_recognized(),
        expiries_ms: vec![2000, 1000, 3000],
    };

    let eff = effective_at(&map, "r1", &world, &alice);
    assert_eq!(eff.scopes, WorldScopes::GUEST);
    assert_eq!(eff.script_caps, bset(&["Ui"]));
    assert_eq!(eff.asset_classes, Some(bset(&["prop"])));
    assert_eq!(eff.banned_by, None);
    assert_eq!(eff.expires_at_ms, Some(1000));
    assert_eq!(eff.void.len(), 1);
    assert_eq!(eff.void[0].domain, "parcel:inner");
    assert_eq!(eff.void[0].scopes, WorldScopes::BUILDER);
    assert_eq!(eff.void[0].script_caps, bset(&["HttpFetch"]));
    assert_eq!(eff.void[0].asset_classes, bset(&["vehicle"]));

    assert!(eff.allows(WorldScopes::GUEST, 999));
    assert!(!eff.allows(WorldScopes::GUEST, 1000));
    assert!(!eff.allows(WorldScopes::BUILDER, 999));

    let bob = ActorGrant {
        key: BOB.to_owned(),
        scopes: WorldScopes::all_recognized(),
        expiries_ms: vec![],
    };
    let bob_eff = effective_at(&map, "r1", &world, &bob);
    assert_eq!(bob_eff.banned_by.as_deref(), Some("parcel:inner"));
    assert_eq!(bob_eff.scopes, WorldScopes::EMPTY);
    assert!(!bob_eff.allows(WorldScopes::EMPTY, 0));

    let banned_world = WorldLayer {
        banned: bset(&[BOB]),
        ..world
    };
    let bob_world_ban = effective_at(&map, "r1", &banned_world, &bob);
    assert_eq!(bob_world_ban.banned_by.as_deref(), Some(WORLD_DOMAIN));
}

#[test]
fn parcel_record_serde_roundtrip_and_deny_unknown_fields() {
    let rec = make_record(
        "p-main",
        None,
        &["room-1"],
        ParcelPolicy {
            scopes: Some(WorldScopes::GUEST),
            script_caps: Some(bset(&["Ui"])),
            asset_classes: Some(bset(&["prop"])),
            banned: bset(&[ALICE]),
        },
    );
    let json = match serde_json::to_string(&rec) {
        Ok(s) => s,
        Err(e) => {
            assert_eq!(format!("{e}"), "", "serialization must succeed");
            return;
        }
    };
    let parsed: Result<ParcelRecord, _> = serde_json::from_str(&json);
    assert_eq!(parsed.ok(), Some(rec));

    let unknown_field_json = r#"{"id":"p1","rooms":["r1"],"extra":true}"#;
    let rejected: Result<ParcelRecord, _> = serde_json::from_str(unknown_field_json);
    assert!(rejected.is_err());
}

proptest! {
    #[test]
    fn prop_parcel_and_room_id_validators_pin_charset_and_length(
        valid_pid in "[A-Za-z0-9._-]{1,64}",
        valid_rid in "[A-Za-z0-9._-]{1,128}",
        extra_len in 1_usize..16_usize,
    ) {
        prop_assert!(parcel_id_valid(&valid_pid));
        prop_assert!(room_id_valid(&valid_rid));

        let too_long_pid = "a".repeat(MAX_PARCEL_ID_BYTES + extra_len);
        let too_long_rid = "r".repeat(MAX_ROOM_ID_BYTES + extra_len);
        prop_assert!(!parcel_id_valid(&too_long_pid));
        prop_assert!(!room_id_valid(&too_long_rid));
    }

    #[test]
    fn prop_account_key_valid_accepts_lower_hex_and_rejects_uppercase(
        lower_hex in "[0-9a-f]{64}",
    ) {
        prop_assert!(account_key_valid(&lower_hex));
        let upper = lower_hex.to_ascii_uppercase();
        if upper != lower_hex {
            prop_assert!(!account_key_valid(&upper));
        }
    }

    #[test]
    fn prop_effective_at_never_widens_and_min_expiry_fails_closed(
        expiries in prop::collection::vec(1_u64..1_000_000_u64, 1..6),
    ) {
        let map = match ParcelMap::new(vec![make_record(
            "p1",
            None,
            &["r1"],
            ParcelPolicy {
                scopes: Some(WorldScopes::GUEST.union(WorldScopes::BUILDER)),
                ..ParcelPolicy::default()
            },
        )]) {
            Ok(m) => m,
            Err(e) => return Err(TestCaseError::fail(format!("unexpected error: {e}"))),
        };
        let world = WorldLayer {
            scopes: WorldScopes::GUEST,
            script_caps: bset(&["Ui"]),
            banned: BTreeSet::new(),
        };
        let min_exp = expiries.iter().copied().min();
        let actor = ActorGrant {
            key: ALICE.to_owned(),
            scopes: WorldScopes::all_recognized(),
            expiries_ms: expiries,
        };
        let eff = effective_at(&map, "r1", &world, &actor);
        prop_assert_eq!(eff.scopes, WorldScopes::GUEST);
        prop_assert_eq!(eff.expires_at_ms, min_exp);
        if let Some(at) = min_exp {
            prop_assert!(eff.allows(WorldScopes::GUEST, at - 1));
            prop_assert!(!eff.allows(WorldScopes::GUEST, at));
        }
    }
}
