#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::agent_delegation::AgentId;
use id_caps::role_config::{
    EVENT_ROLE_CREATE, EVENT_ROLE_EDIT, EVENT_ROLE_GRANT, EVENT_ROLE_REVOKE, QuotaClass,
    ReviewPolicy, RoleConfigError, RoleDefinition, RoleRegistry, starter_roles,
};
use id_caps::world_scopes::WorldScopes;

#[test]
fn starter_roles_validate_and_install_into_registry() {
    let starters = starter_roles();
    assert!(!starters.is_empty());
    for role in &starters {
        assert!(role.validate().is_ok());
    }

    let mut reg = RoleRegistry::new("world-roles");
    assert_eq!(reg.world(), "world-roles");
    let outcomes = reg.install_starters("owner", 100);
    assert_eq!(outcomes.len(), starters.len());
    assert!(outcomes.iter().all(|o| o.decision.is_ok()));
    assert_eq!(reg.records().len(), starters.len());
}

#[test]
fn upsert_bumps_version_and_rejects_bad_lifetime_bounds() {
    let mut reg = RoleRegistry::new("world-roles");
    let mut def = RoleDefinition {
        name: "curator".to_owned(),
        ceiling: WorldScopes::GUEST,
        powers: Default::default(),
        lifetime_min_secs: 900,
        lifetime_max_secs: 3_600,
        quota_class: QuotaClass::default(),
        review: ReviewPolicy::default(),
    };
    let created = reg.upsert(def.clone(), "owner", 100);
    assert!(created.decision.is_ok());
    assert_eq!(created.event.kind, EVENT_ROLE_CREATE);
    assert_eq!(reg.record("curator").unwrap().version, 1);

    def.lifetime_max_secs = 7_200;
    let edited = reg.upsert(def.clone(), "owner", 110);
    assert!(edited.decision.is_ok());
    assert_eq!(edited.event.kind, EVENT_ROLE_EDIT);
    assert_eq!(reg.record("curator").unwrap().version, 2);

    def.lifetime_min_secs = 9_999;
    let bad = reg.upsert(def, "owner", 120);
    assert_eq!(bad.decision, Err(RoleConfigError::BadLifetimeBounds));
}

#[test]
fn grant_and_revoke_enforce_uniqueness_and_unknown_checks() {
    let mut reg = RoleRegistry::new("world-roles");
    reg.install_starters("owner", 100);
    let role_name = reg.records()[0].definition.name.clone();
    let agent = AgentId([33_u8; 32]);

    assert_eq!(
        reg.grant("no-such-role", agent, "owner", 101).decision,
        Err(RoleConfigError::UnknownRole)
    );
    let g1 = reg.grant(&role_name, agent, "owner", 102);
    assert!(g1.decision.is_ok());
    assert_eq!(g1.event.kind, EVENT_ROLE_GRANT);
    assert_eq!(
        reg.grant(&role_name, agent, "owner", 103).decision,
        Err(RoleConfigError::AlreadyGranted)
    );
    assert_eq!(reg.list_grants().len(), 1);

    let rev = reg.revoke(&role_name, agent, "owner", 104);
    assert!(rev.decision.is_ok());
    assert_eq!(rev.event.kind, EVENT_ROLE_REVOKE);
    assert_eq!(
        reg.revoke(&role_name, agent, "owner", 105).decision,
        Err(RoleConfigError::UnknownGrant)
    );
}
