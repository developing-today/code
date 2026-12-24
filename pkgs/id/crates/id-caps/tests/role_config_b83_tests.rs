#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::mcp_policy::Quota;
use id_caps::world_powers::WorldPowers;
use id_caps::role_config::{
    QuotaClass, ROLE_CONFIG_SCHEMA_VERSION, Replenishment, ReviewPolicy, RoleConfigError,
    RoleDefinition, RoleRegistry, starter_roles,
};
use id_caps::world_scopes::WorldScopes;

#[test]
fn starter_roles_are_non_empty_and_all_validate() {
    assert_eq!(ROLE_CONFIG_SCHEMA_VERSION, 1);
    let starters = starter_roles();
    assert!(!starters.is_empty());
    for role in &starters {
        assert_eq!(role.validate(), Ok(()));
        assert!(role.lifetime_within_bounds(role.lifetime_min_secs));
        assert!(role.lifetime_within_bounds(role.lifetime_max_secs));
    }
}

#[test]
fn role_definition_refuses_bad_name_and_zero_replenishment() {
    let mut role = starter_roles().into_iter().next().expect("starter role");
    role.name = String::new();
    assert_eq!(role.validate(), Err(RoleConfigError::BadName));
    assert_eq!(RoleConfigError::BadName.code(), "bad_name");

    let mut role2 = starter_roles().into_iter().next().expect("starter role");
    role2.quota_class = QuotaClass {
        budget: Quota::default(),
        replenishment: Some(Replenishment {
            every_secs: 0,
            amount: Quota::default(),
        }),
    };
    assert_eq!(role2.validate(), Err(RoleConfigError::BadReplenishment));
}

#[test]
fn role_registry_installs_starters_and_tracks_world_name() {
    let mut reg = RoleRegistry::new("world-roles-b83");
    assert_eq!(reg.world(), "world-roles-b83");
    let outcomes = reg.install_starters("owner", 1_000);
    assert!(!outcomes.is_empty());
    assert!(!reg.records().is_empty());
    assert!(!reg.events().is_empty());

    let custom = RoleDefinition {
            powers: WorldPowers::EMPTY,
        name: "auditor".to_owned(),
        ceiling: WorldScopes::JOIN,
        // validate() bounds lifetimes to
        // [MIN_LIFETIME_SECS, MAX_LIFETIME_SECS].
        lifetime_min_secs: 900,
        lifetime_max_secs: 3_600,
        quota_class: QuotaClass::default(),
        review: ReviewPolicy::default(),
    };
    assert_eq!(custom.validate(), Ok(()));
}
