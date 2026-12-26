//! Cross-module property-based tests for `mcp_gateway`, `session_synth`, and `quota_cap`.
//!
//! Run 52 (`20261224-085532z`), Refs #20785, Refs #4403.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_caps::mcp_gateway::alias_for;
use id_caps::quota_cap::{
    DrfScheduler, ExactShare, QuotaCapError, RESOURCE_VECTOR_DIMS, ResourceDimension,
    ResourceVector,
};
use id_caps::session_synth::{
    BuiltinSurface, ct_eq_32, default_surface_identity, hex_decode_32, hex_decode_64, hex_encode,
    platform_aliases_match, validate_bounded_label, verify_all_builtin_surfaces_conformance,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

fn arb_surface() -> impl Strategy<Value = BuiltinSurface> {
    prop::sample::select(BuiltinSurface::ALL.to_vec())
}

fn arb_vec_bounded(max_val: u64) -> impl Strategy<Value = ResourceVector> {
    prop::array::uniform6(0u64..=max_val).prop_map(ResourceVector::from_array)
}

fn arb_nonzero_vec(max_val: u64) -> impl Strategy<Value = ResourceVector> {
    prop::array::uniform6(1u64..=max_val).prop_map(ResourceVector::from_array)
}

proptest! {
    #[test]
    fn prop_mcp_gateway_alias_for_sanitization_and_idempotence(
        target in "[ -~]{0,80}",
    ) {
        let alias = alias_for(&target);
        prop_assert!(!alias.is_empty());
        prop_assert!(alias.len() <= 24);
        prop_assert!(alias.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'));
        prop_assert!(!alias.trim_matches('_').is_empty());

        // Idempotence: feeding the normalized alias back yields the exact same alias.
        prop_assert_eq!(alias_for(&alias), alias);
    }

    #[test]
    fn prop_session_synth_builtin_surface_aliases_and_hex_roundtrip(
        surface in arb_surface(),
        bytes32 in prop::array::uniform32(any::<u8>()),
        bytes64_lo in prop::array::uniform32(any::<u8>()),
        bytes64_hi in prop::array::uniform32(any::<u8>()),
        epoch in 1u64..=100u64,
        issued_at in 1u64..=1_000_000u64,
    ) {
        // BuiltinSurface canonical and manifest-alias round-trips.
        let canon = surface.canonical_name();
        let alias = surface.app_manifest_alias();
        prop_assert_eq!(BuiltinSurface::parse(canon), Some(surface));
        prop_assert_eq!(BuiltinSurface::parse(alias), Some(surface));
        prop_assert!(platform_aliases_match(canon, canon));
        prop_assert!(platform_aliases_match(alias, alias));
        prop_assert!(platform_aliases_match(canon, alias));
        prop_assert!(platform_aliases_match(alias, canon));

        // Conformance kit passes for all built-in surfaces using default identity.
        let identity = default_surface_identity(surface);
        let reports = verify_all_builtin_surfaces_conformance(
            identity,
            epoch,
            issued_at,
            &PROVIDER_REGISTRY,
        );
        prop_assert_eq!(reports.len(), BuiltinSurface::ALL.len());
        for report in &reports {
            prop_assert!(report.all_passed(), "builtin surface conformance failed: {report:?}");
        }

        // Hex encode/decode and constant-time equality round-trips.
        let enc32 = hex_encode(&bytes32);
        prop_assert_eq!(enc32.len(), 64);
        let dec32 = hex_decode_32(&enc32, "digest").expect("valid 32-byte hex decodes");
        prop_assert!(ct_eq_32(&bytes32, &dec32));
        prop_assert_eq!(dec32, bytes32);

        let mut flipped = bytes32;
        flipped[0] ^= 0x01;
        prop_assert!(!ct_eq_32(&bytes32, &flipped));

        // Uppercase hex is rejected by hex_decode_32 when any a..f digit is present.
        let upper = enc32.to_ascii_uppercase();
        if upper != enc32 {
            prop_assert!(hex_decode_32(&upper, "digest").is_err());
        }

        let mut bytes64 = [0u8; 64];
        bytes64[..32].copy_from_slice(&bytes64_lo);
        bytes64[32..].copy_from_slice(&bytes64_hi);
        let enc64 = hex_encode(&bytes64);
        prop_assert_eq!(enc64.len(), 128);
        let dec64 = hex_decode_64(&enc64, "sig").expect("valid 64-byte hex decodes");
        prop_assert_eq!(dec64, bytes64);
    }

    #[test]
    fn prop_quota_cap_resource_vector_arithmetic_and_domination(
        a in arb_vec_bounded(1_000_000),
        b in arb_vec_bounded(1_000_000),
        scalar in 0u64..=1_000u64,
    ) {
        // Array round-trip and dimension accessor consistency.
        let arr = a.as_array();
        prop_assert_eq!(ResourceVector::from_array(arr), a);
        for (idx, dim) in ResourceDimension::ALL.into_iter().enumerate() {
            prop_assert_eq!(a.get(dim), arr[idx]);
        }

        // checked_add / checked_sub inverse law.
        let sum = a.checked_add(b).expect("bounded addition does not overflow");
        prop_assert_eq!(sum.checked_sub(b), Some(a));
        prop_assert_eq!(sum.checked_sub(a), Some(b));
        prop_assert!(a.is_dominated_by(&sum));
        prop_assert!(b.is_dominated_by(&sum));

        // component_min is commutative and dominated by both operands.
        let m1 = a.component_min(b);
        let m2 = b.component_min(a);
        prop_assert_eq!(m1, m2);
        prop_assert!(m1.is_dominated_by(&a));
        prop_assert!(m1.is_dominated_by(&b));
        prop_assert!(a.first_exceeding_dimension(&m1).is_none() || a != m1);

        // checked_mul_scalar agrees with per-component multiplication.
        let scaled = a.checked_mul_scalar(scalar).expect("bounded scalar mul succeeds");
        for dim in ResourceDimension::ALL {
            prop_assert_eq!(scaled.get(dim), a.get(dim) * scalar);
        }
    }

    #[test]
    fn prop_quota_cap_exact_share_order_and_dominant_share(
        n1 in 0u64..=10_000u64,
        d1 in 1u64..=10_000u64,
        n2 in 0u64..=10_000u64,
        d2 in 1u64..=10_000u64,
        usage in arb_vec_bounded(10_000),
        pool in arb_nonzero_vec(10_000),
    ) {
        // Zero denominator is always rejected.
        prop_assert_eq!(ExactShare::new(n1, 0), None);
        prop_assert!(matches!(
            ExactShare::try_new(n1, 0, ResourceDimension::ComputeFuel),
            Err(QuotaCapError::ZeroPoolDimension { .. })
        ), "expected Err");

        // ExactShare ordering matches u128 cross-multiplication.
        let s1 = ExactShare::new(n1, d1).expect("nonzero denominator");
        let s2 = ExactShare::new(n2, d2).expect("nonzero denominator");
        let lhs = u128::from(n1) * u128::from(d2);
        let rhs = u128::from(n2) * u128::from(d1);
        prop_assert_eq!(s1.cmp(&s2), lhs.cmp(&rhs));
        prop_assert_eq!(s1.exceeds_one(), n1 > d1);
        prop_assert_eq!(s1.is_zero(), n1 == 0);

        // dominant_share equals the maximum per-dimension ExactShare.
        let dom = usage.dominant_share(&pool).expect("nonzero pool succeeds");
        let mut expected_max = ExactShare::ZERO;
        for dim in ResourceDimension::ALL {
            let dim_share = ExactShare::new(usage.get(dim), pool.get(dim)).expect("nonzero");
            if dim_share > expected_max {
                expected_max = dim_share;
            }
        }
        prop_assert_eq!(dom, expected_max);
    }

    #[test]
    fn prop_xmod_drf_scheduler_conservation_and_surface_alias_gate(
        pool in arb_nonzero_vec(100_000),
        zero_dim_idx in 0usize..RESOURCE_VECTOR_DIMS,
        surface in arb_surface(),
    ) {
        // Zeroing any dimension in pool capacity must be rejected by DrfScheduler::new.
        let mut bad_arr = pool.as_array();
        bad_arr[zero_dim_idx] = 0;
        let bad_pool = ResourceVector::from_array(bad_arr);
        prop_assert!(matches!(
            DrfScheduler::new(bad_pool),
            Err(QuotaCapError::ZeroPoolDimension { .. })
        ), "expected Err");

        // Valid pool satisfies conservation invariant immediately.
        let sched = DrfScheduler::new(pool).expect("all-nonzero pool succeeds");
        prop_assert!(sched.conservation_invariant_holds());
        prop_assert_eq!(sched.pool_capacity(), pool);
        prop_assert_eq!(sched.pool_remaining(), pool);
        prop_assert_eq!(sched.pool_allocated(), ResourceVector::ZERO);

        // BuiltinSurface canonical name maps cleanly through alias_for and validate_bounded_label.
        let alias = alias_for(surface.canonical_name());
        prop_assert!(validate_bounded_label(&alias, "tenant_alias", 24).is_ok());
    }
}
