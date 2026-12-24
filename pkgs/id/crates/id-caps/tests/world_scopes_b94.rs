#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::world_scopes::WorldScopes;

#[test]
fn role_table_resolves_every_named_role_and_rejects_unknown() {
    assert!(!WorldScopes::ROLES.is_empty());
    for role in WorldScopes::ROLES {
        assert!(
            WorldScopes::from_role(role).is_some(),
            "role in ROLES must resolve: {role}"
        );
    }
    assert_eq!(WorldScopes::from_role("nonexistent-role-b94"), None);
}

#[test]
fn bitmask_round_trip_and_attenuation_enforce_subset_only() {
    let all = WorldScopes::all_recognized();
    assert_eq!(WorldScopes::from_bits(all.bits()), Some(all));
    assert_eq!(WorldScopes::from_bits(0xff), None);

    let guest = WorldScopes::GUEST;
    assert!(guest.reads_chat());
    assert!(!guest.is_builder());
    assert!(!guest.is_moderator());
    assert_eq!(guest.attenuate(WorldScopes::JOIN), None);
    let delegator = guest.union(WorldScopes::DELEGATE);
    assert_eq!(
        delegator.attenuate(WorldScopes::JOIN),
        Some(WorldScopes::JOIN)
    );
    assert_eq!(delegator.attenuate(WorldScopes::BUILDER), None);
}

#[test]
fn builder_and_moderator_flags_and_from_names_reject_unknown() {
    assert!(WorldScopes::BUILDER.is_builder());
    assert!(WorldScopes::MODERATOR.is_moderator());
    assert_eq!(WorldScopes::from_names(["invalid-scope-b94"]), None);
    assert!(!WorldScopes::EMPTY.allows_effect("unknown.effect.b94"));
}
