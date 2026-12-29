#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_caps::agent_delegation::{
    AgentId, DEFAULT_LIFETIME_SECS, DELEGATION_DEPTH, Delegation, DelegationRefusal, EdgeScopes,
    Role, RoleBinding, authorize_edge, verify_join, verify_join_audited,
};
use id_caps::world_scopes::WorldScopes;

#[test]
fn full_delegation_binding_verify_join_and_renewal() {
    let owner_key = SigningKey::from_bytes(&[11_u8; 32]);
    let agent_key = SigningKey::from_bytes(&[22_u8; 32]);
    let agent_id = AgentId::from_verifying_key(&agent_key.verifying_key());
    assert_eq!(agent_id.verifying_key().unwrap(), agent_key.verifying_key());
    assert_eq!(agent_id.to_hex().len(), 64);

    let role = Role::new(
        "helper",
        WorldScopes::GUEST,
        vec!["world-1".to_owned()],
        DEFAULT_LIFETIME_SECS,
    )
    .unwrap();
    assert!(role.applies_to("world-1"));
    assert!(!role.applies_to("world-2"));

    let binding = RoleBinding::bind(&owner_key, "world-1", &role, agent_id).unwrap();
    binding.verify_signature().unwrap();

    let del = Delegation::issue(
        &owner_key,
        &binding,
        WorldScopes::JOIN.union(WorldScopes::CHAT),
        1_000,
        DEFAULT_LIFETIME_SECS,
    )
    .unwrap();
    assert_eq!(del.depth, DELEGATION_DEPTH);
    assert!(!del.proof_ref().is_empty());

    let grant = verify_join(&binding, Some(&del), "world-1", 1_500).unwrap();
    assert_eq!(grant.world, "world-1");
    assert_eq!(grant.role, "helper");

    let (res, audit) = verify_join_audited(&binding, Some(&del), "world-1", 5_000);
    assert_eq!(res.unwrap_err(), DelegationRefusal::Expired);
    assert_eq!(audit.world, "world-1");

    let renewed = del
        .renew(&binding, &owner_key, 2_000, DEFAULT_LIFETIME_SECS)
        .unwrap();
    assert!(verify_join(&binding, Some(&renewed), "world-1", 2_500).is_ok());
}

#[test]
fn edge_scopes_parse_and_authorize_edge() {
    let edge = EdgeScopes::parse("world:world-1 role:helper").unwrap();
    assert_eq!(edge.world, "world-1");
    assert_eq!(edge.role, "helper");
    assert!(EdgeScopes::parse("invalid").is_err());

    // authorize_edge checks the role binding first (agent_delegation.rs):
    // with neither binding nor delegation, the refusal is NoRoleBinding.
    assert_eq!(
        authorize_edge(&edge, None, None, 1_000).unwrap_err(),
        DelegationRefusal::NoRoleBinding
    );
}
