#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::agent_delegation::AgentId;
use id_caps::role_config::{
    EVENT_ROLE_GRANT, EVENT_ROLE_REVOKE, RoleConfigError, RoleRegistry, starter_roles,
};

#[test]
fn starter_roles_validate_and_install_into_registry() {
    let starters = starter_roles();
    assert!(!starters.is_empty());
    for role in &starters {
        assert!(role.validate().is_ok());
    }

    let mut reg = RoleRegistry::new("world-roles");
    let outcomes = reg.install_starters("owner", 1_000);
    assert_eq!(outcomes.len(), starters.len());
    assert!(outcomes.iter().all(|o| o.decision.is_ok()));
    assert_eq!(reg.records().len(), starters.len());
}

#[test]
fn grant_and_revoke_enforce_duplicate_and_unknown_checks() {
    let mut reg = RoleRegistry::new("world-roles");
    reg.install_starters("owner", 1_000);
    let role_name = reg.records()[0].definition.name.clone();
    let agent = AgentId([4u8; 32]);

    let granted = reg.grant(&role_name, agent, "owner", 1_010);
    assert!(granted.decision.is_ok());
    assert_eq!(granted.event.kind, EVENT_ROLE_GRANT);

    let dup = reg.grant(&role_name, agent, "owner", 1_011);
    assert_eq!(dup.decision.unwrap_err(), RoleConfigError::AlreadyGranted);

    let revoked = reg.revoke(&role_name, agent, "owner", 1_012);
    assert!(revoked.decision.is_ok());
    assert_eq!(revoked.event.kind, EVENT_ROLE_REVOKE);

    let missing = reg.revoke(&role_name, agent, "owner", 1_013);
    assert_eq!(missing.decision.unwrap_err(), RoleConfigError::UnknownGrant);
}

#[test]
fn upsert_rejects_empty_role_name() {
    let mut reg = RoleRegistry::new("world-roles");
    let mut bad = starter_roles().into_iter().next().unwrap();
    bad.name = String::new();
    let out = reg.upsert(bad, "owner", 1_000);
    assert_eq!(out.decision.unwrap_err(), RoleConfigError::BadName);
}
