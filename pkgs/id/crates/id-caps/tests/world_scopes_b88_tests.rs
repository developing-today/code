#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::world_scopes::WorldScopes;

#[test]
fn world_scopes_bitmask_round_trip_and_unknown_bits_rejected() {
    let all = WorldScopes::all_recognized();
    assert_eq!(WorldScopes::from_bits(all.bits()), Some(all));
    assert_eq!(WorldScopes::from_bits(0), Some(WorldScopes::EMPTY));
    assert_eq!(WorldScopes::from_bits(u8::MAX), None);
}

#[test]
fn world_scopes_presets_and_predicates() {
    assert!(WorldScopes::GUEST.contains(WorldScopes::JOIN));
    assert!(WorldScopes::GUEST.contains(WorldScopes::CHAT));
    assert!(WorldScopes::GUEST.contains(WorldScopes::INPUT));
    assert!(!WorldScopes::GUEST.contains(WorldScopes::DELEGATE));
    assert!(WorldScopes::BUILDER.is_builder());
    assert!(WorldScopes::MODERATOR.is_moderator());
    assert!(WorldScopes::CHAT.reads_chat());
    assert!(!WorldScopes::ROLES.is_empty());
}

#[test]
fn world_scopes_attenuation_is_monotonic() {
    // Attenuation is delegation now: holder must carry DELEGATE, requested
    // must keep JOIN.
    let parent = WorldScopes::GUEST.union(WorldScopes::DELEGATE);
    assert_eq!(parent.attenuate(WorldScopes::JOIN), Some(WorldScopes::JOIN));
    assert_eq!(WorldScopes::GUEST.attenuate(WorldScopes::JOIN), None);
    assert_eq!(parent.attenuate(WorldScopes::MODERATOR), None);

    let combined = WorldScopes::JOIN.union(WorldScopes::CHAT);
    assert_eq!(combined.intersect(WorldScopes::CHAT), WorldScopes::CHAT);
}

#[test]
fn world_scopes_from_names_parses_known_and_rejects_unknown() {
    let parsed = WorldScopes::from_names(["join", "chat"]).unwrap();
    assert_eq!(parsed, WorldScopes::JOIN.union(WorldScopes::CHAT));
    assert!(WorldScopes::from_names(["join", "bogus_scope"]).is_none());
}
