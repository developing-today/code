//! Property-based tests for `role_config` and `mcp_attach` invariants.
//!
//! Covers:
//! - `RoleRegistry` starter-role installation, grant/revoke idempotency & refusal codes
//!   (`UnknownRole`, `AlreadyGranted`, `UnknownGrant`), and monotonically appended audit events.
//! - `RoleDefinition::lifetime_within_bounds` boundary checks across starter roles.
//! - `McpAttachRegistry` staging, tick application (`begin_tick`), `list_changed` edge detection,
//!   and `RemovabilityPolicy` enforcement on `detach` (`NotAttached`, `NotRemovable`).

use id_caps::agent_delegation::AgentId;
use id_caps::mcp_attach::{
    AttachOrigin, McpAttachRegistry, McpDetachRefusal, McpPublicationResolver, McpResolution,
    RemovabilityPolicy,
};
use id_caps::role_config::{RoleConfigError, RoleRegistry, starter_roles};
use proptest::prelude::*;

struct StaticMcpResolver;

impl McpPublicationResolver for StaticMcpResolver {
    fn resolve(&self, target: &str) -> McpResolution {
        McpResolution::Mcp {
            endpoint: format!("https://mcp.example/{target}"),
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

proptest! {
    #[test]
    fn role_registry_grant_duplicate_and_revoke_lifecycle(
        world_id in "[a-z][a-z0-9-]{2,14}",
        agent_seed in any::<u8>(),
        now in 1_000_u64..=10_000_000_u64,
    ) {
        let mut reg = RoleRegistry::new(world_id.clone());
        prop_assert_eq!(reg.world(), world_id.as_str());
        let installed = reg.install_starters("owner", now);
        prop_assert!(!installed.is_empty());
        for outcome in &installed {
            prop_assert!(outcome.decision.is_ok());
        }

        let Some(first_role) = starter_roles().into_iter().next() else {
            return Err(TestCaseError::fail("starter_roles unexpectedly empty"));
        };
        let role_name = first_role.name.clone();
        let agent = AgentId([agent_seed; 32]);

        // First grant succeeds; second grant fails with AlreadyGranted.
        let g1 = reg.grant(&role_name, agent, "owner", now + 1);
        prop_assert!(g1.decision.is_ok());
        let g2 = reg.grant(&role_name, agent, "owner", now + 2);
        prop_assert_eq!(g2.decision, Err(RoleConfigError::AlreadyGranted));
        prop_assert_eq!(reg.list_grants().len(), 1);

        // Revoking removes grant; second revoke fails with UnknownGrant.
        let r1 = reg.revoke(&role_name, agent, "owner", now + 3);
        prop_assert!(r1.decision.is_ok());
        prop_assert!(reg.list_grants().is_empty());
        let r2 = reg.revoke(&role_name, agent, "owner", now + 4);
        prop_assert_eq!(r2.decision, Err(RoleConfigError::UnknownGrant));

        // Granting an unknown role fails with UnknownRole.
        let unknown = reg.grant("nonexistent_role_xyz", agent, "owner", now + 5);
        prop_assert_eq!(unknown.decision, Err(RoleConfigError::UnknownRole));
        prop_assert!(reg.events().len() >= installed.len() + 5);
    }

    #[test]
    fn starter_role_lifetime_bounds_accept_endpoints_and_reject_outside(
        secs in any::<u64>(),
    ) {
        for role in starter_roles() {
            prop_assert!(role.validate().is_ok());
            let expected = secs >= role.lifetime_min_secs && secs <= role.lifetime_max_secs;
            prop_assert_eq!(role.lifetime_within_bounds(secs), expected);
        }
    }

    #[test]
    fn mcp_attach_staging_tick_and_removability_policy(
        target in "[a-z][a-z0-9_-]{2,16}",
        origin in arb_origin(),
        allow_remove in any::<bool>(),
    ) {
        let policy = RemovabilityPolicy::default().with(origin, allow_remove);
        prop_assert_eq!(policy.removable(origin), allow_remove);
        let mut reg = McpAttachRegistry::new(policy);
        prop_assert!(!reg.has_staged());

        // Detaching an unattached target always returns NotAttached.
        prop_assert_eq!(reg.detach(&target), Err(McpDetachRefusal::NotAttached));

        let report = reg.attach([target.as_str()], origin, &StaticMcpResolver);
        prop_assert_eq!(report.staged, vec![target.clone()]);
        prop_assert!(reg.has_staged());

        // Applying tick publishes entry with list_changed = true.
        let snap1 = reg.begin_tick();
        prop_assert!(snap1.list_changed);
        prop_assert!(snap1.get(&target).is_some());
        prop_assert!(!reg.has_staged());

        // Second tick with no mutations sets list_changed = false.
        let snap2 = reg.begin_tick();
        prop_assert!(!snap2.list_changed);

        // Detach respects RemovabilityPolicy for the entry's origin.
        let detach_res = reg.detach(&target);
        if allow_remove {
            prop_assert!(detach_res.is_ok());
            let snap3 = reg.begin_tick();
            prop_assert!(snap3.list_changed);
            prop_assert!(snap3.get(&target).is_none());
        } else {
            prop_assert_eq!(
                detach_res,
                Err(McpDetachRefusal::NotRemovable { origin })
            );
        }
    }
}
