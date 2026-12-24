#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::agent_delegation::{AgentId, MAX_LIFETIME_SECS, MIN_LIFETIME_SECS};
use id_caps::role_config::{
    QuotaClass, ROLE_CONFIG_SCHEMA_VERSION, ReviewPolicy, RoleConfigError, RoleDefinition,
    RoleRegistry, starter_roles,
};
use id_caps::world_powers::WorldPowers;
use id_caps::world_scopes::WorldScopes;

#[test]
fn starter_roles_validate_and_install_cleanly() {
    assert_eq!(ROLE_CONFIG_SCHEMA_VERSION, 1);
    let starters = starter_roles();
    assert!(!starters.is_empty());
    for role in &starters {
        assert!(role.validate().is_ok());
    }

    let mut reg = RoleRegistry::new("world-alpha");
    assert_eq!(reg.world(), "world-alpha");
    let outcomes = reg.install_starters("owner", 100);
    assert_eq!(outcomes.len(), starters.len());
    assert!(outcomes.iter().all(|o| o.decision.is_ok()));
    assert_eq!(reg.records().len(), starters.len());
}

#[test]
fn invalid_role_definition_is_rejected() {
    let bad_name = RoleDefinition {
        name: String::new(),
        ceiling: WorldScopes::GUEST,
        lifetime_min_secs: MIN_LIFETIME_SECS,
        lifetime_max_secs: MAX_LIFETIME_SECS,
        quota_class: QuotaClass::default(),
        review: ReviewPolicy::default(),
        powers: WorldPowers::EMPTY,
    };
    assert_eq!(bad_name.validate(), Err(RoleConfigError::BadName));

    let bad_bounds = RoleDefinition {
        name: "custom".to_owned(),
        ceiling: WorldScopes::GUEST,
        lifetime_min_secs: MAX_LIFETIME_SECS,
        lifetime_max_secs: MIN_LIFETIME_SECS,
        quota_class: QuotaClass::default(),
        review: ReviewPolicy::default(),
        powers: WorldPowers::EMPTY,
    };
    assert_eq!(
        bad_bounds.validate(),
        Err(RoleConfigError::BadLifetimeBounds)
    );
}

#[test]
fn grant_and_revoke_enforce_uniqueness_and_record_events() {
    let mut reg = RoleRegistry::new("world-beta");
    let def = RoleDefinition {
        name: "triage".to_owned(),
        ceiling: WorldScopes::GUEST,
        lifetime_min_secs: MIN_LIFETIME_SECS,
        lifetime_max_secs: MAX_LIFETIME_SECS,
        quota_class: QuotaClass::default(),
        review: ReviewPolicy::default(),
        powers: WorldPowers::EMPTY,
    };
    assert!(reg.upsert(def, "owner", 10).decision.is_ok());

    let agent = AgentId([0x42; 32]);
    assert!(reg.grant("triage", agent, "owner", 20).decision.is_ok());
    assert_eq!(
        reg.grant("triage", agent, "owner", 21).decision,
        Err(RoleConfigError::AlreadyGranted)
    );
    assert_eq!(reg.list_grants().len(), 1);

    assert!(reg.revoke("triage", agent, "owner", 30).decision.is_ok());
    assert!(reg.list_grants().is_empty());
    assert!(!reg.events().is_empty());
}
