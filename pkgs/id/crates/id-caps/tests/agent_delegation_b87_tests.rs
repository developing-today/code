#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_caps::agent_delegation::{
    AgentId, DEFAULT_LIFETIME_SECS, DELEGATION_DEPTH, DelegationRefusal, MAX_LIFETIME_SECS,
    MIN_LIFETIME_SECS, Role,
};
use id_caps::world_scopes::WorldScopes;

#[test]
fn agent_id_roundtrips_verifying_key_and_hex() {
    let signing = SigningKey::from_bytes(&[7u8; 32]);
    let verifying = signing.verifying_key();
    let agent = AgentId::from_verifying_key(&verifying);

    assert_eq!(agent.verifying_key().unwrap(), verifying);
    let hex = agent.to_hex();
    assert_eq!(hex.len(), 64);
    assert!(hex.chars().all(|c| c.is_ascii_hexdigit()));
}

#[test]
fn role_validates_lifetime_bounds_and_world_scoping() {
    assert_eq!(DELEGATION_DEPTH, 1);
    assert!(MIN_LIFETIME_SECS <= DEFAULT_LIFETIME_SECS);
    assert!(DEFAULT_LIFETIME_SECS <= MAX_LIFETIME_SECS);

    let role = Role::new(
        "helper",
        WorldScopes::GUEST,
        vec!["world-a".to_string(), "world-b".to_string()],
        DEFAULT_LIFETIME_SECS,
    )
    .unwrap();
    assert!(role.applies_to("world-a"));
    assert!(role.applies_to("world-b"));
    assert!(!role.applies_to("world-c"));
}

#[test]
fn role_rejects_out_of_bounds_lifetimes() {
    let too_short = Role::new(
        "short",
        WorldScopes::JOIN,
        vec!["w".to_string()],
        MIN_LIFETIME_SECS - 1,
    );
    assert_eq!(too_short.unwrap_err(), DelegationRefusal::LifetimeOutOfBounds);

    let too_long = Role::new(
        "long",
        WorldScopes::JOIN,
        vec!["w".to_string()],
        MAX_LIFETIME_SECS + 1,
    );
    assert_eq!(too_long.unwrap_err(), DelegationRefusal::LifetimeOutOfBounds);
}
