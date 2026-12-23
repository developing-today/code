#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Cross-module property-based tests for the `lease_policy/bridges × world_powers
//! × world_agents` seam (`Refs #4403`, `Refs #25105`).

use id_caps::lease_policy::bridges::{
    AGENT_DELEGATION_LEASE_SCOPE_DOMAIN, SESSION_AGREEMENT_LEASE_SCOPE_DOMAIN,
};
use id_caps::world_agents::{ConcurrencyCaps, WorldAgents};
use id_caps::world_powers::{MUTED_TAG, WorldPowers, power_to_change_tag};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

proptest! {
    #[test]
    fn world_powers_bit_validation_lattice_and_wire_names_bijection(
        raw_a in 0_u16..512,
        raw_b in 0_u16..512,
        invalid_high_bits in 1_u16..=127,
    ) {
        let a = WorldPowers::from_bits(raw_a).expect("9-bit mask is valid");
        let b = WorldPowers::from_bits(raw_b).expect("9-bit mask is valid");
        prop_assert_eq!(a.bits(), raw_a);

        // Any bit above bit 8 is rejected fail-closed.
        let bad_bits = (invalid_high_bits << 9) | raw_a;
        prop_assert_eq!(WorldPowers::from_bits(bad_bits), None);

        // Attenuation (intersect) never widens and is commutative/associative/idempotent.
        let inter = a.intersect(b);
        prop_assert_eq!(inter, b.intersect(a));
        prop_assert_eq!(a.intersect(a), a);
        prop_assert!(a.contains(inter));
        prop_assert!(b.contains(inter));
        prop_assert_eq!(a.intersect(WorldPowers::all_recognized()), a);
        prop_assert_eq!(a.intersect(WorldPowers::EMPTY), WorldPowers::EMPTY);

        // Wire names round-trip identically via from_names.
        let names: Vec<&'static str> = a.names().collect();
        prop_assert_eq!(WorldPowers::from_names(names.iter().copied()), Some(a));
        prop_assert_eq!(WorldPowers::from_names(["nonexistent_power"]), None);

        // JSON serde round-trip preserves exact bitset.
        let json = serde_json::to_string(&a).expect("serialize WorldPowers");
        let back: WorldPowers = serde_json::from_str(&json).expect("deserialize WorldPowers");
        prop_assert_eq!(back, a);
    }

    #[test]
    fn world_powers_implied_by_scopes_and_tag_authority_partition(
        tag in "[a-z0-9_-]{1,16}",
        granted_bits in 0_u16..512,
    ) {
        let granted = WorldPowers::from_bits(granted_bits).expect("valid bits");

        // BUILDER implies INSTALL; MODERATOR implies REVOKE | BOOT | MUTE.
        let builder_implied = WorldPowers::implied_by(WorldScopes::BUILDER);
        prop_assert_eq!(builder_implied, WorldPowers::INSTALL);

        let mod_implied = WorldPowers::implied_by(WorldScopes::MODERATOR);
        prop_assert!(mod_implied.contains(WorldPowers::REVOKE));
        prop_assert!(mod_implied.contains(WorldPowers::BOOT));
        prop_assert!(mod_implied.contains(WorldPowers::MUTE));
        prop_assert!(!mod_implied.contains(WorldPowers::INSTALL));

        // effective() is the exact union of implied_by(scopes) and granted.
        let eff = WorldPowers::effective(WorldScopes::MODERATOR, granted);
        prop_assert!(eff.contains(mod_implied));
        prop_assert!(eff.contains(granted));

        // MUTED_TAG requires MUTE; every other tag requires TAG.
        let expected_power = if tag == MUTED_TAG {
            WorldPowers::MUTE
        } else {
            WorldPowers::TAG
        };
        prop_assert_eq!(power_to_change_tag(&tag), expected_power);
    }

    #[test]
    fn concurrency_caps_world_agents_and_lease_bridge_domain_separation(
        world_name in "[a-z]{3,10}",
        role_a in "[a-z]{3,8}",
        role_b in "[a-z]{3,8}",
        cap_a in 0_u32..=100,
        cap_b in 0_u32..=100,
    ) {
        prop_assume!(role_a != role_b);

        // Lease bridge scope domain tags are disjoint and NUL-terminated.
        prop_assert_ne!(
            AGENT_DELEGATION_LEASE_SCOPE_DOMAIN,
            SESSION_AGREEMENT_LEASE_SCOPE_DOMAIN
        );
        prop_assert!(AGENT_DELEGATION_LEASE_SCOPE_DOMAIN.ends_with(b"\0"));
        prop_assert!(SESSION_AGREEMENT_LEASE_SCOPE_DOMAIN.ends_with(b"\0"));

        let caps = ConcurrencyCaps::none()
            .with(role_a.clone(), cap_a)
            .with(role_b.clone(), cap_b);
        prop_assert_eq!(caps.cap(&role_a), Some(cap_a));
        prop_assert_eq!(caps.cap(&role_b), Some(cap_b));
        prop_assert_eq!(caps.cap("uncapped_role"), None);

        let caps_json = serde_json::to_string(&caps).expect("serialize ConcurrencyCaps");
        let caps_back: ConcurrencyCaps =
            serde_json::from_str(&caps_json).expect("deserialize ConcurrencyCaps");
        prop_assert_eq!(&caps_back, &caps);

        let mut agents = WorldAgents::new(world_name.clone(), caps.clone());
        prop_assert_eq!(agents.world(), world_name.as_str());
        prop_assert_eq!(agents.caps(), &caps);

        let updated = ConcurrencyCaps::none().with(role_a.clone(), cap_a.saturating_add(1));
        agents.set_caps(updated.clone());
        prop_assert_eq!(agents.caps(), &updated);
    }
}
