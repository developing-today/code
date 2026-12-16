#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_caps::agent_delegation::{
    AgentId, DEFAULT_LIFETIME_SECS, DELEGATION_DEPTH, Delegation, DelegationRefusal,
    MAX_LIFETIME_SECS, MIN_LIFETIME_SECS, Role, RoleBinding, verify_join,
};
use id_caps::world_scopes::WorldScopes;

fn key_from_byte(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

#[test]
fn role_lifetime_bounds_and_world_membership() {
    assert_eq!(
        Role::new(
            "worker",
            WorldScopes::JOIN,
            vec!["w1".to_owned()],
            MIN_LIFETIME_SECS - 1
        ),
        Err(DelegationRefusal::LifetimeOutOfBounds)
    );
    assert_eq!(
        Role::new(
            "worker",
            WorldScopes::JOIN,
            vec!["w1".to_owned()],
            MAX_LIFETIME_SECS + 1
        ),
        Err(DelegationRefusal::LifetimeOutOfBounds)
    );
    let role = Role::new(
        "worker",
        WorldScopes::JOIN.union(WorldScopes::CHAT),
        vec!["w1".to_owned()],
        DEFAULT_LIFETIME_SECS,
    )
    .unwrap();
    assert!(role.applies_to("w1"));
    assert!(!role.applies_to("w2"));
}

#[test]
fn bind_issue_renew_and_verify_join_succeed_for_owner() {
    let owner = key_from_byte(11);
    let agent_key = key_from_byte(22);
    let agent = AgentId::from_verifying_key(&agent_key.verifying_key());
    let role = Role::new(
        "helper",
        WorldScopes::JOIN.union(WorldScopes::CHAT),
        vec!["world-a".to_owned()],
        DEFAULT_LIFETIME_SECS,
    )
    .unwrap();

    let binding = RoleBinding::bind(&owner, "world-a", &role, agent).unwrap();
    assert!(binding.verify_signature().is_ok());

    let delegation = Delegation::issue(&owner, &binding, WorldScopes::JOIN, 1_000, 1_800).unwrap();
    assert_eq!(delegation.depth, DELEGATION_DEPTH);

    let grant = verify_join(&binding, Some(&delegation), "world-a", 1_500).unwrap();
    assert_eq!(grant.world, "world-a");
    assert_eq!(grant.role, "helper");
    assert_eq!(grant.proof_ref, delegation.proof_ref());

    let renewed = delegation.renew(&binding, &owner, 2_000, 1_800).unwrap();
    assert!(verify_join(&binding, Some(&renewed), "world-a", 2_500).is_ok());
}

#[test]
fn verify_join_refuses_missing_expired_widened_and_redelegated_chains() {
    let owner = key_from_byte(33);
    let other = key_from_byte(44);
    let agent = AgentId::from_verifying_key(&key_from_byte(55).verifying_key());
    let role = Role::new("reader", WorldScopes::JOIN, vec!["w1".to_owned()], 1_800).unwrap();

    assert_eq!(
        RoleBinding::bind(&owner, "w2", &role, agent),
        Err(DelegationRefusal::RoleNotInWorld)
    );
    let binding = RoleBinding::bind(&owner, "w1", &role, agent).unwrap();

    assert_eq!(
        Delegation::issue(&other, &binding, WorldScopes::JOIN, 100, 1_800),
        Err(DelegationRefusal::NotOwner)
    );
    assert_eq!(
        Delegation::issue(&owner, &binding, WorldScopes::CHAT, 100, 1_800),
        Err(DelegationRefusal::WidenedBeyondCeiling)
    );

    assert_eq!(
        verify_join(&binding, None, "w1", 100),
        Err(DelegationRefusal::NoDelegation)
    );

    let mut del = Delegation::issue(&owner, &binding, WorldScopes::JOIN, 100, 1_800).unwrap();
    assert_eq!(
        verify_join(&binding, Some(&del), "w1", 1_900),
        Err(DelegationRefusal::Expired)
    );
    del.depth = 2;
    assert_eq!(
        verify_join(&binding, Some(&del), "w1", 200),
        Err(DelegationRefusal::Redelegated)
    );
}
