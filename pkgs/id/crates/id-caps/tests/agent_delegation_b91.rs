#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_caps::agent_delegation::{
    AgentId, DEFAULT_LIFETIME_SECS, Delegation, DelegationRefusal, EdgeScopes, MAX_LIFETIME_SECS,
    MIN_LIFETIME_SECS, Role, RoleBinding,
};
use id_caps::world_scopes::WorldScopes;

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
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
        WorldScopes::JOIN.union(WorldScopes::CHAT),
        vec!["w1".to_owned()],
        DEFAULT_LIFETIME_SECS,
    )
    .expect("valid role");
    assert!(role.applies_to("w1"));
    assert!(!role.applies_to("w2"));
}

#[test]
fn delegation_issue_and_renew_enforce_owner_and_ceiling() {
    let owner = key(61);
    let other = key(62);
    let agent_key = key(63);
    let agent = AgentId::from_verifying_key(&agent_key.verifying_key());

    let role = Role::new(
        "helper",
        WorldScopes::JOIN.union(WorldScopes::CHAT),
        vec!["world-a".to_owned()],
        DEFAULT_LIFETIME_SECS,
    )
    .expect("role");
    let binding = RoleBinding::bind(&owner, "world-a", &role, agent).expect("bind");
    assert!(binding.verify_signature().is_ok());

    assert_eq!(
        Delegation::issue(&other, &binding, WorldScopes::JOIN, 1_000, DEFAULT_LIFETIME_SECS),
        Err(DelegationRefusal::NotOwner)
    );
    assert_eq!(
        Delegation::issue(
            &owner,
            &binding,
            WorldScopes::JOIN.union(WorldScopes::INPUT),
            1_000,
            DEFAULT_LIFETIME_SECS
        ),
        Err(DelegationRefusal::WidenedBeyondCeiling)
    );

    let del = Delegation::issue(&owner, &binding, WorldScopes::JOIN, 1_000, DEFAULT_LIFETIME_SECS)
        .expect("issue");
    assert!(!del.proof_ref().is_empty());
    assert_eq!(
        del.renew(&binding, &agent_key, 2_000, DEFAULT_LIFETIME_SECS),
        Err(DelegationRefusal::NotOwner)
    );
    let renewed = del
        .renew(&binding, &owner, 2_000, DEFAULT_LIFETIME_SECS)
        .expect("owner renew");
    assert_eq!(renewed.issued_at, 2_000);
}

#[test]
fn edge_scopes_parse_valid_and_reject_malformed() {
    let parsed = EdgeScopes::parse("world:w1 role:helper").expect("valid edge scopes");
    assert_eq!(parsed.world, "w1");
    assert_eq!(parsed.role, "helper");

    for bad in ["", "world:w1", "role:helper", "world: role:helper", "world:w1 extra:1"] {
        assert_eq!(EdgeScopes::parse(bad), Err(DelegationRefusal::BadEdgeScopes));
    }
}
