//! Property-based integration tests for `id_caps::lease_policy`.
//!
//! Run tag: `115502z` (`Gemini`, `2027-01-01T11:55:02Z` / `2027-01-01T05:55:02-06:00`).

use id_caps::lease_policy::{
    DomainLeasePolicy, LeasePolicyError, LeasePolicyTable, MAX_POLICY_BATCH_SIZE,
    MAX_POLICY_RENEWAL_DELEGATION_DEPTH, MAX_POLICY_TTL_MS, OwnershipScope,
};
use proptest::prelude::*;

fn any_scope() -> impl Strategy<Value = OwnershipScope> {
    prop::sample::select(OwnershipScope::ALL.to_vec())
}

fn any_lease_eligible_scope() -> impl Strategy<Value = OwnershipScope> {
    any_scope().prop_filter("must be lease-eligible", |s| s.is_lease_eligible())
}

fn any_local_scope() -> impl Strategy<Value = OwnershipScope> {
    any_scope().prop_filter("must be local non-expiring", |s| s.is_local_non_expiring())
}

fn valid_domain_policy() -> impl Strategy<Value = DomainLeasePolicy> {
    (
        2u64..=1_000u64,
        0u64..=5_000u64,
        0u64..=10_000u64,
        0u8..=MAX_POLICY_RENEWAL_DELEGATION_DEPTH,
        1usize..=MAX_POLICY_BATCH_SIZE,
    )
        .prop_map(|(min_ttl_ms, default_delta, max_delta, depth, max_batch_size)| {
            let default_ttl_ms = min_ttl_ms.saturating_add(default_delta).min(MAX_POLICY_TTL_MS);
            let max_ttl_ms = default_ttl_ms.saturating_add(max_delta).min(MAX_POLICY_TTL_MS);
            let min_renewal_margin_ms = (min_ttl_ms / 2).max(1);
            DomainLeasePolicy {
                min_ttl_ms,
                default_ttl_ms,
                max_ttl_ms,
                min_renewal_margin_ms,
                max_renewal_delegation_depth: depth,
                max_batch_size,
            }
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn ownership_scope_local_and_lease_eligible_partition_all(scope in any_scope()) {
        prop_assert_ne!(scope.is_local_non_expiring(), scope.is_lease_eligible());
        prop_assert!(!scope.as_str().is_empty());
        if let Some(domain) = scope.lease_domain() {
            prop_assert!(scope.is_lease_eligible());
            prop_assert_eq!(OwnershipScope::from_lease_domain(domain), scope);
            let required = scope.require_lease_domain()
                .map_err(|e| TestCaseError::fail(format!("unexpected error: {e}")))?;
            prop_assert_eq!(required, domain);
        } else {
            prop_assert!(scope.is_local_non_expiring());
            prop_assert!(scope.require_lease_domain().is_err());
        }
    }

    #[test]
    fn default_policy_table_validates_and_maps_every_eligible_scope(
        scope in any_lease_eligible_scope(),
    ) {
        let table = LeasePolicyTable::default_policy();
        table.validate()
            .map_err(|e| TestCaseError::fail(format!("default policy invalid: {e}")))?;
        let domain = scope.require_lease_domain()
            .map_err(|e| TestCaseError::fail(format!("missing domain: {e}")))?;
        let by_scope = table.policy_for_scope(scope)
            .map_err(|e| TestCaseError::fail(format!("policy_for_scope failed: {e}")))?;
        let by_domain = table.policy_for_domain(domain);
        prop_assert_eq!(by_scope, by_domain);
    }

    #[test]
    fn valid_generated_policy_passes_validation_and_helpers_never_panic(
        scope in any_lease_eligible_scope(),
        policy in valid_domain_policy(),
        granted_ttl_ms in any::<u64>(),
        remaining_ms in any::<u64>(),
    ) {
        let domain = scope.require_lease_domain()
            .map_err(|e| TestCaseError::fail(format!("missing domain: {e}")))?;
        policy.validate(domain)
            .map_err(|e| TestCaseError::fail(format!("valid policy rejected: {e}")))?;
        let renew_after = policy.recommended_renew_after_ms(granted_ttl_ms);
        prop_assert!(renew_after <= granted_ttl_ms);
        prop_assert_eq!(
            policy.is_within_renewal_window(remaining_ms),
            remaining_ms <= policy.min_renewal_margin_ms
        );
        prop_assert_eq!(
            policy.allows_renewal_delegation(),
            policy.max_renewal_delegation_depth > 0
        );
    }

    #[test]
    fn local_scopes_fail_closed_for_policy_and_batch_and_negotiate(
        scope in any_local_scope(),
        batch_len in 0usize..=MAX_POLICY_BATCH_SIZE,
        requested_ttl in prop::option::of(any::<u64>()),
        renewable in any::<bool>(),
    ) {
        let table = LeasePolicyTable::default_policy();
        prop_assert!(table.policy_for_scope(scope).is_err());
        prop_assert!(table.validate_batch_size(scope, batch_len).is_err());
        prop_assert!(table.negotiate_for_scope(scope, requested_ttl, renewable).is_err());
    }

    #[test]
    fn negotiate_rejects_zero_and_below_min_and_clamps_above_max(
        scope in any_lease_eligible_scope(),
        extra in 1u64..=100_000u64,
        renewable in any::<bool>(),
    ) {
        let table = LeasePolicyTable::default_policy();
        let policy = table.policy_for_scope(scope)
            .map_err(|e| TestCaseError::fail(format!("policy_for_scope failed: {e}")))?;
        prop_assert!(table.negotiate_for_scope(scope, Some(0), renewable).is_err());
        if policy.min_ttl_ms > 1 {
            prop_assert!(
                table.negotiate_for_scope(scope, Some(policy.min_ttl_ms - 1), renewable).is_err()
            );
        }
        let requested_over = policy.max_ttl_ms.saturating_add(extra);
        let negotiated = table.negotiate_for_scope(scope, Some(requested_over), renewable)
            .map_err(|e| TestCaseError::fail(format!("clamp negotiate failed: {e}")))?;
        prop_assert_eq!(negotiated.granted_ttl_ms, policy.max_ttl_ms);
    }

    #[test]
    fn validate_batch_size_enforces_bounds(
        scope in any_lease_eligible_scope(),
        over in 1usize..=64usize,
    ) {
        let table = LeasePolicyTable::default_policy();
        let policy = table.policy_for_scope(scope)
            .map_err(|e| TestCaseError::fail(format!("policy_for_scope failed: {e}")))?;
        prop_assert!(matches!(
            table.validate_batch_size(scope, 0),
            Err(LeasePolicyError::BatchSizeOutOfBounds { .. })
        ));
        prop_assert!(table.validate_batch_size(scope, 1).is_ok());
        prop_assert!(table.validate_batch_size(scope, policy.max_batch_size).is_ok());
        prop_assert!(matches!(
            table.validate_batch_size(scope, policy.max_batch_size.saturating_add(over)),
            Err(LeasePolicyError::BatchSizeOutOfBounds { .. })
        ));
    }

    #[test]
    fn domain_lease_policy_roundtrips_serde_json(policy in valid_domain_policy()) {
        let json = serde_json::to_string(&policy)
            .map_err(|e| TestCaseError::fail(format!("serialize failed: {e}")))?;
        let decoded: DomainLeasePolicy = serde_json::from_str(&json)
            .map_err(|e| TestCaseError::fail(format!("deserialize failed: {e}")))?;
        prop_assert_eq!(decoded, policy);
    }
}
