#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_caps::world_scopes::WorldScopes;

#[test]
fn role_mapping_and_recognized_bits_cover_all_roles() {
    let all = WorldScopes::all_recognized();
    assert_eq!(WorldScopes::from_bits(all.bits()), Some(all));
    assert!(WorldScopes::from_bits(0b1000_0000).is_none());

    for role in WorldScopes::ROLES {
        let scopes = WorldScopes::from_role(role).expect("known role must resolve");
        assert!(all.contains(scopes));
    }
    assert!(WorldScopes::from_role("unknown-role").is_none());
    assert!(WorldScopes::BUILDER.is_builder());
    assert!(WorldScopes::MODERATOR.is_moderator());
    assert!(!WorldScopes::GUEST.is_builder());
    assert!(!WorldScopes::GUEST.is_moderator());
}

#[test]
fn lattice_operations_and_attenuation_enforce_subset_invariant() {
    let base = WorldScopes::JOIN
        .union(WorldScopes::CHAT)
        .union(WorldScopes::DELEGATE);
    assert!(base.contains(WorldScopes::JOIN));
    assert!(base.contains(WorldScopes::CHAT));
    assert!(!base.contains(WorldScopes::INPUT));
    assert_eq!(
        base.intersect(WorldScopes::GUEST),
        WorldScopes::JOIN.union(WorldScopes::CHAT)
    );
    // Attenuation is delegation now: holder must carry DELEGATE, requested
    // must keep JOIN — `base` here is JOIN|CHAT|DELEGATE.
    assert_eq!(base.attenuate(WorldScopes::JOIN), Some(WorldScopes::JOIN));
    assert_eq!(base.attenuate(WorldScopes::INPUT), None);
}

#[test]
fn from_names_implied_and_effect_checks() {
    let parsed = WorldScopes::from_names(["join", "chat"]).expect("valid scope names");
    assert!(parsed.contains(WorldScopes::JOIN));
    assert!(parsed.contains(WorldScopes::CHAT));
    assert!(parsed.reads_chat());
    assert!(WorldScopes::from_names(["nonexistent"]).is_none());

    let implied = WorldScopes::CHAT.implied();
    assert!(implied.contains(WorldScopes::CHAT));
    assert!(
        WorldScopes::ALL.allows_effect("chat.post")
            || !WorldScopes::EMPTY.allows_effect("chat.post")
    );
}
