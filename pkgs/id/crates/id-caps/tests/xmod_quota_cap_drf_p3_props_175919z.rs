//! Pass-3 property-based tests for `id_caps::quota_cap::DrfScheduler` (`IDEA-0639`, `#15577`).
//!
//! Pins zero-pool-dimension rejection, deterministic lexicographic tie-breaking,
//! fail-closed over-release protection, atomic `unregister_tenant` reclamation,
//! idempotent `revoke_lease`, monotonic `advance_fence_epoch` with regression
//! refusal, and permanent `reclaim_expired` under backwards clock probes.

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

fn mint_lease_and_token(
    root_issuer: &SigningKey,
    grantor: &SigningKey,
    holder: &SigningKey,
    tenant_id: &str,
    limits: ResourceVector,
    ttl_ms: u64,
    epoch: u64,
    nonce: u64,
) -> Result<(LeaseToken, QuotaCapToken), TestCaseError> {
    let grantor_pk = grantor.verifying_key().to_bytes();
    let holder_pk = holder.verifying_key().to_bytes();
    let lease_id =
        LeaseId::derive_deterministic(&grantor_pk, LeaseDomain::Capability, "hub", nonce);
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
    let Ok(lease) = LeaseToken::sign(grant, grantor) else {
        return Err(TestCaseError::fail("LeaseToken::sign failed"));
    };
    let Ok(token) = QuotaCapToken::issue_root(
        format!("tok-{tenant_id}"),
        tenant_id,
        limits,
        &lease,
        &grantor_pk,
        ttl_ms,
        root_issuer,
        holder_pk,
    ) else {
        return Err(TestCaseError::fail("QuotaCapToken::issue_root failed"));
    };
    Ok((lease, token))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn prop_zero_pool_dimension_rejected_with_first_zero_dimension(
        zero_idx in 0_usize..6_usize,
        base_val in 1_u64..=10_000_u64,
    ) {
        let mut pool = rvec(base_val, base_val, base_val, base_val, base_val, base_val);
        let expected_dim = match zero_idx {
            0 => {
                pool.compute_fuel = 0;
                ResourceDimension::ComputeFuel
            }
            1 => {
                pool.memory_bytes = 0;
                ResourceDimension::MemoryBytes
            }
            2 => {
                pool.storage_bytes = 0;
                ResourceDimension::StorageBytes
            }
            3 => {
                pool.ingress_bandwidth_bps = 0;
                ResourceDimension::IngressBandwidthBps
            }
            4 => {
                pool.egress_bandwidth_bps = 0;
                ResourceDimension::EgressBandwidthBps
            }
            _ => {
                pool.concurrent_slots = 0;
                ResourceDimension::ConcurrentSlots
            }
        };
        let Err(err) = DrfScheduler::new(pool) else {
            return Err(TestCaseError::fail("zero pool dimension must be rejected"));
        };
        prop_assert_eq!(err, QuotaCapError::ZeroPoolDimension { dimension: expected_dim });
    }

    #[test]
    fn prop_tie_break_strictly_lexicographic_and_conserves_pool(
        demand_cpu in 1_u64..=10_u64,
        demand_mem in 1_u64..=10_u64,
        rounds in 1_usize..=6_usize,
    ) {
        let pool = rvec(200, 200, 200, 200, 200, 200);
        let Ok(mut sched) = DrfScheduler::new(pool) else {
            return Err(TestCaseError::fail("DrfScheduler::new failed"));
        };

        let root = SigningKey::from_bytes(&[1_u8; 32]);
        let grantor = SigningKey::from_bytes(&[2_u8; 32]);
        let h_a = SigningKey::from_bytes(&[3_u8; 32]);
        let h_b = SigningKey::from_bytes(&[4_u8; 32]);
        let root_pk = root.verifying_key().to_bytes();
        let grantor_pk = grantor.verifying_key().to_bytes();

        let (lease_b, tok_b) = mint_lease_and_token(&root, &grantor, &h_b, "beta", pool, 10_000, 1, 10)?;
        let (lease_a, tok_a) = mint_lease_and_token(&root, &grantor, &h_a, "alpha", pool, 10_000, 1, 11)?;
        let Ok(win_b) = LocalLeaseWindow::from_token(&lease_b, 0) else {
            return Err(TestCaseError::fail("LocalLeaseWindow failed for beta"));
        };
        let Ok(win_a) = LocalLeaseWindow::from_token(&lease_a, 0) else {
            return Err(TestCaseError::fail("LocalLeaseWindow failed for alpha"));
        };

        let demand = rvec(demand_cpu, demand_mem, 1, 1, 1, 1);
        if sched.register_tenant("beta", &[tok_b], &root_pk, &lease_b, &grantor_pk, win_b, LeaseFence::new(1), demand, 50).is_err() {
            return Err(TestCaseError::fail("register beta failed"));
        }
        if sched.register_tenant("alpha", &[tok_a], &root_pk, &lease_a, &grantor_pk, win_a, LeaseFence::new(1), demand, 50).is_err() {
            return Err(TestCaseError::fail("register alpha failed"));
        }

        prop_assert_eq!(sched.tenant_ids(), vec!["alpha".to_owned(), "beta".to_owned()]);
        let grants = sched.schedule_round(50, rounds * 2);
        prop_assert_eq!(grants.len(), rounds * 2);
        for (idx, grant) in grants.iter().enumerate() {
            let expected = if idx % 2 == 0 { "alpha" } else { "beta" };
            prop_assert_eq!(&grant.tenant_id, expected);
        }
        prop_assert!(sched.conservation_invariant_holds());
        prop_assert_eq!(
            sched.pool_allocated().checked_add(sched.pool_remaining()),
            Some(sched.pool_capacity())
        );
    }

    #[test]
    fn prop_over_release_fails_closed_without_mutating_state(
        alloc_cpu in 1_u64..=50_u64,
        extra in 1_u64..=50_u64,
    ) {
        let pool = rvec(500, 500, 500, 500, 500, 500);
        let Ok(mut sched) = DrfScheduler::new(pool) else {
            return Err(TestCaseError::fail("DrfScheduler::new failed"));
        };
        let root = SigningKey::from_bytes(&[5_u8; 32]);
        let grantor = SigningKey::from_bytes(&[6_u8; 32]);
        let holder = SigningKey::from_bytes(&[7_u8; 32]);
        let root_pk = root.verifying_key().to_bytes();
        let grantor_pk = grantor.verifying_key().to_bytes();
        let (lease, tok) = mint_lease_and_token(&root, &grantor, &holder, "t1", pool, 10_000, 1, 20)?;
        let Ok(win) = LocalLeaseWindow::from_token(&lease, 0) else {
            return Err(TestCaseError::fail("LocalLeaseWindow failed"));
        };
        let demand = rvec(alloc_cpu, 10, 10, 10, 10, 1);
        if sched.register_tenant("t1", &[tok], &root_pk, &lease, &grantor_pk, win, LeaseFence::new(1), demand, 10).is_err() {
            return Err(TestCaseError::fail("register_tenant failed"));
        }
        if sched.allocate_for_demand("t1", demand, 10).is_err() {
            return Err(TestCaseError::fail("allocate_for_demand failed"));
        }

        let before_alloc = sched.tenant_allocated("t1");
        let before_rem = sched.pool_remaining();
        let over = rvec(alloc_cpu + extra, 0, 0, 0, 0, 0);
        let Err(err) = sched.release_allocation("t1", over) else {
            return Err(TestCaseError::fail("over-release must fail closed"));
        };
        prop_assert_eq!(
            err,
            QuotaCapError::OverRelease {
                dimension: ResourceDimension::ComputeFuel,
                allocated: alloc_cpu,
                released: alloc_cpu + extra,
            }
        );
        prop_assert_eq!(sched.tenant_allocated("t1"), before_alloc);
        prop_assert_eq!(sched.pool_remaining(), before_rem);
        prop_assert!(sched.conservation_invariant_holds());
    }

    #[test]
    fn prop_unregister_tenant_returns_exact_allocation_and_conserves_pool(
        steps in 1_usize..=5_usize,
        cpu_step in 1_u64..=20_u64,
    ) {
        let pool = rvec(500, 500, 500, 500, 500, 500);
        let Ok(mut sched) = DrfScheduler::new(pool) else {
            return Err(TestCaseError::fail("DrfScheduler::new failed"));
        };
        let root = SigningKey::from_bytes(&[8_u8; 32]);
        let grantor = SigningKey::from_bytes(&[9_u8; 32]);
        let holder = SigningKey::from_bytes(&[10_u8; 32]);
        let root_pk = root.verifying_key().to_bytes();
        let grantor_pk = grantor.verifying_key().to_bytes();
        let (lease, tok) = mint_lease_and_token(&root, &grantor, &holder, "t-unreg", pool, 10_000, 1, 30)?;
        let Ok(win) = LocalLeaseWindow::from_token(&lease, 0) else {
            return Err(TestCaseError::fail("LocalLeaseWindow failed"));
        };
        let demand = rvec(cpu_step, 5, 5, 5, 5, 1);
        if sched.register_tenant("t-unreg", &[tok], &root_pk, &lease, &grantor_pk, win, LeaseFence::new(1), demand, 10).is_err() {
            return Err(TestCaseError::fail("register_tenant failed"));
        }
        let _ = sched.schedule_round(10, steps);
        let Some(held) = sched.tenant_allocated("t-unreg") else {
            return Err(TestCaseError::fail("tenant_allocated missing"));
        };

        let Ok(returned) = sched.unregister_tenant("t-unreg") else {
            return Err(TestCaseError::fail("unregister_tenant failed"));
        };
        prop_assert_eq!(returned, held);
        prop_assert_eq!(sched.pool_remaining(), pool);
        prop_assert!(sched.tenant_ids().is_empty());
        prop_assert!(sched.conservation_invariant_holds());
        prop_assert_eq!(
            sched.unregister_tenant("t-unreg"),
            Err(QuotaCapError::UnknownTenant {
                tenant_id: "t-unreg".to_owned(),
            })
        );
    }

    #[test]
    fn prop_revoke_lease_is_idempotent_and_permanently_blocks_allocation(
        cpu_step in 1_u64..=25_u64,
    ) {
        let pool = rvec(400, 400, 400, 400, 400, 400);
        let Ok(mut sched) = DrfScheduler::new(pool) else {
            return Err(TestCaseError::fail("DrfScheduler::new failed"));
        };
        let root = SigningKey::from_bytes(&[15_u8; 32]);
        let grantor = SigningKey::from_bytes(&[16_u8; 32]);
        let holder = SigningKey::from_bytes(&[17_u8; 32]);
        let root_pk = root.verifying_key().to_bytes();
        let grantor_pk = grantor.verifying_key().to_bytes();
        let (lease, tok) = mint_lease_and_token(&root, &grantor, &holder, "t-rev", pool, 10_000, 1, 40)?;
        let lease_id = lease.lease_id();
        let Ok(win) = LocalLeaseWindow::from_token(&lease, 0) else {
            return Err(TestCaseError::fail("LocalLeaseWindow failed"));
        };
        let demand = rvec(cpu_step, 4, 4, 4, 4, 1);
        if sched.register_tenant("t-rev", &[tok], &root_pk, &lease, &grantor_pk, win, LeaseFence::new(1), demand, 10).is_err() {
            return Err(TestCaseError::fail("register_tenant failed"));
        }
        if sched.allocate_for_demand("t-rev", demand, 10).is_err() {
            return Err(TestCaseError::fail("allocate_for_demand failed"));
        }

        let first = sched.revoke_lease(&lease_id);
        prop_assert_eq!(first.len(), 1);
        prop_assert_eq!(first[0].reason, ReclaimReason::LeaseRevoked);
        prop_assert_eq!(first[0].reclaimed, demand);
        prop_assert_eq!(sched.pool_remaining(), pool);
        prop_assert_eq!(sched.tenant_allocated("t-rev"), Some(ResourceVector::ZERO));
        prop_assert_eq!(sched.tenant_tasks_allocated("t-rev"), Some(0));
        prop_assert_eq!(sched.is_tenant_active("t-rev", 10), Ok(false));
        prop_assert_eq!(
            sched.allocate_for_demand("t-rev", demand, 10),
            Err(QuotaCapError::LeaseRevoked { lease_id })
        );
        prop_assert!(sched.revoke_lease(&lease_id).is_empty());
        prop_assert!(sched.conservation_invariant_holds());
    }

    #[test]
    fn prop_fence_epoch_monotonicity_rejects_regression_and_reclaims_stale(
        base_epoch in 1_u64..=50_u64,
        advance_by in 1_u64..=20_u64,
    ) {
        let pool = rvec(400, 400, 400, 400, 400, 400);
        let Ok(mut sched) = DrfScheduler::new(pool) else {
            return Err(TestCaseError::fail("DrfScheduler::new failed"));
        };
        let root = SigningKey::from_bytes(&[21_u8; 32]);
        let grantor = SigningKey::from_bytes(&[22_u8; 32]);
        let holder = SigningKey::from_bytes(&[23_u8; 32]);
        let root_pk = root.verifying_key().to_bytes();
        let grantor_pk = grantor.verifying_key().to_bytes();
        let (lease, tok) = mint_lease_and_token(&root, &grantor, &holder, "t-fence", pool, 10_000, base_epoch, 50)?;
        let lease_id = lease.lease_id();
        let Ok(win) = LocalLeaseWindow::from_token(&lease, 0) else {
            return Err(TestCaseError::fail("LocalLeaseWindow failed"));
        };
        let demand = rvec(10, 10, 10, 10, 10, 1);
        if sched.register_tenant("t-fence", &[tok], &root_pk, &lease, &grantor_pk, win, LeaseFence::new(base_epoch), demand, 10).is_err() {
            return Err(TestCaseError::fail("register_tenant failed"));
        }
        if sched.allocate_for_demand("t-fence", demand, 10).is_err() {
            return Err(TestCaseError::fail("allocate_for_demand failed"));
        }

        let new_epoch = base_epoch + advance_by;
        let Ok(reclaimed) = sched.advance_fence_epoch(&lease_id, new_epoch) else {
            return Err(TestCaseError::fail("advance_fence_epoch failed"));
        };
        prop_assert_eq!(reclaimed.len(), 1);
        prop_assert_eq!(reclaimed[0].reason, ReclaimReason::StaleLeaseEpoch);
        prop_assert_eq!(reclaimed[0].reclaimed, demand);
        prop_assert_eq!(sched.pool_remaining(), pool);
        prop_assert_eq!(
            sched.allocate_for_demand("t-fence", demand, 10),
            Err(QuotaCapError::StaleLeaseEpoch {
                presented: base_epoch,
                active: new_epoch,
            })
        );
        prop_assert_eq!(sched.advance_fence_epoch(&lease_id, new_epoch), Ok(Vec::new()));
        prop_assert_eq!(
            sched.advance_fence_epoch(&lease_id, new_epoch - 1),
            Err(QuotaCapError::FenceEpochRegression {
                current_epoch: new_epoch,
                requested_epoch: new_epoch - 1,
            })
        );
        prop_assert!(sched.conservation_invariant_holds());
    }

    #[test]
    fn prop_reclaim_expired_is_permanent_even_if_clock_steps_back(
        granted_at in 100_u64..=1_000_u64,
        ttl_ms in 100_u64..=5_000_u64,
    ) {
        let pool = rvec(400, 400, 400, 400, 400, 400);
        let Ok(mut sched) = DrfScheduler::new(pool) else {
            return Err(TestCaseError::fail("DrfScheduler::new failed"));
        };
        let root = SigningKey::from_bytes(&[31_u8; 32]);
        let grantor = SigningKey::from_bytes(&[32_u8; 32]);
        let holder = SigningKey::from_bytes(&[33_u8; 32]);
        let root_pk = root.verifying_key().to_bytes();
        let grantor_pk = grantor.verifying_key().to_bytes();
        let (lease, tok) = mint_lease_and_token(&root, &grantor, &holder, "t-exp", pool, ttl_ms, 1, 60)?;
        let Ok(win) = LocalLeaseWindow::from_token(&lease, granted_at) else {
            return Err(TestCaseError::fail("LocalLeaseWindow failed"));
        };
        let demand = rvec(15, 15, 15, 15, 15, 1);
        if sched.register_tenant("t-exp", &[tok], &root_pk, &lease, &grantor_pk, win, LeaseFence::new(1), demand, granted_at).is_err() {
            return Err(TestCaseError::fail("register_tenant failed"));
        }

        // Before anchor: inactive and ClockBeforeWindowAnchor
        prop_assert_eq!(sched.is_tenant_active("t-exp", granted_at - 1), Ok(false));
        prop_assert_eq!(
            sched.allocate_for_demand("t-exp", demand, granted_at - 1),
            Err(QuotaCapError::ClockBeforeWindowAnchor {
                anchor_mono_ms: granted_at,
                now_mono_ms: granted_at - 1,
            })
        );

        // Inside window: active and admits
        prop_assert_eq!(sched.is_tenant_active("t-exp", granted_at), Ok(true));
        if sched.allocate_for_demand("t-exp", demand, granted_at).is_err() {
            return Err(TestCaseError::fail("allocate_for_demand at anchor failed"));
        }

        // At exact deadline: expired and reclaimed permanently
        let deadline = granted_at + ttl_ms;
        let reclaimed = sched.reclaim_expired(deadline);
        prop_assert_eq!(reclaimed.len(), 1);
        prop_assert_eq!(reclaimed[0].reason, ReclaimReason::LeaseExpired);
        prop_assert_eq!(reclaimed[0].reclaimed, demand);
        prop_assert_eq!(sched.pool_remaining(), pool);

        // Stepping clock back to granted_at does NOT resurrect the reclaimed tenant
        prop_assert_eq!(sched.is_tenant_active("t-exp", granted_at), Ok(false));
        prop_assert_eq!(
            sched.allocate_for_demand("t-exp", demand, granted_at),
            Err(QuotaCapError::LeaseExpired {
                now_mono_ms: granted_at,
                deadline_mono_ms: deadline,
            })
        );
        prop_assert!(sched.reclaim_expired(deadline).is_empty());
        prop_assert!(sched.conservation_invariant_holds());
    }
}
