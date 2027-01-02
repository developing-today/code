//! Property-based tests for `id_caps::lease_policy` (Refs #2819, Refs #7572).
//!
//! Covers `OwnershipScope` partition & `LeaseDomain` bijection, fail-closed-first
//! local ownership invariants across scope APIs, `DomainLeasePolicy::validate`
//! exact domain, `LeasePolicyTable::set_domain_policy` atomicity, single-round
//! negotiation clamping/refusals, batch size bounds, renewal window helpers, and
//! JSON `deny_unknown_fields` round-trips.

use std::collections::BTreeSet;

use id_caps::lease_policy::{
    DomainLeasePolicy, LeasePolicyError, LeasePolicyTable, MAX_POLICY_BATCH_SIZE,
    MAX_POLICY_RENEWAL_DELEGATION_DEPTH, MAX_POLICY_TTL_MS, OwnershipScope,
};
use proptest::prelude::*;

fn arb_lease_eligible_scope() -> impl Strategy<Value = OwnershipScope> {
    prop_oneof![
        Just(OwnershipScope::DelegatedCapability),
        Just(OwnershipScope::GrantHold),
        Just(OwnershipScope::WorldSession),
        Just(OwnershipScope::WriteEpoch),
        Just(OwnershipScope::NamespaceRegistration),
    ]
}

fn arb_local_scope() -> impl Strategy<Value = OwnershipScope> {
    prop_oneof![
        Just(OwnershipScope::LocalOwner),
        Just(OwnershipScope::LocalPetname),
    ]
}

proptest! {
    #[test]
    fn ownership_scope_partition_and_bijection_hold(scope_idx in 0usize..OwnershipScope::ALL.len()) {
        let mut seen_names = BTreeSet::new();
        for scope in OwnershipScope::ALL {
            prop_assert!(seen_names.insert(scope.as_str()));
            prop_assert_eq!(scope.to_string(), scope.as_str());
            prop_assert_eq!(scope.is_lease_eligible(), !scope.is_local_non_expiring());

            let encoded = serde_json::to_string(&scope)
                .map_err(|e| TestCaseError::fail(format!("serialize scope: {e}")))?;
            let decoded: OwnershipScope = serde_json::from_str(&encoded)
                .map_err(|e| TestCaseError::fail(format!("deserialize scope: {e}")))?;
            prop_assert_eq!(decoded, scope);
        }

        let scope = OwnershipScope::ALL[scope_idx];
        if scope.is_local_non_expiring() {
            prop_assert_eq!(scope.lease_domain(), None);
            prop_assert_eq!(
                scope.require_lease_domain(),
                Err(LeasePolicyError::LocalOwnershipCannotExpire { scope })
            );
        } else {
            let domain = scope
                .lease_domain()
                .ok_or_else(|| TestCaseError::fail("lease-eligible scope missing domain"))?;
            prop_assert_eq!(scope.require_lease_domain(), Ok(domain));
            prop_assert_eq!(OwnershipScope::from_lease_domain(domain), scope);
        }
    }

    #[test]
    fn local_ownership_fails_closed_first_regardless_of_inputs_or_corrupt_table(
        scope in arb_local_scope(),
        requested_ttl_ms in prop::option::of(any::<u64>()),
        renewable in any::<bool>(),
        batch_len in any::<usize>(),
    ) {
        let mut table = LeasePolicyTable::default_policy();
        // Corrupt the table to prove local-ownership check runs BEFORE table validation.
        table.capability.min_ttl_ms = 0;

        prop_assert_eq!(
            table.policy_for_scope(scope),
            Err(LeasePolicyError::LocalOwnershipCannotExpire { scope })
        );
        prop_assert_eq!(
            table.validate_batch_size(scope, batch_len),
            Err(LeasePolicyError::LocalOwnershipCannotExpire { scope })
        );
        prop_assert_eq!(
            table.negotiate_for_scope(scope, requested_ttl_ms, renewable),
            Err(LeasePolicyError::LocalOwnershipCannotExpire { scope })
        );
    }

    #[test]
    fn domain_lease_policy_validate_and_atomic_set_policy(
        scope in arb_lease_eligible_scope(),
        min_ttl_ms in prop_oneof![Just(0u64), 1u64..=10_000u64],
        default_ttl_ms in 0u64..=20_000u64,
        max_ttl_ms in prop_oneof![0u64..=30_000u64, Just(MAX_POLICY_TTL_MS), Just(MAX_POLICY_TTL_MS + 1)],
        min_renewal_margin_ms in 0u64..=10_000u64,
        max_renewal_delegation_depth in 0u8..=(MAX_POLICY_RENEWAL_DELEGATION_DEPTH + 3),
        max_batch_size in prop_oneof![Just(0usize), 1usize..=MAX_POLICY_BATCH_SIZE, Just(MAX_POLICY_BATCH_SIZE + 1)],
    ) {
        let domain = scope
            .lease_domain()
            .ok_or_else(|| TestCaseError::fail("expected lease domain"))?;
        let candidate = DomainLeasePolicy {
            min_ttl_ms,
            default_ttl_ms,
            max_ttl_ms,
            min_renewal_margin_ms,
            max_renewal_delegation_depth,
            max_batch_size,
        };
        let expected_ok = min_ttl_ms > 0
            && max_ttl_ms <= MAX_POLICY_TTL_MS
            && min_ttl_ms <= default_ttl_ms
            && default_ttl_ms <= max_ttl_ms
            && min_renewal_margin_ms > 0
            && min_renewal_margin_ms < min_ttl_ms
            && max_renewal_delegation_depth <= MAX_POLICY_RENEWAL_DELEGATION_DEPTH
            && max_batch_size > 0
            && max_batch_size <= MAX_POLICY_BATCH_SIZE;

        prop_assert_eq!(candidate.validate(domain).is_ok(), expected_ok);
        prop_assert_eq!(
            candidate.allows_renewal_delegation(),
            max_renewal_delegation_depth > 0
        );

        let mut table = LeasePolicyTable::default_policy();
        prop_assert_eq!(table.validate(), Ok(()));
        let original = *table.policy_for_domain(domain);
        let res = table.set_domain_policy(domain, candidate);
        prop_assert_eq!(res.is_ok(), expected_ok);
        if expected_ok {
            prop_assert_eq!(*table.policy_for_domain(domain), candidate);
        } else {
            prop_assert_eq!(*table.policy_for_domain(domain), original);
        }
    }

    #[test]
    fn negotiate_for_scope_enforces_min_clamps_max_and_sets_renew_cap(
        scope in arb_lease_eligible_scope(),
        requested_ttl_ms in prop::option::of(prop_oneof![
            Just(0u64),
            1u64..=100_000u64,
            Just(MAX_POLICY_TTL_MS),
            Just(u64::MAX),
        ]),
        renewable in any::<bool>(),
    ) {
        let table = LeasePolicyTable::default_policy();
        let domain = scope
            .lease_domain()
            .ok_or_else(|| TestCaseError::fail("expected lease domain"))?;
        let policy = *table.policy_for_domain(domain);

        let res = table.negotiate_for_scope(scope, requested_ttl_ms, renewable);
        match requested_ttl_ms {
            None => {
                let terms = res.map_err(|e| TestCaseError::fail(format!("default negotiate failed: {e}")))?;
                prop_assert_eq!(terms.scope, scope);
                prop_assert_eq!(terms.domain, domain);
                prop_assert_eq!(terms.granted_ttl_ms, policy.default_ttl_ms);
                prop_assert_eq!(terms.renewable, renewable);
                prop_assert_eq!(
                    terms.max_renew_ttl_ms,
                    if renewable { policy.max_ttl_ms } else { 0 }
                );
                prop_assert_eq!(
                    terms.recommended_renew_after_ms,
                    policy.recommended_renew_after_ms(policy.default_ttl_ms)
                );
            }
            Some(0) => {
                prop_assert_eq!(res, Err(LeasePolicyError::ZeroRequestedTtl));
            }
            Some(req) if req < policy.min_ttl_ms => {
                prop_assert_eq!(
                    res,
                    Err(LeasePolicyError::RequestedTtlBelowMin {
                        domain,
                        requested_ttl_ms: req,
                        min_ttl_ms: policy.min_ttl_ms,
                    })
                );
            }
            Some(req) => {
                let terms = res.map_err(|e| TestCaseError::fail(format!("valid negotiate failed: {e}")))?;
                let expected_ttl = req.min(policy.max_ttl_ms);
                prop_assert_eq!(terms.granted_ttl_ms, expected_ttl);
                prop_assert!(terms.granted_ttl_ms >= policy.min_ttl_ms);
                prop_assert!(terms.granted_ttl_ms <= policy.max_ttl_ms);
                prop_assert!(terms.recommended_renew_after_ms <= terms.granted_ttl_ms);
            }
        }
    }

    #[test]
    fn batch_size_bounds_renewal_window_and_json_roundtrip(
        scope in arb_lease_eligible_scope(),
        batch_len in prop_oneof![Just(0usize), 1usize..=(MAX_POLICY_BATCH_SIZE + 5)],
        remaining_ms in 0u64..=120_000u64,
    ) {
        let table = LeasePolicyTable::default_policy();
        let domain = scope
            .lease_domain()
            .ok_or_else(|| TestCaseError::fail("expected lease domain"))?;
        let policy = table.policy_for_domain(domain);

        let batch_ok = batch_len >= 1 && batch_len <= policy.max_batch_size;
        prop_assert_eq!(table.validate_batch_size(scope, batch_len).is_ok(), batch_ok);
        prop_assert_eq!(
            policy.is_within_renewal_window(remaining_ms),
            remaining_ms <= policy.min_renewal_margin_ms
        );

        let encoded = serde_json::to_string(&table)
            .map_err(|e| TestCaseError::fail(format!("serialize table: {e}")))?;
        let decoded: LeasePolicyTable = serde_json::from_str(&encoded)
            .map_err(|e| TestCaseError::fail(format!("deserialize table: {e}")))?;
        prop_assert_eq!(decoded, table);
    }
}
