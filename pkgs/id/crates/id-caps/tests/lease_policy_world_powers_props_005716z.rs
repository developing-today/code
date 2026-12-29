//! Property-based tests for `lease_policy` and `world_powers` invariants.
//!
//! Telemetry:
//! - Active Model: Gemini (generic runtime name)
//! - Run Timestamp: 2026-12-28T00:57:16Z / 2026-12-27T18:57:16-06:00
//! - Seed: Gemini|2026-12-28T00:57:16Z|2026-12-27T18:57:16-06:00
//! - Refs #4403, Refs #25105

use id_caps::lease_policy::{
    DomainLeasePolicy, LeasePolicyError, MAX_POLICY_BATCH_SIZE,
    MAX_POLICY_RENEWAL_DELEGATION_DEPTH, MAX_POLICY_TTL_MS, OwnershipScope, PolicyViolation,
};
use id_caps::world_powers::{MUTED_TAG, WorldPowers, power_to_change_tag};
use id_core::jini_lease::LeaseDomain;
use proptest::prelude::*;

fn lease_domain_strategy() -> impl Strategy<Value = LeaseDomain> {
    prop_oneof![
        Just(LeaseDomain::Capability),
        Just(LeaseDomain::GrantHold),
        Just(LeaseDomain::WorldSession),
        Just(LeaseDomain::WriteEpoch),
        Just(LeaseDomain::NamespaceReg),
    ]
}

proptest! {
    #[test]
    fn lease_policy_ownership_scope_bijection_and_domain_policy_bounds(
        domain in lease_domain_strategy(),
        margin in 1u64..=10_000u64,
        min_extra in 1u64..=20_000u64,
        default_extra in 0u64..=20_000u64,
        max_extra in 0u64..=20_000u64,
        depth in 0u8..=MAX_POLICY_RENEWAL_DELEGATION_DEPTH,
        batch_size in 1usize..=MAX_POLICY_BATCH_SIZE,
    ) {
        // Bijection between LeaseDomain and lease-eligible OwnershipScope.
        let scope = OwnershipScope::from_lease_domain(domain);
        prop_assert!(scope.is_lease_eligible());
        prop_assert!(!scope.is_local_non_expiring());
        prop_assert_eq!(scope.lease_domain(), Some(domain));
        prop_assert_eq!(scope.require_lease_domain(), Ok(domain));

        // Local ownership scopes never expire and fail closed.
        for local in [OwnershipScope::LocalOwner, OwnershipScope::LocalPetname] {
            prop_assert!(local.is_local_non_expiring());
            prop_assert!(!local.is_lease_eligible());
            prop_assert_eq!(local.lease_domain(), None);
            prop_assert_eq!(
                local.require_lease_domain(),
                Err(LeasePolicyError::LocalOwnershipCannotExpire { scope: local })
            );
        }

        let min_ttl = margin + min_extra;
        let default_ttl = min_ttl + default_extra;
        let max_ttl = (default_ttl + max_extra).min(MAX_POLICY_TTL_MS);
        let default_ttl = default_ttl.min(max_ttl);
        let min_ttl = min_ttl.min(default_ttl);
        let margin = margin.min(min_ttl.saturating_sub(1)).max(1);

        if margin < min_ttl {
            let policy = DomainLeasePolicy {
                min_ttl_ms: min_ttl,
                default_ttl_ms: default_ttl,
                max_ttl_ms: max_ttl,
                min_renewal_margin_ms: margin,
                max_renewal_delegation_depth: depth,
                max_batch_size: batch_size,
            };
            prop_assert_eq!(policy.validate(domain), Ok(()));
            prop_assert_eq!(policy.allows_renewal_delegation(), depth > 0);
            prop_assert!(policy.is_within_renewal_window(margin));
            prop_assert!(!policy.is_within_renewal_window(margin + 1));
            prop_assert_eq!(policy.recommended_renew_after_ms(default_ttl), default_ttl - margin);

            let bad_zero_min = DomainLeasePolicy { min_ttl_ms: 0, ..policy };
            prop_assert_eq!(
                bad_zero_min.validate(domain),
                Err(LeasePolicyError::InvalidPolicy {
                    domain,
                    violation: PolicyViolation::ZeroMinTtl,
                })
            );

            let bad_zero_batch = DomainLeasePolicy { max_batch_size: 0, ..policy };
            prop_assert_eq!(
                bad_zero_batch.validate(domain),
                Err(LeasePolicyError::InvalidPolicy {
                    domain,
                    violation: PolicyViolation::ZeroBatchSize,
                })
            );
        }
    }

    #[test]
    fn world_powers_boolean_lattice_wire_round_trip_and_tag_guard(
        raw_a in 0u16..=0x01ffu16,
        raw_b in 0u16..=0x01ffu16,
        high_bit in 9u32..16u32,
        tag in "[a-z0-9_-]{1,16}",
    ) {
        let a = WorldPowers::from_bits(raw_a)
            .ok_or_else(|| TestCaseError::fail("valid 9-bit mask rejected"))?;
        let b = WorldPowers::from_bits(raw_b)
            .ok_or_else(|| TestCaseError::fail("valid 9-bit mask rejected"))?;

        // Unknown high bits fail closed.
        prop_assert_eq!(WorldPowers::from_bits(raw_a | (1u16 << high_bit)), None);

        // Boolean algebra & attenuation laws.
        prop_assert_eq!(a.union(b), b.union(a));
        prop_assert_eq!(a.intersect(b), b.intersect(a));
        prop_assert!(a.union(b).contains(a));
        prop_assert!(a.union(b).contains(b));
        prop_assert!(a.contains(a.intersect(b)));
        prop_assert_eq!(a.difference(b).intersect(b), WorldPowers::EMPTY);
        prop_assert_eq!(a.difference(b).union(a.intersect(b)), a);
        prop_assert_eq!(a.count(), raw_a.count_ones());
        prop_assert_eq!(a.is_empty(), raw_a == 0);

        // Wire name round-trip.
        let names: Vec<&'static str> = a.names().collect();
        prop_assert_eq!(WorldPowers::from_names(names.iter().copied()), Some(a));
        prop_assert_eq!(WorldPowers::from_name("unknown.power.xyz"), None);

        // Tag change power guard.
        prop_assert_eq!(power_to_change_tag(MUTED_TAG), WorldPowers::MUTE);
        if tag != MUTED_TAG {
            prop_assert_eq!(power_to_change_tag(&tag), WorldPowers::TAG);
        }
    }
}
