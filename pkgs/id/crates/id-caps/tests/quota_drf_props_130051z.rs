//! Property-based tests for `id_caps::quota_cap::drf` (`DrfScheduler`)
//! conservation invariants, ceiling enforcement, fail-closed over-release,
//! monotonic fencing epochs, and idempotent lease expiration reclamation.

use ed25519_dalek::SigningKey;
use id_caps::quota_cap::{
    DrfScheduler, QuotaCapError, QuotaCapToken, ReclaimReason, ResourceVector,
};
use id_core::jini_lease::{
    LEASE_WIRE_VERSION, LeaseDomain, LeaseFence, LeaseGrant, LeaseId, LeaseToken, LocalLeaseWindow,
};
use proptest::prelude::*;

const fn vec6(a: u64, b: u64, c: u64, d: u64, e: u64, f: u64) -> ResourceVector {
    ResourceVector {
        compute_fuel: a,
        memory_bytes: b,
        storage_bytes: c,
        ingress_bandwidth_bps: d,
        egress_bandwidth_bps: e,
        concurrent_slots: f,
    }
}

fn mint_tenant_bundle(
    seed: u8,
    nonce: u64,
    ttl_ms: u64,
    epoch: u64,
    limits: ResourceVector,
    granted_at_mono_ms: u64,
) -> Option<(
    [u8; 32],
    [u8; 32],
    LeaseToken,
    LocalLeaseWindow,
    QuotaCapToken,
)> {
    let grantor = SigningKey::from_bytes(&[seed; 32]);
    let root_issuer = SigningKey::from_bytes(&[seed.wrapping_add(17); 32]);
    let holder = SigningKey::from_bytes(&[seed.wrapping_add(33); 32]);

    let grantor_pk = grantor.verifying_key().to_bytes();
    let root_pk = root_issuer.verifying_key().to_bytes();
    let holder_pk = holder.verifying_key().to_bytes();

    let lease_id =
        LeaseId::derive_deterministic(&grantor_pk, LeaseDomain::Capability, "hub", nonce);
    let grant = LeaseGrant {
        version: LEASE_WIRE_VERSION,
        lease_id,
        domain: LeaseDomain::Capability,
        resource_id: "hub".to_owned(),
        scope_id: format!("tenant:{nonce}"),
        scope_digest: [u8::try_from(nonce % 251).unwrap_or(1); 32],
        issuer_pk: grantor_pk,
        holder_pk,
        epoch,
        granted_ttl_ms: ttl_ms,
        renewable: true,
        max_renew_ttl_ms: ttl_ms,
        renewer_delegate_pk: None,
    };
    let lease = LeaseToken::sign(grant, &grantor).ok()?;
    let window = LocalLeaseWindow::from_token(&lease, granted_at_mono_ms).ok()?;
    let tok = QuotaCapToken::issue_root(
        format!("tok-{nonce}"),
        format!("world:{nonce}"),
        limits,
        &lease,
        &grantor_pk,
        ttl_ms,
        &root_issuer,
        holder_pk,
    )
    .ok()?;
    Some((root_pk, grantor_pk, lease, window, tok))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_scheduler_rejects_any_zero_pool_dimension(
        zero_dim in 0usize..6usize,
        cap_val in 1u64..=10_000u64,
    ) {
        let mut arr = [cap_val; 6];
        arr[zero_dim] = 0;
        let pool = ResourceVector::from_array(arr);
        prop_assert!(DrfScheduler::new(pool).is_err());
    }

    #[test]
    fn prop_allocate_release_and_over_release_preserve_conservation(
        pool_scale in 10u64..=100u64,
        demand_a in 1u64..=10u64,
        demand_b in 1u64..=10u64,
    ) {
        let pool = vec6(
            pool_scale * 10,
            pool_scale * 20,
            pool_scale * 30,
            pool_scale * 40,
            pool_scale * 50,
            pool_scale * 5,
        );
        let sched_res = DrfScheduler::new(pool);
        prop_assert!(sched_res.is_ok());
        let Ok(mut sched) = sched_res else {
            return Ok(());
        };

        let limits = pool;
        let bundle = mint_tenant_bundle(7, 1, 10_000, 1, limits, 1_000);
        prop_assert!(bundle.is_some());
        let Some((root_pk, grantor_pk, lease, window, tok)) = bundle else {
            return Ok(());
        };

        let demand = vec6(demand_a, demand_b, 1, 1, 1, 1);
        let reg = sched.register_tenant(
            "t-alpha",
            &[tok],
            &root_pk,
            &lease,
            &grantor_pk,
            window,
            LeaseFence::new(1),
            demand,
            1_500,
        );
        prop_assert!(reg.is_ok());
        prop_assert!(sched.conservation_invariant_holds());

        let grant = sched.allocate_for_demand("t-alpha", demand, 1_600);
        prop_assert!(grant.is_ok());
        prop_assert!(sched.conservation_invariant_holds());
        prop_assert_eq!(sched.tenant_allocated("t-alpha"), Some(demand));

        // Over-release must fail closed with zero mutation.
        let too_much = vec6(demand_a + 1, demand_b, 1, 1, 1, 1);
        let over = sched.release_allocation("t-alpha", too_much);
        prop_assert!(matches!(over, Err(QuotaCapError::OverRelease { .. })), "expected QuotaCapError");
        prop_assert_eq!(sched.tenant_allocated("t-alpha"), Some(demand));
        prop_assert!(sched.conservation_invariant_holds());

        // Exact release restores full pool_remaining.
        let rel = sched.release_allocation("t-alpha", demand);
        prop_assert_eq!(rel, Ok(ResourceVector::ZERO));
        prop_assert_eq!(sched.pool_remaining(), pool);
        prop_assert!(sched.conservation_invariant_holds());
    }

    #[test]
    fn prop_schedule_round_conserves_pool_and_respects_tenant_ceilings(
        cap_mult in 4u64..=20u64,
        max_grants in 1usize..=16usize,
    ) {
        let pool = vec6(
            cap_mult * 10,
            cap_mult * 10,
            cap_mult * 10,
            cap_mult * 10,
            cap_mult * 10,
            cap_mult * 10,
        );
        let Ok(mut sched) = DrfScheduler::new(pool) else {
            prop_assert!(false, "nonzero pool rejected");
            return Ok(());
        };

        let lim_a = vec6(cap_mult * 5, cap_mult * 5, cap_mult * 5, cap_mult * 5, cap_mult * 5, cap_mult * 5);
        let lim_b = vec6(cap_mult * 6, cap_mult * 6, cap_mult * 6, cap_mult * 6, cap_mult * 6, cap_mult * 6);
        let dem_a = vec6(3, 1, 1, 1, 1, 1);
        let dem_b = vec6(1, 4, 1, 1, 1, 1);

        let Some((r1, g1, l1, w1, t1)) = mint_tenant_bundle(11, 101, 20_000, 1, lim_a, 1_000) else {
            prop_assert!(false, "mint bundle 1 failed");
            return Ok(());
        };
        let Some((r2, g2, l2, w2, t2)) = mint_tenant_bundle(13, 102, 20_000, 1, lim_b, 1_000) else {
            prop_assert!(false, "mint bundle 2 failed");
            return Ok(());
        };

        prop_assert!(sched.register_tenant("t-a", &[t1], &r1, &l1, &g1, w1, LeaseFence::new(1), dem_a, 1_100).is_ok());
        prop_assert!(sched.register_tenant("t-b", &[t2], &r2, &l2, &g2, w2, LeaseFence::new(1), dem_b, 1_100).is_ok());

        let grants = sched.schedule_round(1_200, max_grants);
        prop_assert!(grants.len() <= max_grants);
        prop_assert!(sched.conservation_invariant_holds());

        if let Some(alloc_a) = sched.tenant_allocated("t-a") {
            prop_assert!(alloc_a.is_dominated_by(&lim_a));
        }
        if let Some(alloc_b) = sched.tenant_allocated("t-b") {
            prop_assert!(alloc_b.is_dominated_by(&lim_b));
        }
        prop_assert_eq!(sched.pool_allocated().checked_add(sched.pool_remaining()), Some(pool));
    }

    #[test]
    fn prop_fence_epoch_is_monotonic_and_reclaims_stale_tenants(
        initial_epoch in 1u64..=100u64,
        advance_delta in 1u64..=50u64,
    ) {
        let pool = vec6(100, 100, 100, 100, 100, 100);
        let Ok(mut sched) = DrfScheduler::new(pool) else {
            prop_assert!(false, "nonzero pool rejected");
            return Ok(());
        };

        let Some((root_pk, grantor_pk, lease, window, tok)) =
            mint_tenant_bundle(21, 201, 20_000, initial_epoch, pool, 1_000)
        else {
            prop_assert!(false, "mint bundle failed");
            return Ok(());
        };
        let lease_id = lease.lease_id();
        let demand = vec6(10, 5, 5, 5, 5, 2);

        prop_assert!(sched.register_tenant(
            "t-fenced",
            &[tok],
            &root_pk,
            &lease,
            &grantor_pk,
            window,
            LeaseFence::new(initial_epoch),
            demand,
            1_100,
        ).is_ok());
        prop_assert!(sched.allocate_for_demand("t-fenced", demand, 1_200).is_ok());

        // Regression must fail closed.
        if initial_epoch > 0 {
            let reg = sched.advance_fence_epoch(&lease_id, initial_epoch - 1);
            prop_assert!(matches!(reg, Err(QuotaCapError::FenceEpochRegression { .. })), "expected QuotaCapError");
        }

        // Advancing fence epoch reclaims all held capacity.
        let next_epoch = initial_epoch + advance_delta;
        let reclaimed = sched.advance_fence_epoch(&lease_id, next_epoch);
        prop_assert!(reclaimed.is_ok());
        if let Ok(list) = reclaimed {
            prop_assert_eq!(list.len(), 1);
            prop_assert_eq!(list[0].reclaimed, demand);
            prop_assert_eq!(list[0].reason, ReclaimReason::StaleLeaseEpoch);
        }
        prop_assert_eq!(sched.pool_remaining(), pool);
        prop_assert_eq!(sched.is_tenant_active("t-fenced", 1_300), Ok(false));
        prop_assert!(sched.conservation_invariant_holds());
    }

    #[test]
    fn prop_reclaim_expired_is_idempotent_and_permanent(
        ttl_ms in 100u64..=5_000u64,
        extra_ms in 0u64..=2_000u64,
    ) {
        let pool = vec6(100, 100, 100, 100, 100, 100);
        let Ok(mut sched) = DrfScheduler::new(pool) else {
            prop_assert!(false, "nonzero pool rejected");
            return Ok(());
        };
        let granted_at = 1_000u64;
        let Some((root_pk, grantor_pk, lease, window, tok)) =
            mint_tenant_bundle(31, 301, ttl_ms, 1, pool, granted_at)
        else {
            prop_assert!(false, "mint bundle failed");
            return Ok(());
        };
        let demand = vec6(5, 5, 5, 5, 5, 1);
        prop_assert!(sched.register_tenant(
            "t-exp",
            &[tok],
            &root_pk,
            &lease,
            &grantor_pk,
            window,
            LeaseFence::new(1),
            demand,
            granted_at + 10,
        ).is_ok());
        prop_assert!(sched.allocate_for_demand("t-exp", demand, granted_at + 20).is_ok());

        let after_deadline = granted_at + ttl_ms + extra_ms;
        let first = sched.reclaim_expired(after_deadline);
        prop_assert_eq!(first.len(), 1);
        prop_assert_eq!(first[0].reclaimed, demand);
        prop_assert_eq!(first[0].reason, ReclaimReason::LeaseExpired);

        // Second call is idempotent and returns empty.
        let second = sched.reclaim_expired(after_deadline + 100);
        prop_assert!(second.is_empty());

        // Even with an earlier timestamp, reclaimed tenant stays permanently inactive.
        prop_assert_eq!(sched.is_tenant_active("t-exp", granted_at + 50), Ok(false));
        prop_assert_eq!(sched.pool_remaining(), pool);
        prop_assert!(sched.conservation_invariant_holds());
    }
}
