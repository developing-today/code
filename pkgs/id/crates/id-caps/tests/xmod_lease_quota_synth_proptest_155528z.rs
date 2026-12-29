//! Cross-module property-based tests for `lease_policy`, `quota_cap`,
//! and `session_synth` (`20261224-155528z`, Refs #4403, Refs #25105).

use id_caps::lease_policy::{LeasePolicyError, LeasePolicyTable, OwnershipScope};
use id_caps::quota_cap::{
    ExactShare, QuotaCapError, RESOURCE_VECTOR_DIMS, ResourceDimension, ResourceVector,
};
use id_caps::session_synth::manifest::{StorageAccessMode, StorageScopeKind, StorageScopePolicy};
use id_caps::session_synth::platforms::{
    BuiltinSurface, default_surface_identity, platform_aliases_match,
};
use proptest::prelude::*;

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

fn arb_surface() -> impl Strategy<Value = BuiltinSurface> {
    prop_oneof![
        Just(BuiltinSurface::WebHtml),
        Just(BuiltinSurface::WebWasm),
        Just(BuiltinSurface::CliTerminal),
        Just(BuiltinSurface::Gemini),
        Just(BuiltinSurface::Gopher),
        Just(BuiltinSurface::WorldSession),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_lease_policy_scope_bijection_and_local_fail_closed(
        scope in arb_ownership_scope(),
        requested_ttl_ms in proptest::option::of(1u64..=86_400_000u64),
        renewable in any::<bool>(),
    ) {
        let table = LeasePolicyTable::default_policy();
        prop_assert!(table.validate().is_ok());
        prop_assert_eq!(scope.is_local_non_expiring(), !scope.is_lease_eligible());

        match scope.lease_domain() {
            None => {
                prop_assert!(scope.is_local_non_expiring());
                prop_assert_eq!(
                    scope.require_lease_domain(),
                    Err(LeasePolicyError::LocalOwnershipCannotExpire { scope })
                );
                prop_assert_eq!(
                    table.negotiate_for_scope(scope, requested_ttl_ms, renewable),
                    Err(LeasePolicyError::LocalOwnershipCannotExpire { scope })
                );
            }
            Some(domain) => {
                prop_assert!(scope.is_lease_eligible());
                prop_assert_eq!(scope.require_lease_domain(), Ok(domain));
                prop_assert_eq!(OwnershipScope::from_lease_domain(domain), scope);
            }
        }
    }

    #[test]
    fn prop_quota_cap_resource_vector_and_exact_share_order(
        a in arb_small_resource_vector(),
        b in arb_small_resource_vector(),
        n1 in any::<u64>(),
        d1 in 1u64..=u64::MAX,
        n2 in any::<u64>(),
        d2 in 1u64..=u64::MAX,
        dim in arb_dimension(),
    ) {
        prop_assert_eq!(a.as_array().len(), RESOURCE_VECTOR_DIMS);
        prop_assert_eq!(ResourceVector::from_array(a.as_array()), a);

        let sum_ab = a.checked_add(b);
        prop_assert_eq!(sum_ab, b.checked_add(a));
        if let Some(sum) = sum_ab {
            prop_assert_eq!(sum.checked_sub(b), Some(a));
            prop_assert!(a.is_dominated_by(&sum));
            prop_assert!(b.is_dominated_by(&sum));
        }

        let min_ab = a.component_min(b);
        prop_assert_eq!(min_ab, b.component_min(a));
        prop_assert!(min_ab.is_dominated_by(&a));
        prop_assert!(min_ab.is_dominated_by(&b));
        prop_assert_eq!(a.checked_mul_scalar(0), Some(ResourceVector::ZERO));
        prop_assert_eq!(a.checked_mul_scalar(1), Some(a));

        // Zero denominator fails closed with ZeroPoolDimension.
        prop_assert!(ExactShare::new(n1, 0).is_none());
        prop_assert_eq!(
            ExactShare::try_new(n1, 0, dim),
            Err(QuotaCapError::ZeroPoolDimension { dimension: dim })
        );

        if let (Some(s1), Some(s2)) = (ExactShare::new(n1, d1), ExactShare::new(n2, d2)) {
            let expected_ord =
                (u128::from(n1) * u128::from(d2)).cmp(&(u128::from(n2) * u128::from(d1)));
            prop_assert_eq!(s1.cmp(&s2), expected_ord);
            prop_assert_eq!(s1.is_zero(), n1 == 0);
            prop_assert_eq!(s1.exceeds_one(), n1 > d1);
        }
    }

    #[test]
    fn prop_session_synth_surface_aliases_and_storage_policy_roundtrip(
        surface in arb_surface(),
        scope_idx in 0usize..3usize,
        rw in any::<bool>(),
        max_bytes in proptest::option::of(1u64..=10_000_000u64),
        max_files in proptest::option::of(1u64..=10_000u64),
    ) {
        let canon = surface.canonical_name();
        let alias = surface.app_manifest_alias();
        prop_assert_eq!(BuiltinSurface::parse(canon), Some(surface));
        prop_assert_eq!(BuiltinSurface::parse(alias), Some(surface));
        prop_assert!(platform_aliases_match(canon, alias));
        prop_assert!(platform_aliases_match(alias, canon));
        prop_assert_eq!(
            default_surface_identity(surface),
            default_surface_identity(surface)
        );

        let scopes = [
            StorageScopeKind::PerWorldUser,
            StorageScopeKind::PerWorld,
            StorageScopeKind::PerUser,
        ];
        let mode = if rw {
            StorageAccessMode::Rw
        } else {
            StorageAccessMode::Ro
        };
        let policy = StorageScopePolicy::new(scopes[scope_idx], mode, max_bytes, max_files);
        let encoded = serde_json::to_string(&policy);
        prop_assert!(encoded.is_ok());
        if let Ok(json) = encoded {
            let decoded = serde_json::from_str::<StorageScopePolicy>(&json);
            prop_assert_eq!(decoded.ok(), Some(policy));
        }
    }
}
