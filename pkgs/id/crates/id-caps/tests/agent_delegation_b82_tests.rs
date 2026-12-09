#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_caps::agent_delegation::{
    AgentId, DEFAULT_LIFETIME_SECS, DELEGATION_DEPTH, DelegationRefusal, EdgeScopes,
    MAX_LIFETIME_SECS, MIN_LIFETIME_SECS, Role,
};
use id_caps::world_scopes::WorldScopes;

#[test]
fn delegation_constants_and_agent_id_round_trip() {
    assert_eq!(DEFAULT_LIFETIME_SECS, 3_600);
    assert_eq!(MIN_LIFETIME_SECS, 900);
    assert_eq!(MAX_LIFETIME_SECS, 14_400);
    assert_eq!(DELEGATION_DEPTH, 1);

    let key = SigningKey::from_bytes(&[7u8; 32]);
    let agent = AgentId::from_verifying_key(&key.verifying_key());
    assert_eq!(agent.verifying_key().unwrap(), key.verifying_key());
    assert_eq!(agent.to_hex().len(), 64);
}

#[test]
fn role_enforces_lifetime_bounds_and_world_membership() {
    assert_eq!(
        Role::new("scout", WorldScopes::JOIN, vec!["w1".to_owned()], MIN_LIFETIME_SECS - 1),
        Err(DelegationRefusal::LifetimeOutOfBounds)
    );
    assert_eq!(
        Role::new("scout", WorldScopes::JOIN, vec!["w1".to_owned()], MAX_LIFETIME_SECS + 1),
        Err(DelegationRefusal::LifetimeOutOfBounds)
    );

    let role = Role::new(
        "scout",
        WorldScopes::GUEST,
        vec!["world-a".to_owned(), "world-b".to_owned()],
        DEFAULT_LIFETIME_SECS,
    )
    .unwrap();
    assert!(role.applies_to("world-a"));
    assert!(!role.applies_to("world-c"));
}

#[test]
fn edge_scopes_rejects_empty_and_malformed_strings() {
    assert!(EdgeScopes::parse("").is_err());
    assert!(EdgeScopes::parse("   ").is_err());
}
