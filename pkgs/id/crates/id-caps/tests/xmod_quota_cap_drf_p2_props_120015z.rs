//! Pass-2 property-based tests for `id_caps::quota_cap::drf` (`DrfScheduler`).
//!
//! Covers zero-pool-dimension rejection, exact resource conservation across
//! `schedule_next` / `schedule_round`, deterministic lexicographic tie-breaking,
//! `allocate_for_demand` and fail-closed `OverRelease` handling, exact
//! `unregister_tenant` accounting, idempotent `revoke_lease`, monotonic
//! `advance_fence_epoch` with regression rejection, and permanent inactivity
//! after `reclaim_expired` even under clock rewind.
//!
//! Refs #10049, Refs #10050, Refs #6302.

use ed25519_dalek::SigningKey;
use id_caps::quota_cap::{
    DrfScheduler, QuotaCapError, QuotaCapToken, ReclaimReason, ResourceDimension, ResourceVector,
};
use id_core::jini_lease::{
    LEASE_WIRE_VERSION, LeaseDomain, LeaseFence, LeaseGrant, LeaseId, LeaseToken, LocalLeaseWindow,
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

fn key_from_seed(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn mint_lease_and_root_token(
    grantor: &SigningKey,
    root_issuer: &SigningKey,
    holder_pk: [u8; 32],
    token_id: &str,
    scope: &str,
    limits: ResourceVector,
    ttl_ms: u64,
    epoch: u64,
    nonce: u64,
) -> Result<(LeaseToken, QuotaCapToken), TestCaseError> {
    let grantor_pk = grantor.verifying_key().to_bytes();
    let lease_id =
        LeaseId::derive_deterministic(&grantor_pk, LeaseDomain::Capability, "drf-pool", nonce);
    let digest_byte = u8::try_from((nonce % 250) + 1).unwrap_or(1);
    let grant = LeaseGrant {
        version: LEASE_WIRE_VERSION,
        lease_id,
        domain: LeaseDomain::Capability,
        resource_id: String::from("drf-pool"),
        scope_id: String::from(scope),
        scope_digest: [digest_byte; 32],
        issuer_pk: grantor_pk,
        holder_pk,
        epoch,
        granted_ttl_ms: ttl_ms,
        renewable: false,
        max_renew_ttl_ms: 0,
        renewer_delegate_pk: None,
    };
    let Ok(lease) = LeaseToken::sign(grant, grantor) else {
        return Err(TestCaseError::fail("failed to sign LeaseToken"));
    };
    let Ok(token) = QuotaCapToken::issue_root(
        token_id,
        scope,
        limits,
        &lease,
        &grantor_pk,
        ttl_ms,
        root_issuer,
        holder_pk,
    ) else {
        return Err(TestCaseError::fail("failed to issue root QuotaCapToken"));
    };
    Ok((lease, token))
}

fn arb_positive_pool() -> impl Strategy<Value = ResourceVector> {
    (
        100_u64..=10_000_u64,
        100_u64..=10_000_u64,
        100_u64..=10_000_u64,
        100_u64..=10_000_u64,
        100_u64..=10_000_u64,
        10_u64..=500_u64,
    )
        .prop_map(|(c, m, s, i, e, sl)| rvec(c, m, s, i, e, sl))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_new_rejects_any_zero_pool_dimension_and_preserves_conservation(
        pool in arb_positive_pool(),
        zero_idx in 0_usize..ResourceDimension::ALL.len(),
    ) {
        let Ok(scheduler) = DrfScheduler::new(pool) else {
            return Err(TestCaseError::fail("strictly positive pool must construct DrfScheduler"));
        };
        prop_assert_eq!(scheduler.pool_capacity(), pool);
        prop_assert_eq!(scheduler.pool_remaining(), pool);
        prop_assert_eq!(scheduler.pool_allocated(), ResourceVector::ZERO);
        prop_assert!(scheduler.conservation_invariant_holds());
        prop_assert!(scheduler.tenant_ids().is_empty());

        let mut arr = pool.as_array();
        arr[zero_idx] = 0;
        let bad_pool = ResourceVector::from_array(arr);
        let expected_dim = ResourceDimension::ALL[zero_idx];
        prop_assert_eq!(
            DrfScheduler::new(bad_pool).err(),
            Some(QuotaCapError::ZeroPoolDimension {
                dimension: expected_dim,
            })
        );
    }

    #[test]
    fn prop_drf_tie_break_and_conservation_across_schedule_round(
        unit_cpu in 1_u64..=20_u64,
        unit_mem in 1_u64..=20_u64,
        unit_sto in 1_u64..=20_u64,
        unit_ing in 1_u64..=20_u64,
        unit_egr in 1_u64..=20_u64,
        unit_slots in 1_u64..=4_u64,
        pool_mult in 4_u64..=12_u64,
        granted_at in 1_000_u64..=50_000_u64,
    ) {
        let demand = rvec(unit_cpu, unit_mem, unit_sto, unit_ing, unit_egr, unit_slots);
        let pool = rvec(
            unit_cpu * pool_mult,
            unit_mem * pool_mult,
            unit_sto * pool_mult,
            unit_ing * pool_mult,
            unit_egr * pool_mult,
            unit_slots * pool_mult,
        );
        let Ok(mut scheduler) = DrfScheduler::new(pool) else {
            return Err(TestCaseError::fail("failed to create DrfScheduler"));
        };

        let grantor = key_from_seed(21);
        let root_issuer = key_from_seed(22);
        let holder_a = key_from_seed(23);
        let holder_b = key_from_seed(24);
        let grantor_pk = grantor.verifying_key().to_bytes();
        let root_pk = root_issuer.verifying_key().to_bytes();

        let ttl_ms = 60_000_u64;
        let (lease_a, tok_a) = mint_lease_and_root_token(
            &grantor,
            &root_issuer,
            holder_a.verifying_key().to_bytes(),
            "tok-a",
            "world:drf/a",
            pool,
            ttl_ms,
            1,
            101,
        )?;
        let (lease_b, tok_b) = mint_lease_and_root_token(
            &grantor,
            &root_issuer,
            holder_b.verifying_key().to_bytes(),
            "tok-b",
            "world:drf/b",
            pool,
            ttl_ms,
            1,
            102,
        )?;

        let Ok(win_a) = LocalLeaseWindow::from_token(&lease_a, granted_at) else {
            return Err(TestCaseError::fail("failed to anchor win_a"));
        };
        let Ok(win_b) = LocalLeaseWindow::from_token(&lease_b, granted_at) else {
            return Err(TestCaseError::fail("failed to anchor win_b"));
        };

        // Register tenant-b first to verify tie-breaking is by ascending tenant_id, not insertion order.
        prop_assert_eq!(
            scheduler.register_tenant(
                "tenant-b",
                &[tok_b],
                &root_pk,
                &lease_b,
                &grantor_pk,
                win_b,
                LeaseFence::new(1),
                demand,
                granted_at,
            ),
            Ok(())
        );
        prop_assert_eq!(
            scheduler.register_tenant(
                "tenant-a",
                &[tok_a],
                &root_pk,
                &lease_a,
                &grantor_pk,
                win_a,
                LeaseFence::new(1),
                demand,
                granted_at,
            ),
            Ok(())
        );
        prop_assert_eq!(
            scheduler.tenant_ids(),
            vec![String::from("tenant-a"), String::from("tenant-b")]
        );

        let grants = scheduler.schedule_round(granted_at, 4);
        prop_assert_eq!(grants.len(), 4);
        prop_assert_eq!(grants[0].tenant_id.as_str(), "tenant-a");
        prop_assert_eq!(grants[1].tenant_id.as_str(), "tenant-b");
        prop_assert_eq!(grants[2].tenant_id.as_str(), "tenant-a");
        prop_assert_eq!(grants[3].tenant_id.as_str(), "tenant-b");
        prop_assert!(scheduler.conservation_invariant_holds());
        prop_assert_eq!(scheduler.tenant_tasks_allocated("tenant-a"), Some(2));
        prop_assert_eq!(scheduler.tenant_tasks_allocated("tenant-b"), Some(2));
    }

    #[test]
    fn prop_allocate_for_demand_and_over_release_fail_closed(
        pool in arb_positive_pool(),
        cpu in 1_u64..=50_u64,
        mem in 1_u64..=50_u64,
        sto in 1_u64..=50_u64,
        ing in 1_u64..=50_u64,
        egr in 1_u64..=50_u64,
        slots in 1_u64..=5_u64,
        over_dim in 0_usize..ResourceDimension::ALL.len(),
        granted_at in 1_000_u64..=50_000_u64,
    ) {
        let demand = rvec(cpu, mem, sto, ing, egr, slots);
        let Ok(mut scheduler) = DrfScheduler::new(pool) else {
            return Err(TestCaseError::fail("failed to create DrfScheduler"));
        };
        let grantor = key_from_seed(31);
        let root_issuer = key_from_seed(32);
        let holder = key_from_seed(33);
        let grantor_pk = grantor.verifying_key().to_bytes();
        let root_pk = root_issuer.verifying_key().to_bytes();

        let (lease, tok) = mint_lease_and_root_token(
            &grantor,
            &root_issuer,
            holder.verifying_key().to_bytes(),
            "tok-alloc",
            "world:alloc",
            pool,
            60_000,
            1,
            201,
        )?;
        let Ok(win) = LocalLeaseWindow::from_token(&lease, granted_at) else {
            return Err(TestCaseError::fail("failed to anchor window"));
        };
        prop_assert_eq!(
            scheduler.register_tenant(
                "tenant-alloc",
                &[tok],
                &root_pk,
                &lease,
                &grantor_pk,
                win,
                LeaseFence::new(1),
                demand,
                granted_at,
            ),
            Ok(())
        );

        prop_assert_eq!(
            scheduler.allocate_for_demand("tenant-alloc", ResourceVector::ZERO, granted_at),
            Err(QuotaCapError::ZeroDemand)
        );
        let Ok(grant) = scheduler.allocate_for_demand("tenant-alloc", demand, granted_at) else {
            return Err(TestCaseError::fail("valid demand must succeed"));
        };
        prop_assert_eq!(grant.granted, demand);
        prop_assert_eq!(grant.new_allocated, demand);
        prop_assert!(scheduler.conservation_invariant_holds());

        let rem_before = scheduler.pool_remaining();
        let mut over_arr = demand.as_array();
        over_arr[over_dim] = over_arr[over_dim].saturating_add(1);
        let over_release = ResourceVector::from_array(over_arr);

        prop_assert_eq!(
            scheduler.release_allocation("tenant-alloc", over_release),
            Err(QuotaCapError::OverRelease {
                dimension: ResourceDimension::ALL[over_dim],
                allocated: demand.as_array()[over_dim],
                released: over_arr[over_dim],
            })
        );
        prop_assert_eq!(scheduler.tenant_allocated("tenant-alloc"), Some(demand));
        prop_assert_eq!(scheduler.pool_remaining(), rem_before);
        prop_assert!(scheduler.conservation_invariant_holds());

        prop_assert_eq!(
            scheduler.release_allocation("tenant-alloc", demand),
            Ok(ResourceVector::ZERO)
        );
        prop_assert_eq!(scheduler.pool_remaining(), pool);
        prop_assert!(scheduler.conservation_invariant_holds());
    }

    #[test]
    fn prop_unregister_tenant_returns_exact_allocation_and_rejects_unknown(
        pool in arb_positive_pool(),
        tasks in 1_usize..=3_usize,
        granted_at in 1_000_u64..=50_000_u64,
    ) {
        let demand = rvec(10, 10, 10, 10, 10, 1);
        let Ok(mut scheduler) = DrfScheduler::new(pool) else {
            return Err(TestCaseError::fail("failed to create DrfScheduler"));
        };
        let grantor = key_from_seed(41);
        let root_issuer = key_from_seed(42);
        let holder = key_from_seed(43);
        let grantor_pk = grantor.verifying_key().to_bytes();
        let root_pk = root_issuer.verifying_key().to_bytes();

        let (lease, tok) = mint_lease_and_root_token(
            &grantor,
            &root_issuer,
            holder.verifying_key().to_bytes(),
            "tok-unreg",
            "world:unreg",
            pool,
            60_000,
            1,
            301,
        )?;
        let Ok(win) = LocalLeaseWindow::from_token(&lease, granted_at) else {
            return Err(TestCaseError::fail("failed to anchor window"));
        };
        prop_assert_eq!(
            scheduler.register_tenant(
                "tenant-unreg",
                &[tok],
                &root_pk,
                &lease,
                &grantor_pk,
                win,
                LeaseFence::new(1),
                demand,
                granted_at,
            ),
            Ok(())
        );

        let grants = scheduler.schedule_round(granted_at, tasks);
        prop_assert_eq!(grants.len(), tasks);
        let expected_held = scheduler
            .tenant_allocated("tenant-unreg")
            .unwrap_or(ResourceVector::ZERO);

        prop_assert_eq!(scheduler.unregister_tenant("tenant-unreg"), Ok(expected_held));
        prop_assert_eq!(scheduler.pool_remaining(), pool);
        prop_assert!(scheduler.conservation_invariant_holds());
        prop_assert!(scheduler.tenant_ids().is_empty());
        prop_assert_eq!(
            scheduler.unregister_tenant("tenant-unreg"),
            Err(QuotaCapError::UnknownTenant {
                tenant_id: String::from("tenant-unreg"),
            })
        );
    }

    #[test]
    fn prop_revoke_lease_halts_and_reclaims_idempotently(
        pool in arb_positive_pool(),
        granted_at in 1_000_u64..=50_000_u64,
        nonce in 1_u64..=1_000_u64,
    ) {
        let demand = rvec(10, 10, 10, 10, 10, 1);
        let Ok(mut scheduler) = DrfScheduler::new(pool) else {
            return Err(TestCaseError::fail("failed to create DrfScheduler"));
        };
        let grantor = key_from_seed(51);
        let root_issuer = key_from_seed(52);
        let holder = key_from_seed(53);
        let grantor_pk = grantor.verifying_key().to_bytes();
        let root_pk = root_issuer.verifying_key().to_bytes();

        let (lease, tok) = mint_lease_and_root_token(
            &grantor,
            &root_issuer,
            holder.verifying_key().to_bytes(),
            "tok-rev",
            "world:rev",
            pool,
            60_000,
            1,
            nonce,
        )?;
        let Ok(win) = LocalLeaseWindow::from_token(&lease, granted_at) else {
            return Err(TestCaseError::fail("failed to anchor window"));
        };
        prop_assert_eq!(
            scheduler.register_tenant(
                "tenant-rev",
                &[tok],
                &root_pk,
                &lease,
                &grantor_pk,
                win,
                LeaseFence::new(1),
                demand,
                granted_at,
            ),
            Ok(())
        );
        prop_assert!(scheduler.schedule_next(granted_at).is_some());

        let lease_id = lease.lease_id();
        let reclaimed_first = scheduler.revoke_lease(&lease_id);
        prop_assert_eq!(reclaimed_first.len(), 1);
        prop_assert_eq!(reclaimed_first[0].tenant_id.as_str(), "tenant-rev");
        prop_assert_eq!(reclaimed_first[0].reclaimed, demand);
        prop_assert_eq!(reclaimed_first[0].reason, ReclaimReason::LeaseRevoked);
        prop_assert_eq!(scheduler.pool_remaining(), pool);
        prop_assert!(scheduler.conservation_invariant_holds());
        prop_assert_eq!(scheduler.is_tenant_active("tenant-rev", granted_at), Ok(false));
        prop_assert!(scheduler.schedule_next(granted_at).is_none());

        let reclaimed_second = scheduler.revoke_lease(&lease_id);
        prop_assert!(reclaimed_second.is_empty());
        prop_assert!(scheduler.conservation_invariant_holds());
    }

    #[test]
    fn prop_advance_fence_epoch_monotonic_reclaim_and_regression_rejection(
        pool in arb_positive_pool(),
        epoch in 1_u64..=100_u64,
        delta in 1_u64..=50_u64,
        granted_at in 1_000_u64..=50_000_u64,
    ) {
        let demand = rvec(10, 10, 10, 10, 10, 1);
        let Ok(mut scheduler) = DrfScheduler::new(pool) else {
            return Err(TestCaseError::fail("failed to create DrfScheduler"));
        };
        let grantor = key_from_seed(61);
        let root_issuer = key_from_seed(62);
        let holder = key_from_seed(63);
        let grantor_pk = grantor.verifying_key().to_bytes();
        let root_pk = root_issuer.verifying_key().to_bytes();

        let (lease, tok) = mint_lease_and_root_token(
            &grantor,
            &root_issuer,
            holder.verifying_key().to_bytes(),
            "tok-fence",
            "world:fence",
            pool,
            60_000,
            epoch,
            401,
        )?;
        let Ok(win) = LocalLeaseWindow::from_token(&lease, granted_at) else {
            return Err(TestCaseError::fail("failed to anchor window"));
        };
        prop_assert_eq!(
            scheduler.register_tenant(
                "tenant-fence",
                &[tok],
                &root_pk,
                &lease,
                &grantor_pk,
                win,
                LeaseFence::new(epoch),
                demand,
                granted_at,
            ),
            Ok(())
        );
        prop_assert!(scheduler.schedule_next(granted_at).is_some());

        let lease_id = lease.lease_id();
        let next_epoch = epoch.saturating_add(delta);
        let Ok(reclaimed) = scheduler.advance_fence_epoch(&lease_id, next_epoch) else {
            return Err(TestCaseError::fail("monotonic epoch advance must succeed"));
        };
        prop_assert_eq!(reclaimed.len(), 1);
        prop_assert_eq!(reclaimed[0].reclaimed, demand);
        prop_assert_eq!(reclaimed[0].reason, ReclaimReason::StaleLeaseEpoch);
        prop_assert_eq!(scheduler.pool_remaining(), pool);
        prop_assert!(scheduler.conservation_invariant_holds());
        prop_assert_eq!(scheduler.is_tenant_active("tenant-fence", granted_at), Ok(false));

        prop_assert_eq!(
            scheduler.advance_fence_epoch(&lease_id, next_epoch - 1),
            Err(QuotaCapError::FenceEpochRegression {
                current_epoch: next_epoch,
                requested_epoch: next_epoch - 1,
            })
        );
        prop_assert_eq!(scheduler.advance_fence_epoch(&lease_id, next_epoch), Ok(Vec::new()));
    }

    #[test]
    fn prop_reclaim_expired_permanent_inactivity_even_on_clock_rewind(
        pool in arb_positive_pool(),
        granted_at in 1_000_u64..=50_000_u64,
        ttl_ms in 10_000_u64..=120_000_u64,
        over_ms in 0_u64..=10_000_u64,
    ) {
        let demand = rvec(10, 10, 10, 10, 10, 1);
        let Ok(mut scheduler) = DrfScheduler::new(pool) else {
            return Err(TestCaseError::fail("failed to create DrfScheduler"));
        };
        let grantor = key_from_seed(71);
        let root_issuer = key_from_seed(72);
        let holder = key_from_seed(73);
        let grantor_pk = grantor.verifying_key().to_bytes();
        let root_pk = root_issuer.verifying_key().to_bytes();

        let (lease, tok) = mint_lease_and_root_token(
            &grantor,
            &root_issuer,
            holder.verifying_key().to_bytes(),
            "tok-exp",
            "world:exp",
            pool,
            ttl_ms,
            1,
            501,
        )?;
        let Ok(win) = LocalLeaseWindow::from_token(&lease, granted_at) else {
            return Err(TestCaseError::fail("failed to anchor window"));
        };
        prop_assert_eq!(
            scheduler.register_tenant(
                "tenant-exp",
                &[tok],
                &root_pk,
                &lease,
                &grantor_pk,
                win,
                LeaseFence::new(1),
                demand,
                granted_at,
            ),
            Ok(())
        );
        prop_assert!(scheduler.schedule_next(granted_at).is_some());

        // Before expiry: nothing reclaimed, tenant still active.
        let before_deadline = granted_at + ttl_ms - 1;
        prop_assert!(scheduler.reclaim_expired(before_deadline).is_empty());
        prop_assert_eq!(scheduler.is_tenant_active("tenant-exp", before_deadline), Ok(true));

        // At/after expiry: reclaimed once, stays permanently inactive even if clock rewinds.
        let expired_at = granted_at + ttl_ms + over_ms;
        let reclaimed = scheduler.reclaim_expired(expired_at);
        prop_assert_eq!(reclaimed.len(), 1);
        prop_assert_eq!(reclaimed[0].reclaimed, demand);
        prop_assert_eq!(reclaimed[0].reason, ReclaimReason::LeaseExpired);
        prop_assert_eq!(scheduler.pool_remaining(), pool);
        prop_assert!(scheduler.conservation_invariant_holds());

        // Clock rewind cannot resurrect a reclaimed tenant.
        prop_assert_eq!(scheduler.is_tenant_active("tenant-exp", granted_at), Ok(false));
        prop_assert!(scheduler.schedule_next(granted_at).is_none());
        prop_assert!(scheduler.reclaim_expired(expired_at).is_empty());
    }
}
