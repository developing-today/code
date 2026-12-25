#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_caps::agent_delegation::AgentId;
use id_caps::role_config::{
    ROLE_CONFIG_SCHEMA_VERSION, RoleConfigError, RoleRegistry, starter_roles,
};

#[test]
fn starter_roles_validate_and_registry_manages_grants() {
    assert_eq!(ROLE_CONFIG_SCHEMA_VERSION, 1);
    let starters = starter_roles();
    assert!(!starters.is_empty());
    for role in &starters {
        role.validate().unwrap();
        assert!(role.lifetime_within_bounds(role.lifetime_min_secs));
        assert!(role.lifetime_within_bounds(role.lifetime_max_secs));
    }

    let mut reg = RoleRegistry::new("studio");
    assert_eq!(reg.world(), "studio");
    let outcomes = reg.install_starters("owner", 100);
    assert_eq!(outcomes.len(), starters.len());
    assert_eq!(reg.records().len(), starters.len());

    let role_name = starters[0].name.clone();
    let agent = AgentId([3_u8; 32]);
    assert!(reg.grant(&role_name, agent, "owner", 101).decision.is_ok());
    assert_eq!(reg.list_grants().len(), 1);

    let dup = reg.grant(&role_name, agent, "owner", 102);
    assert_eq!(dup.decision, Err(RoleConfigError::AlreadyGranted));

    assert!(reg.revoke(&role_name, agent, "owner", 103).decision.is_ok());
    assert!(reg.list_grants().is_empty());
    assert!(!reg.events().is_empty());
}
