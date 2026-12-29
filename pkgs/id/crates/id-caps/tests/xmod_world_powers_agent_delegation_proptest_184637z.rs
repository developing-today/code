//! Cross-module property-based tests for [`id_caps::world_powers`] and
//! [`id_caps::agent_delegation`].
//!
//! Verifies `WorldPowers` bitmask/name round-trips, set algebra, and
//! scope-implied effective powers alongside `Role`, `RoleBinding`,
//! `Delegation`, `verify_join`, and `EdgeScopes` invariants.

use ed25519_dalek::SigningKey;
use id_caps::agent_delegation::{
    AgentId, DELEGATION_DEPTH, Delegation, DelegationRefusal, EdgeScopes, MAX_LIFETIME_SECS,
    MIN_LIFETIME_SECS, Role, RoleBinding, verify_join,
};
use id_caps::world_powers::{MUTED_TAG, WorldPowers, power_to_change_tag};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn powers_strategy() -> impl Strategy<Value = WorldPowers> {
    (0u16..=WorldPowers::all_recognized().bits())
        .prop_filter_map("valid WorldPowers bits", WorldPowers::from_bits)
}

fn scopes_strategy() -> impl Strategy<Value = WorldScopes> {
    prop_oneof![
        Just(WorldScopes::EMPTY),
        Just(WorldScopes::HISTORY),
        Just(WorldScopes::CHAT),
        Just(WorldScopes::INPUT),
        Just(WorldScopes::BUILDER),
        Just(WorldScopes::MODERATOR),
    ]
}

proptest! {
    #[test]
    fn world_powers_bitmask_names_and_set_algebra_roundtrip(
        a in powers_strategy(),
        b in powers_strategy(),
        tag in "[a-z][a-z0-9_-]{0,12}",
    ) {
        prop_assert_eq!(WorldPowers::from_bits(a.bits()), Some(a));
        let collected: Vec<&'static str> = a.names().collect();
        prop_assert_eq!(collected.len() as u32, a.count());
        prop_assert_eq!(WorldPowers::from_names(collected), Some(a));

        // Lattice / set laws.
        let u = a.union(b);
        let i = a.intersect(b);
        let d = a.difference(b);
        prop_assert!(u.contains(a));
        prop_assert!(u.contains(b));
        prop_assert!(a.contains(i));
        prop_assert!(b.contains(i));
        prop_assert!(d.intersect(b).is_empty());
        prop_assert_eq!(d.union(i), a);

        // Tag-change power rule.
        if tag == MUTED_TAG {
            prop_assert_eq!(power_to_change_tag(&tag), WorldPowers::MUTE);
        } else {
            prop_assert_eq!(power_to_change_tag(&tag), WorldPowers::TAG);
        }
    }

    #[test]
    fn delegated_join_grant_and_effective_powers_monotonicity(
        owner_seed in prop::array::uniform32(any::<u8>()),
        agent_seed in prop::array::uniform32(any::<u8>()),
        ceiling in scopes_strategy(),
        granted_powers in powers_strategy(),
        lifetime in MIN_LIFETIME_SECS..=MAX_LIFETIME_SECS,
        now in 1_000_000u64..=2_000_000_000u64,
        world in "[a-z][a-z0-9_-]{1,12}",
        role_name in "[a-z][a-z0-9_-]{1,12}",
    ) {
        let owner_key = SigningKey::from_bytes(&owner_seed);
        let agent_key = SigningKey::from_bytes(&agent_seed);
        let agent = AgentId::from_verifying_key(&agent_key.verifying_key());
        prop_assert!(agent.verifying_key().is_ok());

        let role = Role::new(role_name.clone(), ceiling, vec![world.clone()], lifetime);
        prop_assert!(role.is_ok());
        if let Ok(role) = role {
            prop_assert!(role.applies_to(&world));

            let binding = RoleBinding::bind(&owner_key, &world, &role, agent);
            prop_assert!(binding.is_ok());
            if let Ok(binding) = binding {
                prop_assert!(binding.verify_signature().is_ok());

                let delegation = Delegation::issue(&owner_key, &binding, ceiling, now, lifetime);
                prop_assert!(delegation.is_ok());
                if let Ok(delegation) = delegation {
                    prop_assert_eq!(delegation.depth, DELEGATION_DEPTH);

                    // Valid join before expiry succeeds and bounds effective powers.
                    let joined = verify_join(&binding, Some(&delegation), &world, now);
                    prop_assert!(joined.is_ok());
                    if let Ok(grant) = joined {
                        prop_assert_eq!(grant.scopes, ceiling);
                        let implied = WorldPowers::implied_by(grant.scopes);
                        let effective = WorldPowers::effective(grant.scopes, granted_powers);
                        prop_assert!(effective.contains(implied));
                        prop_assert!(effective.contains(granted_powers));
                    }

                    // At or past expiry, join must fail closed with Expired.
                    let expired = verify_join(
                        &binding,
                        Some(&delegation),
                        &world,
                        delegation.expires_at,
                    );
                    prop_assert_eq!(expired, Err(DelegationRefusal::Expired));

                    // Missing delegation fails closed with NoDelegation.
                    let missing = verify_join(&binding, None, &world, now);
                    prop_assert_eq!(missing, Err(DelegationRefusal::NoDelegation));
                }
            }
        }
    }

    #[test]
    fn role_lifetime_out_of_bounds_and_edge_scopes_parsing(
        too_short in 0u64..MIN_LIFETIME_SECS,
        too_long in (MAX_LIFETIME_SECS + 1)..=(MAX_LIFETIME_SECS + 10_000),
        world in "[a-z][a-z0-9_-]{1,10}",
        role in "[a-z][a-z0-9_-]{1,10}",
    ) {
        prop_assert_eq!(
            Role::new("r", WorldScopes::HISTORY, vec![world.clone()], too_short),
            Err(DelegationRefusal::LifetimeOutOfBounds)
        );
        prop_assert_eq!(
            Role::new("r", WorldScopes::HISTORY, vec![world.clone()], too_long),
            Err(DelegationRefusal::LifetimeOutOfBounds)
        );

        let scope_str = format!("world:{world} role:{role}");
        let parsed = EdgeScopes::parse(&scope_str);
        prop_assert_eq!(parsed, Ok(EdgeScopes { world, role }));
    }
}
