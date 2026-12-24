#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::world_scopes::WorldScopes;

#[test]
fn guest_and_all_scopes_satisfy_inclusion_and_bit_round_trip() {
    assert!(WorldScopes::GUEST.contains(WorldScopes::JOIN));
    assert!(WorldScopes::GUEST.contains(WorldScopes::CHAT));
    assert!(WorldScopes::GUEST.contains(WorldScopes::INPUT));
    assert!(WorldScopes::ALL.contains(WorldScopes::GUEST));
    assert!(WorldScopes::GUEST.reads_chat());

    let all = WorldScopes::all_recognized();
    assert_eq!(WorldScopes::from_bits(all.bits()), Some(all));
    assert_eq!(WorldScopes::from_bits(0xFF), None);
}

#[test]
fn attenuation_allows_subsets_and_refuses_widening() {
    // Attenuation is delegation now: holder must carry DELEGATE, requested
    // must keep JOIN.
    let held = WorldScopes::GUEST.union(WorldScopes::DELEGATE);
    assert_eq!(held.attenuate(WorldScopes::JOIN), Some(WorldScopes::JOIN));
    assert_eq!(WorldScopes::GUEST.attenuate(WorldScopes::JOIN), None);
    assert_eq!(held.attenuate(WorldScopes::DELEGATE), None);
    assert_eq!(held.intersect(WorldScopes::CHAT), WorldScopes::CHAT);
}

#[test]
fn role_and_name_parsing_cover_known_and_unknown_inputs() {
    assert!(!WorldScopes::ROLES.is_empty());
    for role in WorldScopes::ROLES {
        assert!(WorldScopes::from_role(role).is_some());
    }
    assert!(WorldScopes::from_role("nonexistent-role").is_none());
    assert!(WorldScopes::from_names(["nonexistent-scope"]).is_none());
}
