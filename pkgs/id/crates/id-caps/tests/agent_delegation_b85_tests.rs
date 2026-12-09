#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_caps::agent_delegation::{
    AgentId, DEFAULT_LIFETIME_SECS, Delegation, DelegationRefusal, EdgeScopes, MIN_LIFETIME_SECS,
    Role, RoleBinding, verify_join,
};
use id_caps::world_scopes::WorldScopes;

fn key(byte: u8) -> SigningKey {
    SigningKey::from_bytes(&[byte; 32])
}

#[test]
fn role_rejects_out_of_bounds_lifetime_and_checks_world_membership() {
    assert_eq!(
        Role::new(
            "helper",
            WorldScopes::GUEST,
            vec!["w1".to_owned()],
            MIN_LIFETIME_SECS - 1,
        ),
        Err(DelegationRefusal::LifetimeOutOfBounds)
    );

    let role = Role::new(
        "helper",
        WorldScopes::GUEST,
        vec!["w1".to_owned()],
        DEFAULT_LIFETIME_SECS,
    )
    .unwrap();
    assert!(role.applies_to("w1"));
    assert!(!role.applies_to("w2"));
}

#[test]
fn signed_binding_and_delegation_verify_join_and_reject_expiry() {
    let owner = key(1);
    let agent_key = key(2);
    let agent = AgentId::from_verifying_key(&agent_key.verifying_key());
    let role = Role::new(
        "helper",
        WorldScopes::GUEST,
        vec!["w1".to_owned()],
        DEFAULT_LIFETIME_SECS,
    )
    .unwrap();
    let binding = RoleBinding::bind(&owner, "w1", &role, agent).unwrap();
    assert!(binding.verify_signature().is_ok());

    let del = Delegation::issue(&owner, &binding, WorldScopes::JOIN, 1_000, DEFAULT_LIFETIME_SECS)
        .unwrap();
    let grant = verify_join(&binding, Some(&del), "w1", 1_500).expect("valid join");
    assert_eq!(grant.world, "w1");
    assert_eq!(grant.role, "helper");

    assert_eq!(
        verify_join(&binding, Some(&del), "w1", 1_000 + DEFAULT_LIFETIME_SECS + 1),
        Err(DelegationRefusal::Expired)
    );
}

#[test]
fn edge_scopes_rejects_malformed_input() {
    let err = EdgeScopes::parse("not-valid-edge-scopes").unwrap_err();
    assert_eq!(err, DelegationRefusal::BadEdgeScopes);
    assert!(!err.code().is_empty());
}
