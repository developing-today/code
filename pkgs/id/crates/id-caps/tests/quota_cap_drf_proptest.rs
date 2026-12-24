#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_caps::quota_cap::{
    DrfScheduler, QuotaCapError, QuotaCapToken, ReclaimReason, ResourceVector,
};
use id_core::jini_lease::{
    LEASE_WIRE_VERSION, LeaseDomain, LeaseFence, LeaseGrant, LeaseId, LeaseToken,
    LocalLeaseWindow,
};
use proptest::prelude::*;

const fn rvec(cpu: u64, mem: u64, sto: u64, ing: u64, egr: u64, slots: u64) -> ResourceVector {
    ResourceVector {
        compute_fuel: cpu,
        memory_bytes: mem,
        storage_bytes: sto,
        ingress_bandwidth_bps: ing,
        egress_bandwidth_bps: egr,
        concurrent_slots: slots,
    }
}

fn mint_lease_and_token(
    root_issuer: &SigningKey,
    grantor: &SigningKey,
    holder: &SigningKey,
    tenant_id: &str,
    limits: ResourceVector,
    ttl_ms: u64,
    epoch: u64,
    nonce: u64,
) -> (LeaseToken, QuotaCapToken) {
    let grantor_pk = grantor.verifying_key().to_bytes();
    let holder_pk = holder.verifying_key().to_bytes();
    let lease_id = LeaseId::derive_deterministic(&grantor_pk, LeaseDomain::Capability, "hub", nonce);
    let grant = LeaseGrant {
        version: LEASE_WIRE_VERSION,
        lease_id,
        domain: LeaseDomain::Capability,
        resource_id: "hub".to_owned(),
        scope_id: format!("tenant:{tenant_id}"),
        scope_digest: [u8::try_from(nonce % 251).unwrap_or(1); 32],
        issuer_pk: grantor_pk,
        holder_pk,
        epoch,
        granted_ttl_ms: ttl_ms,
        renewable: true,
        max_renew_ttl_ms: ttl_ms,
        renewer_delegate_pk: None,
    };
    let lease = LeaseToken::sign(grant, grantor).unwrap();
    let token = QuotaCapToken::issue_root(
        format!("tok-{tenant_id}"),
        tenant_id,
        limits,
        &lease,
        &grantor_pk,
        ttl_ms,
        root_issuer,
        holder_pk,
    )
    .unwrap();
    (lease, token)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn drf_scheduler_conservation_and_release_invariants(
        cap_cpu in 10u64..=1_000,
        cap_mem in 10u64..=1_000,
        d1_cpu in 1u64..=5,
        d1_mem in 1u64..=5,
        d2_cpu in 1u64..=5,
        d2_mem in 1u64..=5,
        max_grants in 1usize..=20,
    ) {
        let pool = rvec(cap_cpu, cap_mem, 1_000, 1_000, 1_000, 100);
        let mut sched = DrfScheduler::new(pool).unwrap();
        prop_assert!(sched.conservation_invariant_holds());

        let root_key = SigningKey::from_bytes(&[11u8; 32]);
        let grantor_key = SigningKey::from_bytes(&[12u8; 32]);
        let h1 = SigningKey::from_bytes(&[13u8; 32]);
        let h2 = SigningKey::from_bytes(&[14u8; 32]);
        let root_pk = root_key.verifying_key().to_bytes();
        let grantor_pk = grantor_key.verifying_key().to_bytes();

        let (lease1, tok1) = mint_lease_and_token(&root_key, &grantor_key, &h1, "t1", pool, 10_000, 1, 1);
        let (lease2, tok2) = mint_lease_and_token(&root_key, &grantor_key, &h2, "t2", pool, 10_000, 1, 2);
        let w1 = LocalLeaseWindow::from_grant(&lease1, 0).unwrap();
        let w2 = LocalLeaseWindow::from_grant(&lease2, 0).unwrap();

        sched.register_tenant(
            "t1",
            &[tok1],
            &root_pk,
            &lease1,
            &grantor_pk,
            w1,
            LeaseFence::new(1),
            rvec(d1_cpu, d1_mem, 1, 1, 1, 1),
            100,
        ).unwrap();
        sched.register_tenant(
            "t2",
            &[tok2],
            &root_pk,
            &lease2,
            &grantor_pk,
            w2,
            LeaseFence::new(1),
            rvec(d2_cpu, d2_mem, 1, 1, 1, 1),
            100,
        ).unwrap();

        let grants = sched.schedule_round(100, max_grants);
        prop_assert!(grants.len() <= max_grants);
        prop_assert!(sched.conservation_invariant_holds());

        // Releasing all allocated capacity for each tenant restores the full pool.
        for tid in ["t1", "t2"] {
            let alloc = sched.tenant_allocated(tid).unwrap();
            let remaining_tenant = sched.release_allocation(tid, alloc).unwrap();
            prop_assert!(remaining_tenant.is_zero());
            prop_assert!(sched.conservation_invariant_holds());
        }
        prop_assert_eq!(sched.pool_remaining(), pool);
    }

    #[test]
    fn drf_scheduler_revocation_and_fence_advance_reclaim_idempotently(
        demand_cpu in 1u64..=10,
        new_epoch in 2u64..=100,
        use_revoke in any::<bool>(),
    ) {
        let pool = rvec(100, 100, 100, 100, 100, 100);
        let mut sched = DrfScheduler::new(pool).unwrap();
        let root_key = SigningKey::from_bytes(&[21u8; 32]);
        let grantor_key = SigningKey::from_bytes(&[22u8; 32]);
        let holder = SigningKey::from_bytes(&[23u8; 32]);
        let root_pk = root_key.verifying_key().to_bytes();
        let grantor_pk = grantor_key.verifying_key().to_bytes();

        let (lease, tok) = mint_lease_and_token(&root_key, &grantor_key, &holder, "t-rev", pool, 5_000, 1, 7);
        let window = LocalLeaseWindow::from_grant(&lease, 0).unwrap();
        sched.register_tenant(
            "t-rev",
            &[tok],
            &root_pk,
            &lease,
            &grantor_pk,
            window,
            LeaseFence::new(1),
            rvec(demand_cpu, 1, 1, 1, 1, 1),
            10,
        ).unwrap();

        let grant = sched.schedule_next(10).unwrap();
        prop_assert_eq!(grant.tenant_id, "t-rev");
        prop_assert!(sched.conservation_invariant_holds());

        let lease_id = lease.lease_id();
        if use_revoke {
            let reclaimed = sched.revoke_lease(&lease_id);
            prop_assert_eq!(reclaimed.len(), 1);
            prop_assert_eq!(reclaimed[0].reason, ReclaimReason::LeaseRevoked);
            // Second revocation is idempotent.
            prop_assert!(sched.revoke_lease(&lease_id).is_empty());
        } else {
            let reclaimed = sched.advance_fence_epoch(&lease_id, new_epoch).unwrap();
            prop_assert_eq!(reclaimed.len(), 1);
            prop_assert_eq!(reclaimed[0].reason, ReclaimReason::FenceAdvanced);
            // Regressing fence epoch is refused.
            prop_assert!(matches!(
                sched.advance_fence_epoch(&lease_id, new_epoch - 1),
                Err(QuotaCapError::FenceEpochRegression { .. })
            ), "expected FenceEpochRegression");
        }

        prop_assert_eq!(sched.pool_remaining(), pool);
        prop_assert!(sched.conservation_invariant_holds());
        prop_assert!(sched.schedule_next(20).is_none());
    }

    #[test]
    fn drf_scheduler_expiry_reclaims_at_deadline_and_rejects_over_release(
        ttl_ms in 100u64..=5_000,
    ) {
        let pool = rvec(50, 50, 50, 50, 50, 50);
        let mut sched = DrfScheduler::new(pool).unwrap();
        let root_key = SigningKey::from_bytes(&[31u8; 32]);
        let grantor_key = SigningKey::from_bytes(&[32u8; 32]);
        let holder = SigningKey::from_bytes(&[33u8; 32]);
        let root_pk = root_key.verifying_key().to_bytes();
        let grantor_pk = grantor_key.verifying_key().to_bytes();

        let (lease, tok) = mint_lease_and_token(&root_key, &grantor_key, &holder, "t-exp", pool, ttl_ms, 1, 9);
        let window = LocalLeaseWindow::from_grant(&lease, 0).unwrap();
        sched.register_tenant(
            "t-exp",
            &[tok],
            &root_pk,
            &lease,
            &grantor_pk,
            window,
            LeaseFence::new(1),
            rvec(5, 5, 5, 5, 5, 1),
            0,
        ).unwrap();

        sched.schedule_next(0).unwrap();
        // Zero demand is rejected.
        prop_assert_eq!(
            sched.allocate_for_demand("t-exp", ResourceVector::ZERO, 1),
            Err(QuotaCapError::ZeroDemand)
        );
        // Releasing more than allocated is rejected.
        prop_assert!(matches!(
            sched.release_allocation("t-exp", rvec(6, 0, 0, 0, 0, 0)),
            Err(QuotaCapError::OverRelease { .. })
        ), "expected OverRelease");
        // Before deadline: no expiry reclamation.
        prop_assert!(sched.reclaim_expired(ttl_ms - 1).is_empty());
        // At deadline: tenant is reclaimed and pool fully restored.
        let expired = sched.reclaim_expired(ttl_ms);
        prop_assert_eq!(expired.len(), 1);
        prop_assert_eq!(expired[0].reason, ReclaimReason::LeaseExpired);
        prop_assert_eq!(sched.pool_remaining(), pool);
        prop_assert!(sched.conservation_invariant_holds());
    }
}
