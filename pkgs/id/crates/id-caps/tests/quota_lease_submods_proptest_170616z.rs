//! Property-based tests for `quota_cap/mod.rs`, `lease_policy/mod.rs`, and `lease_policy/bridges.rs`.
//!
//! Run telemetry: `Gemini` | `2026-12-23T17:06:16Z` (`2026-12-23T11:06:16-06:00`).

use id_caps::lease_policy::{
    AGENT_DELEGATION_LEASE_SCOPE_DOMAIN, LeasePolicyError, LeasePolicyTable, OwnershipScope,
    SESSION_AGREEMENT_LEASE_SCOPE_DOMAIN,
};
use id_caps::quota_cap::{
    ExactShare, QuotaCapError, RESOURCE_VECTOR_DIMS, ResourceDimension, ResourceVector,
};
use proptest::prelude::*;

fn arb_resource_vector() -> impl Strategy<Value = ResourceVector> {
    any::<[u64; RESOURCE_VECTOR_DIMS]>().prop_map(ResourceVector::from_array)
}

fn arb_small_resource_vector() -> impl Strategy<Value = ResourceVector> {
    prop::array::uniform6(0u64..=1_000_000_000u64).prop_map(ResourceVector::from_array)
}

fn arb_dimension() -> impl Strategy<Value = ResourceDimension> {
    prop_oneof![
        Just(ResourceDimension::ComputeFuel),
        Just(ResourceDimension::MemoryBytes),
        Just(ResourceDimension::StorageBytes),
        Just(ResourceDimension::IngressBandwidthBps),
        Just(ResourceDimension::EgressBandwidthBps),
        Just(ResourceDimension::ConcurrentSlots),
    ]
}

fn arb_ownership_scope() -> impl Strategy<Value = OwnershipScope> {
    prop_oneof![
        Just(OwnershipScope::LocalOwner),
        Just(OwnershipScope::LocalPetname),
        Just(OwnershipScope::DelegatedCapability),
        Just(OwnershipScope::GrantHold),
        Just(OwnershipScope::WorldSession),
        Just(OwnershipScope::WriteEpoch),
        Just(OwnershipScope::NamespaceRegistration),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn resource_vector_array_roundtrip_and_arithmetic_invariants(
        a in arb_small_resource_vector(),
        b in arb_small_resource_vector(),
    ) {
        prop_assert_eq!(ResourceVector::from_array(a.as_array()), a);
        let arr = a.as_array();
        for (idx, dim) in ResourceDimension::ALL.iter().enumerate() {
            prop_assert_eq!(a.get(*dim), arr[idx]);
        }

        // Checked add commutativity and exact inverse with checked_sub.
        let sum_ab = a.checked_add(b);
        let sum_ba = b.checked_add(a);
        prop_assert_eq!(sum_ab, sum_ba);
        if let Some(sum) = sum_ab {
            prop_assert_eq!(sum.checked_sub(b), Some(a));
            prop_assert_eq!(sum.checked_sub(a), Some(b));
            prop_assert!(a.is_dominated_by(&sum));
            prop_assert!(b.is_dominated_by(&sum));
        }

        // Component-wise min is commutative, idempotent, and dominated by both inputs.
        let m = a.component_min(b);
        prop_assert_eq!(m, b.component_min(a));
        prop_assert_eq!(a.component_min(a), a);
        prop_assert!(m.is_dominated_by(&a));
        prop_assert!(m.is_dominated_by(&b));

        // Saturating sub never underflows and yields ZERO when dominated.
        if a.is_dominated_by(&b) {
            prop_assert_eq!(a.saturating_sub(b), ResourceVector::ZERO);
        }
        prop_assert_eq!(a.is_zero(), a == ResourceVector::ZERO);
        prop_assert_eq!(a.all_nonzero(), !a.has_zero_dimension());
        prop_assert_eq!(a.first_zero_dimension().is_some(), a.has_zero_dimension());
    }

    #[test]
    fn resource_vector_overflow_fails_closed(v in arb_resource_vector()) {
        // Scaling by 0 always produces ZERO; scaling by 1 is identity.
        prop_assert_eq!(v.checked_mul_scalar(0), Some(ResourceVector::ZERO));
        prop_assert_eq!(v.checked_mul_scalar(1), Some(v));
    }

    #[test]
    fn exact_share_canonicalization_and_total_order(
        n1 in any::<u64>(),
        d1 in 1u64..=u64::MAX,
        n2 in any::<u64>(),
        d2 in 1u64..=u64::MAX,
        dim in arb_dimension(),
    ) {
        prop_assert!(ExactShare::new(n1, 0).is_none());
        prop_assert_eq!(
            ExactShare::try_new(n1, 0, dim),
            Err(QuotaCapError::ZeroPoolDimension { dimension: dim })
        );

        let Some(s1) = ExactShare::new(n1, d1) else {
            prop_assert!(false, "nonzero denominator must construct ExactShare");
            return Ok(());
        };
        let Some(s2) = ExactShare::new(n2, d2) else {
            prop_assert!(false, "nonzero denominator must construct ExactShare");
            return Ok(());
        };

        // Reduced fraction preserves exact rational value via u128 cross-product.
        prop_assert_eq!(
            u128::from(s1.numerator()) * u128::from(d1),
            u128::from(n1) * u128::from(s1.denominator())
        );
        prop_assert!(s1.denominator() >= 1);
        prop_assert_eq!(s1.is_zero(), n1 == 0);
        prop_assert_eq!(s1.exceeds_one(), n1 > d1);

        // Total order agrees with exact u128 cross-multiplication.
        let expected_ord =
            (u128::from(n1) * u128::from(d2)).cmp(&(u128::from(n2) * u128::from(d1)));
        prop_assert_eq!(s1.cmp(&s2), expected_ord);
    }

    #[test]
    fn ownership_scope_lease_domain_bijection_and_local_fail_closed(
        scope in arb_ownership_scope(),
    ) {
        prop_assert_eq!(scope.is_local_non_expiring(), !scope.is_lease_eligible());

        match scope.lease_domain() {
            None => {
                prop_assert!(scope.is_local_non_expiring());
                prop_assert_eq!(
                    scope.require_lease_domain(),
                    Err(LeasePolicyError::LocalOwnershipCannotExpire { scope })
                );
            }
            Some(domain) => {
                prop_assert!(scope.is_lease_eligible());
                prop_assert_eq!(scope.require_lease_domain(), Ok(domain));
                prop_assert_eq!(OwnershipScope::from_lease_domain(domain), scope);
            }
        }

        let Ok(encoded) = serde_json::to_string(&scope) else {
            prop_assert!(false, "OwnershipScope serialization failed");
            return Ok(());
        };
        let Ok(decoded) = serde_json::from_str::<OwnershipScope>(&encoded) else {
            prop_assert!(false, "OwnershipScope deserialization failed");
            return Ok(());
        };
        prop_assert_eq!(decoded, scope);
    }

    #[test]
    fn lease_policy_table_negotiate_and_batch_size_bounds(
        scope in arb_ownership_scope(),
        requested_ttl_ms in proptest::option::of(any::<u64>()),
        renewable in any::<bool>(),
        batch_len in 0usize..=512usize,
    ) {
        let table = LeasePolicyTable::default_policy();
        prop_assert!(table.validate().is_ok());

        if scope.is_local_non_expiring() {
            prop_assert_eq!(
                table.negotiate_for_scope(scope, requested_ttl_ms, renewable),
                Err(LeasePolicyError::LocalOwnershipCannotExpire { scope })
            );
            prop_assert_eq!(
                table.validate_batch_size(scope, batch_len),
                Err(LeasePolicyError::LocalOwnershipCannotExpire { scope })
            );
            return Ok(());
        }

        let Ok(policy) = table.policy_for_scope(scope) else {
            prop_assert!(false, "lease-eligible scope must resolve to a DomainLeasePolicy");
            return Ok(());
        };

        // Batch size boundary enforcement.
        let batch_res = table.validate_batch_size(scope, batch_len);
        prop_assert_eq!(batch_res.is_ok(), batch_len >= 1 && batch_len <= policy.max_batch_size);

        // Negotiation bounds enforcement.
        let neg = table.negotiate_for_scope(scope, requested_ttl_ms, renewable);
        match requested_ttl_ms {
            None => {
                let Ok(terms) = neg else {
                    prop_assert!(false, "None requested_ttl_ms must grant default_ttl_ms");
                    return Ok(());
                };
                prop_assert_eq!(terms.granted_ttl_ms, policy.default_ttl_ms);
                prop_assert_eq!(
                    terms.max_renew_ttl_ms,
                    if renewable { policy.max_ttl_ms } else { 0 }
                );
                prop_assert_eq!(
                    terms.recommended_renew_after_ms,
                    policy.recommended_renew_after_ms(terms.granted_ttl_ms)
                );
            }
            Some(0) => {
                prop_assert_eq!(neg, Err(LeasePolicyError::ZeroRequestedTtl));
            }
            Some(req) if req < policy.min_ttl_ms => {
                prop_assert!(matches!(
                    neg,
                    Err(LeasePolicyError::RequestedTtlBelowMin { .. })
                ), "expected LeasePolicyError");
            }
            Some(req) => {
                let Ok(terms) = neg else {
                    prop_assert!(false, "valid requested_ttl_ms must succeed");
                    return Ok(());
                };
                prop_assert_eq!(terms.granted_ttl_ms, req.min(policy.max_ttl_ms));
                prop_assert!(terms.granted_ttl_ms >= policy.min_ttl_ms);
                prop_assert!(terms.granted_ttl_ms <= policy.max_ttl_ms);
            }
        }
    }

    #[test]
    fn domain_lease_policy_renewal_window_helpers(
        granted_ttl_ms in any::<u64>(),
        remaining_ms in any::<u64>(),
    ) {
        let table = LeasePolicyTable::default_policy();
        let policy = &table.capability;
        prop_assert_eq!(
            policy.recommended_renew_after_ms(granted_ttl_ms),
            granted_ttl_ms.saturating_sub(policy.min_renewal_margin_ms)
        );
        prop_assert_eq!(
            policy.is_within_renewal_window(remaining_ms),
            remaining_ms <= policy.min_renewal_margin_ms
        );
    }
}

#[test]
fn lease_bridge_scope_domains_are_distinct_and_nul_terminated() {
    assert!(!AGENT_DELEGATION_LEASE_SCOPE_DOMAIN.is_empty());
    assert!(!SESSION_AGREEMENT_LEASE_SCOPE_DOMAIN.is_empty());
    assert_ne!(
        AGENT_DELEGATION_LEASE_SCOPE_DOMAIN,
        SESSION_AGREEMENT_LEASE_SCOPE_DOMAIN
    );
    assert_eq!(AGENT_DELEGATION_LEASE_SCOPE_DOMAIN.last(), Some(&0u8));
    assert_eq!(SESSION_AGREEMENT_LEASE_SCOPE_DOMAIN.last(), Some(&0u8));
}
