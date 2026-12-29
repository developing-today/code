//! Property-based tests for `mcp_attach` and `agent_delegation` invariants.
//!
//! Run tag: `215828z` | Refs #4403, Refs #25105.

use ed25519_dalek::SigningKey;
use id_caps::agent_delegation::{
    AgentId, DELEGATION_DEPTH, Delegation, DelegationRefusal, EdgeScopes, MAX_LIFETIME_SECS,
    MIN_LIFETIME_SECS, Role, RoleBinding, authorize_edge, verify_join, verify_join_audited,
};
use id_caps::mcp_attach::{
    AttachOrigin, McpAttachRegistry, McpDetachRefusal, McpPublicationResolver, McpResolution,
    RemovabilityPolicy,
};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

struct PrefixResolver;

impl McpPublicationResolver for PrefixResolver {
    fn resolve(&self, target: &str) -> McpResolution {
        if target.starts_with("mcp:") {
            McpResolution::Mcp {
                endpoint: format!("https://mcp.invalid/{target}"),
            }
        } else if target.starts_with("plain:") {
            McpResolution::NotMcp
        } else {
            McpResolution::Unresolved {
                reason: "not found".to_owned(),
            }
        }
    }
}

fn arb_origin() -> impl Strategy<Value = AttachOrigin> {
    prop_oneof![
        Just(AttachOrigin::Config),
        Just(AttachOrigin::Flag),
        Just(AttachOrigin::AdminRuntime),
        Just(AttachOrigin::FleetBoot),
    ]
}

fn arb_ident() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,14}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn mcp_attach_policy_and_tick_boundary_invariants(
        origin in arb_origin(),
        allow_remove in any::<bool>(),
        slug in arb_ident(),
    ) {
        let policy = RemovabilityPolicy::default().with(origin, allow_remove);
        prop_assert_eq!(policy.removable(origin), allow_remove);

        let mut reg = McpAttachRegistry::new(policy);
        prop_assert_eq!(reg.removable(origin), allow_remove);
        prop_assert!(!reg.has_staged());

        let target = format!("mcp:{slug}");
        let report = reg.attach(
            [
                target.as_str(),
                "   ",
                "plain:world",
                "missing:node",
            ],
            origin,
            &PrefixResolver,
        );
        prop_assert_eq!(report.staged, vec![target.clone()]);
        prop_assert_eq!(report.invalid.len(), 1);
        prop_assert_eq!(report.not_mcp, vec!["plain:world".to_owned()]);
        prop_assert_eq!(report.unresolved.len(), 1);
        prop_assert!(reg.has_staged());

        // Re-attaching before tick reports already_attached.
        let dup = reg.attach([target.as_str()], origin, &PrefixResolver);
        prop_assert_eq!(dup.already_attached, vec![target.clone()]);

        // Apply staged entries at tick 1.
        let snap1 = reg.begin_tick();
        prop_assert_eq!(snap1.tick, 1);
        prop_assert!(snap1.list_changed);
        prop_assert!(!reg.has_staged());
        prop_assert!(snap1.get(&target).is_some());

        // No-op tick reports list_changed == false.
        let snap2 = reg.begin_tick();
        prop_assert_eq!(snap2.tick, 2);
        prop_assert!(!snap2.list_changed);

        // Detaching an unknown target always returns NotAttached.
        prop_assert_eq!(
            reg.detach("mcp:nonexistent-target"),
            Err(McpDetachRefusal::NotAttached)
        );

        // Detaching the attached target respects the removability policy.
        let detach_res = reg.detach(&target);
        if allow_remove {
            prop_assert_eq!(detach_res, Ok(()));
            let snap3 = reg.begin_tick();
            prop_assert!(snap3.list_changed);
            prop_assert!(snap3.get(&target).is_none());
        } else {
            prop_assert_eq!(detach_res, Err(McpDetachRefusal::NotRemovable { origin }));
        }
    }

    #[test]
    fn agent_delegation_role_binding_and_join_invariants(
        owner_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        agent_seed in any::<[u8; 32]>(),
        world in arb_ident(),
        role_name in arb_ident(),
        now in 1_000_000u64..2_000_000u64,
        lifetime in MIN_LIFETIME_SECS..=MAX_LIFETIME_SECS,
    ) {
        prop_assume!(owner_seed != other_seed);

        let owner_key = SigningKey::from_bytes(&owner_seed);
        let other_key = SigningKey::from_bytes(&other_seed);
        let agent_key = SigningKey::from_bytes(&agent_seed);
        let agent_id = AgentId::from_verifying_key(&agent_key.verifying_key());

        // Lifetime out-of-bounds is always refused.
        prop_assert_eq!(
            Role::new(role_name.clone(), WorldScopes::GUEST, vec![world.clone()], MIN_LIFETIME_SECS - 1),
            Err(DelegationRefusal::LifetimeOutOfBounds)
        );
        prop_assert_eq!(
            Role::new(role_name.clone(), WorldScopes::GUEST, vec![world.clone()], MAX_LIFETIME_SECS + 1),
            Err(DelegationRefusal::LifetimeOutOfBounds)
        );

        let Ok(role) = Role::new(role_name.clone(), WorldScopes::GUEST, vec![world.clone()], lifetime) else {
            return Err(TestCaseError::fail("valid role construction failed"));
        };
        prop_assert!(role.applies_to(&world));

        // Binding to a world not listed on the role is refused.
        prop_assert_eq!(
            RoleBinding::bind(&owner_key, "other-world-not-listed", &role, agent_id),
            Err(DelegationRefusal::RoleNotInWorld)
        );

        let Ok(binding) = RoleBinding::bind(&owner_key, &world, &role, agent_id) else {
            return Err(TestCaseError::fail("valid role binding failed"));
        };
        prop_assert_eq!(binding.verify_signature(), Ok(()));

        // Non-owner cannot issue a delegation for this binding.
        prop_assert_eq!(
            Delegation::issue(&other_key, &binding, WorldScopes::JOIN, now, lifetime),
            Err(DelegationRefusal::NotOwner)
        );

        // Widening beyond the role ceiling is refused.
        prop_assert_eq!(
            Delegation::issue(&owner_key, &binding, WorldScopes::ALL, now, lifetime),
            Err(DelegationRefusal::WidenedBeyondCeiling)
        );

        let Ok(deleg) = Delegation::issue(&owner_key, &binding, WorldScopes::JOIN, now, lifetime) else {
            return Err(TestCaseError::fail("valid delegation issuance failed"));
        };
        prop_assert_eq!(deleg.depth, DELEGATION_DEPTH);

        // Missing delegation refuses join.
        prop_assert_eq!(
            verify_join(&binding, None, &world, now),
            Err(DelegationRefusal::NoDelegation)
        );

        // Valid join succeeds and audited outcome records "granted".
        let (join_res, audit) = verify_join_audited(&binding, Some(&deleg), &world, now);
        prop_assert!(join_res.is_ok());
        prop_assert_eq!(audit.outcome, "granted");
        prop_assert_eq!(audit.proof_ref, Some(deleg.proof_ref()));

        // Join at or after expires_at is refused as Expired.
        prop_assert_eq!(
            verify_join(&binding, Some(&deleg), &world, deleg.expires_at),
            Err(DelegationRefusal::Expired)
        );

        // EdgeScopes round-trip and authorize_edge.
        let scope_str = format!("world:{world} role:{role_name}");
        let Ok(edge) = EdgeScopes::parse(&scope_str) else {
            return Err(TestCaseError::fail("valid edge scope parse failed"));
        };
        prop_assert_eq!(edge.world.as_str(), world.as_str());
        prop_assert_eq!(edge.role.as_str(), role_name.as_str());
        prop_assert!(authorize_edge(&edge, Some(&binding), Some(&deleg), now).is_ok());
        prop_assert_eq!(
            authorize_edge(&edge, None, Some(&deleg), now),
            Err(DelegationRefusal::NoRoleBinding)
        );
    }
}
