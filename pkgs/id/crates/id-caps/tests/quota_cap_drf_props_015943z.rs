//! Property-based tests for `quota_cap::DrfScheduler` invariants (#15577).
//!
//! Telemetry:
//! - Active Model: Gemini (generic runtime name)
//! - Run Timestamp: 2027-01-02T01:59:43Z / 2027-01-01T19:59:43-06:00
//! - Seed: Gemini|2027-01-02T01:59:43Z|2027-01-01T19:59:43-06:00
//! - Refs #15577, Refs #4403, Refs #25105

use ed25519_dalek::SigningKey;
use id_caps::quota_cap::{
    DrfScheduler, QuotaCapError, QuotaCapToken, ReclaimReason, ResourceDimension, ResourceVector,
};
use id_core::jini_lease::{
    LEASE_WIRE_VERSION, LeaseDomain, LeaseFence, LeaseGrant, LeaseId, LeaseToken, LocalLeaseWindow,
};
use proptest::prelude::*;

fn vec6(a: u64, b: u64, c: u64, d: u64, e: u64, f: u64) -> ResourceVector {
    ResourceVector {
        compute_fuel: a,
        memory_bytes: b,
        storage_bytes: c,
        ingress_bandwidth_bps: d,
        egress_bandwidth_bps: e,
        concurrent_slots: f,
    }
}

fn setup_tenant(
    scheduler: &mut DrfScheduler,
    tenant_id: &str,
    seed: u8,
    limits: ResourceVector,
    demand: ResourceVector,
    ttl_ms: u64,
    epoch: u64,
    granted_at: u64,
) -> Result<LeaseId, TestCaseError> {
    let grantor = SigningKey::from_bytes(&[seed.wrapping_add(1).max(1); 32]);
    let root = SigningKey::from_bytes(&[seed.wrapping_add(2).max(2); 32]);
    let holder = SigningKey::from_bytes(&[seed.wrapping_add(3).max(3); 32]);

    let grantor_pk = grantor.verifying_key().to_bytes();
    let root_pk = root.verifying_key().to_bytes();
    let holder_pk = holder.verifying_key().to_bytes();

    let lease_id =
        LeaseId::derive_deterministic(&grantor_pk, LeaseDomain::Capability, "drf-pool", u64::from(seed));
    let grant = LeaseGrant {
        version: LEASE_WIRE_VERSION,
        lease_id,
        domain: LeaseDomain::Capability,
        resource_id: String::from("drf-pool"),
        scope_id: format!("tenant:{tenant_id}"),
        scope_digest: [seed.max(1); 32],
        issuer_pk: grantor_pk,
        holder_pk,
        epoch,
        granted_ttl_ms: ttl_ms,
        renewable: true,
        max_renew_ttl_ms: ttl_ms,
        renewer_delegate_pk: None,
    };
    let Ok(lease_token) = LeaseToken::sign(grant, &grantor) else {
        return Err(TestCaseError::fail("LeaseToken::sign failed"));
    };
    let Ok(window) = LocalLeaseWindow::from_token(&lease_token, granted_at) else {
        return Err(TestCaseError::fail("LocalLeaseWindow::from_token failed"));
    };
    let Ok(token) = QuotaCapToken::issue_root(
        format!("tok-{tenant_id}"),
        format!("world.{tenant_id}"),
        limits,
        &lease_token,
        &grantor_pk,
        ttl_ms,
        &root,
        holder_pk,
    ) else {
        return Err(TestCaseError::fail("QuotaCapToken::issue_root failed"));
    };
    let fence = LeaseFence::new(epoch);
    if let Err(err) = scheduler.register_tenant(
        tenant_id,
        &[token],
        &root_pk,
        &lease_token,
        &grantor_pk,
        window,
        fence,
        demand,
        granted_at,
    ) {
        return Err(TestCaseError::fail(format!("register_tenant failed: {err:?}")));
    }
    Ok(lease_id)
}

proptest! {
    #[test]
    fn drf_rejects_any_zero_pool_dimension(zero_dim in 0usize..6usize) {
        let mut dims = [100u64; 6];
        dims[zero_dim] = 0;
        let pool = vec6(dims[0], dims[1], dims[2], dims[3], dims[4], dims[5]);
        let expected_dim = match zero_dim {
            0 => ResourceDimension::ComputeFuel,
            1 => ResourceDimension::MemoryBytes,
            2 => ResourceDimension::StorageBytes,
            3 => ResourceDimension::IngressBandwidthBps,
            4 => ResourceDimension::EgressBandwidthBps,
            _ => ResourceDimension::ConcurrentSlots,
        };
        prop_assert_eq!(
            DrfScheduler::new(pool).err(),
            Some(QuotaCapError::ZeroPoolDimension { dimension: expected_dim })
        );
    }

    #[test]
    fn drf_conservation_across_schedule_release_and_unregister(
        pool_scale in 10u64..100u64,
        d1_a in 1u64..5u64,
        d1_b in 1u64..5u64,
        d2_a in 1u64..5u64,
        d2_b in 1u64..5u64,
        max_grants in 1usize..20usize,
    ) {
        let pool = vec6(
            pool_scale * 4,
            pool_scale * 4,
            pool_scale * 4,
            pool_scale * 4,
            pool_scale * 4,
            pool_scale * 4,
        );
        let Ok(mut scheduler) = DrfScheduler::new(pool) else {
            return Err(TestCaseError::fail("valid pool rejected"));
        };
        let limits = pool;
        let demand_a = vec6(d1_a, d1_b, 1, 1, 1, 1);
        let demand_b = vec6(d2_a, d2_b, 1, 1, 1, 1);

        setup_tenant(&mut scheduler, "alpha", 10, limits, demand_a, 60_000, 1, 1_000)?;
        setup_tenant(&mut scheduler, "beta", 20, limits, demand_b, 60_000, 1, 1_000)?;

        prop_assert!(scheduler.conservation_invariant_holds());
        prop_assert_eq!(scheduler.tenant_ids(), vec![String::from("alpha"), String::from("beta")]);

        let grants = scheduler.schedule_round(1_500, max_grants);
        prop_assert!(grants.len() <= max_grants);
        prop_assert!(scheduler.conservation_invariant_holds());

        // First tie at 0/capacity must go to lexicographically smallest tenant_id ("alpha").
        if let Some(first) = grants.first() {
            prop_assert_eq!(&first.tenant_id, "alpha");
        }

        // Over-release must fail closed without mutating pool_remaining.
        if let Some(alloc) = scheduler.tenant_allocated("alpha") {
            let over = vec6(alloc.compute_fuel.saturating_add(1), 0, 0, 0, 0, 0);
            let before_rem = scheduler.pool_remaining();
            let err = scheduler.release_allocation("alpha", over);
            prop_assert!(matches!(err, Err(QuotaCapError::OverRelease { .. })));
            prop_assert_eq!(scheduler.pool_remaining(), before_rem);
            prop_assert!(scheduler.conservation_invariant_holds());

            // Exact release returns all held capacity cleanly.
            let released = scheduler.release_allocation("alpha", alloc);
            prop_assert_eq!(released, Ok(ResourceVector::ZERO));
            prop_assert!(scheduler.conservation_invariant_holds());
        }

        // Unregistering beta returns all remaining capacity and restores full pool.
        let _ = scheduler.unregister_tenant("beta");
        let _ = scheduler.unregister_tenant("alpha");
        prop_assert_eq!(scheduler.pool_remaining(), pool);
        prop_assert_eq!(scheduler.pool_allocated(), ResourceVector::ZERO);
        prop_assert!(scheduler.conservation_invariant_holds());
    }

    #[test]
    fn drf_fence_monotonicity_and_idempotent_reclamation(
        initial_epoch in 1u64..100u64,
        step in 1u64..50u64,
        ttl_ms in 1_000u64..60_000u64,
        mode in 0u8..3u8,
    ) {
        let pool = vec6(100, 100, 100, 100, 100, 100);
        let Ok(mut scheduler) = DrfScheduler::new(pool) else {
            return Err(TestCaseError::fail("valid pool rejected"));
        };
        let demand = vec6(5, 5, 5, 5, 5, 1);
        let lease_id = setup_tenant(
            &mut scheduler,
            "tenant-a",
            42,
            pool,
            demand,
            ttl_ms,
            initial_epoch,
            10_000,
        )?;

        let granted = scheduler.schedule_next(10_000);
        prop_assert!(granted.is_some());
        prop_assert!(scheduler.conservation_invariant_holds());

        // Regression below initial_epoch must fail closed.
        let reg = scheduler.advance_fence_epoch(&lease_id, initial_epoch - 1);
        prop_assert!(matches!(reg, Err(QuotaCapError::FenceEpochRegression { .. })));

        match mode {
            0 => {
                // Revocation reclaims once and is idempotent on repeat calls.
                let first = scheduler.revoke_lease(&lease_id);
                prop_assert_eq!(first.len(), 1);
                prop_assert_eq!(first[0].reason, ReclaimReason::LeaseRevoked);
                prop_assert_eq!(first[0].reclaimed, demand);
                prop_assert!(scheduler.revoke_lease(&lease_id).is_empty());
            }
            1 => {
                // Advancing fence epoch reclaims once and halts future scheduling.
                let next_epoch = initial_epoch.saturating_add(step);
                let Ok(reclaimed) = scheduler.advance_fence_epoch(&lease_id, next_epoch) else {
                    return Err(TestCaseError::fail("advance_fence_epoch failed"));
                };
                prop_assert_eq!(reclaimed.len(), 1);
                prop_assert_eq!(reclaimed[0].reason, ReclaimReason::StaleLeaseEpoch);
                prop_assert_eq!(reclaimed[0].reclaimed, demand);
                let Ok(second) = scheduler.advance_fence_epoch(&lease_id, next_epoch) else {
                    return Err(TestCaseError::fail("repeat advance_fence_epoch failed"));
                };
                prop_assert!(second.is_empty());
            }
            _ => {
                // Expiry at deadline reclaims once and remains permanently inactive even if clock rewinds.
                let deadline = 10_000u64.saturating_add(ttl_ms);
                let reclaimed = scheduler.reclaim_expired(deadline);
                prop_assert_eq!(reclaimed.len(), 1);
                prop_assert_eq!(reclaimed[0].reason, ReclaimReason::LeaseExpired);
                prop_assert_eq!(reclaimed[0].reclaimed, demand);
                prop_assert!(scheduler.reclaim_expired(deadline).is_empty());
                prop_assert_eq!(scheduler.is_tenant_active("tenant-a", 10_000), Ok(false));
            }
        }

        prop_assert_eq!(scheduler.pool_remaining(), pool);
        prop_assert_eq!(scheduler.schedule_next(10_000), None);
        prop_assert!(scheduler.conservation_invariant_holds());
    }
}
