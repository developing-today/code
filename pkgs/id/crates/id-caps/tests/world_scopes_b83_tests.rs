#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::world_scopes::WorldScopes;

#[test]
fn world_scopes_bit_roundtrip_and_unknown_bits_rejected() {
    let all = WorldScopes::all_recognized();
    assert_eq!(WorldScopes::from_bits(all.bits()), Some(all));
    assert_eq!(WorldScopes::from_bits(0), Some(WorldScopes::EMPTY));
    assert_eq!(WorldScopes::from_bits(0b1000_0000), None);
}

#[test]
fn world_scopes_guest_attenuation_and_role_checks() {
    assert!(WorldScopes::GUEST.contains(WorldScopes::JOIN));
    assert!(WorldScopes::GUEST.contains(WorldScopes::CHAT));
    assert!(WorldScopes::GUEST.contains(WorldScopes::INPUT));
    assert!(!WorldScopes::GUEST.is_builder());
    assert!(!WorldScopes::GUEST.is_moderator());

    // Attenuation is delegation now: the holder must carry DELEGATE and
    // the requested set must keep JOIN (world_scopes.rs `attenuate`).
    assert_eq!(
        WorldScopes::ALL.attenuate(WorldScopes::JOIN),
        Some(WorldScopes::JOIN)
    );
    assert_eq!(WorldScopes::ALL.attenuate(WorldScopes::BUILDER), None);
    assert_eq!(WorldScopes::GUEST.attenuate(WorldScopes::JOIN), None);
}

#[test]
fn world_scopes_roles_list_resolves_and_names_parse() {
    assert!(!WorldScopes::ROLES.is_empty());
    for role in WorldScopes::ROLES {
        assert!(WorldScopes::from_role(role).is_some());
    }
    assert_eq!(WorldScopes::from_role("unknown-role-b83"), None);

    let parsed = WorldScopes::from_names(["join", "chat"]).expect("parse known scope names");
    assert!(parsed.contains(WorldScopes::JOIN));
    assert!(parsed.contains(WorldScopes::CHAT));
}
