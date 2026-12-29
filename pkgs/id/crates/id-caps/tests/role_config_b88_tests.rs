#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::mcp_policy::Quota;
use id_caps::role_config::{
    EVENT_ROLE_CREATE, EVENT_ROLE_EDIT, EVENT_ROLE_GRANT, EVENT_ROLE_REVOKE, QuotaClass,
    ROLE_CONFIG_SCHEMA_VERSION, ReviewPolicy, RoleDefinition, RoleRegistry, starter_roles,
};
use id_caps::world_powers::WorldPowers;
use id_caps::world_scopes::WorldScopes;

#[test]
fn starter_roles_are_non_empty_and_validate_cleanly() {
    let starters = starter_roles();
    assert!(!starters.is_empty());
    for role in &starters {
        assert!(role.validate().is_ok());
        assert!(role.lifetime_within_bounds(role.lifetime_min_secs));
        assert!(role.lifetime_within_bounds(role.lifetime_max_secs));
    }
    assert_eq!(ROLE_CONFIG_SCHEMA_VERSION, 1);
    assert_eq!(EVENT_ROLE_CREATE, "role.create");
    assert_eq!(EVENT_ROLE_EDIT, "role.edit");
    assert_eq!(EVENT_ROLE_GRANT, "role.grant");
    assert_eq!(EVENT_ROLE_REVOKE, "role.revoke");
}

#[test]
fn role_definition_rejects_empty_name_and_inverted_lifetime() {
    let empty_name = RoleDefinition {
        name: String::new(),
        ceiling: WorldScopes::JOIN,
        lifetime_min_secs: 60,
        lifetime_max_secs: 3600,
        quota_class: QuotaClass::default(),
        review: ReviewPolicy::default(),
        powers: WorldPowers::EMPTY,
    };
    assert!(empty_name.validate().is_err());

    let inverted = RoleDefinition {
        name: "bad-bounds".to_owned(),
        ceiling: WorldScopes::JOIN,
        lifetime_min_secs: 7200,
        lifetime_max_secs: 60,
        quota_class: QuotaClass {
            budget: Quota::zero(),
            replenishment: None,
        },
        review: ReviewPolicy::default(),
        powers: WorldPowers::EMPTY,
    };
    assert!(inverted.validate().is_err());
}

#[test]
fn role_registry_installs_starters_and_tracks_events() {
    let mut reg = RoleRegistry::new("world-roles");
    assert_eq!(reg.world(), "world-roles");
    let outcomes = reg.install_starters("owner-1", 1_700_000_000);
    assert!(!outcomes.is_empty());
    assert_eq!(reg.records().len(), starter_roles().len());
    assert!(!reg.events().is_empty());
    assert!(reg.list_grants().is_empty());
}
