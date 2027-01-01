//! `WANTS_PROTOCOL.md` vs `id_caps::quota_cap::drf` drift-check contract suite.
//!
//! Pins the public zero-float Dominant Resource Fairness scheduler
//! (`DrfScheduler`, `AllocationGrant`, `ReclaimReason`, `ReclaimedTenant`)
//! contracts of `pkgs/id/crates/id-caps/src/quota_cap/drf.rs`
//! (`IDEA-0639`, `#15577`, `#6487`; `Refs #20792`, `Refs #20785`, `Refs #28216`).
//!
//! Currently `pkgs/id/crates/id-caps/WANTS_PROTOCOL.md` (`## 2. Enforced Limits`)
//! has 0 mentions of `DrfScheduler`, `ReclaimReason`, `AllocationGrant`, or the
//! exact resource-conservation and lease-reclamation invariants.

use ed25519_dalek::SigningKey;
use id_caps::quota_cap::{
    DrfScheduler, ExactShare, MAX_QUOTA_TOKEN_ID_BYTES, QuotaCapError, QuotaCapToken,
    ReclaimReason, ResourceDimension, ResourceVector,
};
use id_core::jini_lease::{
    LEASE_WIRE_VERSION, LeaseDomain, LeaseFence, LeaseGrant, LeaseId, LeaseToken,
};

fn key_from_seed(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

const fn vec6(
    compute_fuel: u64,
    memory_bytes: u64,
    storage_bytes: u64,
    ingress_bandwidth_bps: u64,
    egress_bandwidth_bps: u64,
    concurrent_slots: u64,
) -> ResourceVector {
    ResourceVector {
        compute_fuel,
        memory_bytes,
        storage_bytes,
        ingress_bandwidth_bps,
        egress_bandwidth_bps,
        concurrent_slots,
    }
}

fn mint_lease(
    grantor: &SigningKey,
    holder_pk: [u8; 32],
    ttl_ms: u64,
    epoch: u64,
    nonce: u64,
) -> Result<LeaseToken, String> {
    let issuer_pk = grantor.verifying_key().to_bytes();
    let lease_id = LeaseId::derive_deterministic(&issuer_pk, LeaseDomain::Capability, "drf", nonce);
    let digest_byte = u8::try_from((nonce % 250) + 1).unwrap_or(1);
    let grant = LeaseGrant {
        version: LEASE_WIRE_VERSION,
        lease_id,
        domain: LeaseDomain::Capability,
        resource_id: "drf".to_owned(),
        scope_id: format!("tenant:{nonce}"),
        scope_digest: [digest_byte; 32],
        issuer_pk,
        holder_pk,
        epoch,
        granted_ttl_ms: ttl_ms,
        renewable: true,
        max_renew_ttl_ms: ttl_ms,
        renewer_delegate_pk: None,
    };
    LeaseToken::sign(grant, grantor).map_err(|err| format!("LeaseToken::sign failed: {err}"))
}

#[test]
fn new_rejects_zero_pool_dimension_and_initial_conservation() -> Result<(), String> {
    let base = vec6(100, 200, 300, 400, 500, 10);
    for dim in ResourceDimension::ALL {
        let mut bad = base;
        match dim {
            ResourceDimension::ComputeFuel => bad.compute_fuel = 0,
            ResourceDimension::MemoryBytes => bad.memory_bytes = 0,
            ResourceDimension::StorageBytes => bad.storage_bytes = 0,
            ResourceDimension::IngressBandwidthBps => bad.ingress_bandwidth_bps = 0,
            ResourceDimension::EgressBandwidthBps => bad.egress_bandwidth_bps = 0,
            ResourceDimension::ConcurrentSlots => bad.concurrent_slots = 0,
        }
        match DrfScheduler::new(bad) {
            Err(err @ QuotaCapError::ZeroPoolDimension { dimension }) if dimension == dim => {
                assert_eq!(err.code(), "zero_pool_dimension");
            }
            other => {
                return Err(format!(
                    "expected ZeroPoolDimension({dim:?}), got {other:?}"
                ));
            }
        }
    }

    let sched =
        DrfScheduler::new(base).map_err(|err| format!("DrfScheduler::new failed: {err}"))?;
    assert_eq!(sched.pool_capacity(), base);
    assert_eq!(sched.pool_remaining(), base);
    assert_eq!(sched.pool_allocated(), ResourceVector::ZERO);
    assert!(sched.conservation_invariant_holds());
    assert!(sched.tenant_ids().is_empty());

    Ok(())
}

#[test]
fn register_tenant_validation_monotonic_fence_merge_and_unregister() -> Result<(), String> {
    let grantor = key_from_seed(11);
    let grantor_pk = grantor.verifying_key().to_bytes();
    let root_issuer = key_from_seed(12);
    let root_issuer_pk = root_issuer.verifying_key().to_bytes();
    let holder = key_from_seed(13);
    let holder_pk = holder.verifying_key().to_bytes();

    let pool = vec6(1_000, 2_000, 3_000, 4_000, 5_000, 20);
    let mut sched =
        DrfScheduler::new(pool).map_err(|err| format!("DrfScheduler::new failed: {err}"))?;

    let lease_a = mint_lease(&grantor, holder_pk, 30_000, 1, 101)?;
    let win_a = lease_a
        .anchor_local(1_000)
        .map_err(|err| format!("anchor_local failed: {err}"))?;
    let limits = vec6(500, 1_000, 1_500, 2_000, 2_500, 10);
    let demand = vec6(100, 200, 300, 400, 500, 1);

    let tok_a = QuotaCapToken::issue_root(
        "tok-reg-a",
        "tenant/a",
        limits,
        &lease_a,
        &grantor_pk,
        30_000,
        &root_issuer,
        holder_pk,
    )
    .map_err(|err| format!("issue_root failed: {err}"))?;

    // Invalid tenant_id rejected.
    let long_id = "t".repeat(MAX_QUOTA_TOKEN_ID_BYTES + 1);
    for bad_tid in ["", "  ", long_id.as_str(), "bad\x00id"] {
        match sched.register_tenant(
            bad_tid,
            std::slice::from_ref(&tok_a),
            &root_issuer_pk,
            &lease_a,
            &grantor_pk,
            win_a,
            LeaseFence::new(1),
            demand,
            1_500,
        ) {
            Err(
                err @ QuotaCapError::InvalidField {
                    field: "tenant_id", ..
                },
            ) => {
                assert_eq!(err.code(), "invalid_field");
            }
            other => {
                return Err(format!(
                    "expected InvalidField(tenant_id) for {bad_tid:?}, got {other:?}"
                ));
            }
        }
    }

    // Zero task_demand rejected.
    match sched.register_tenant(
        "zeta",
        std::slice::from_ref(&tok_a),
        &root_issuer_pk,
        &lease_a,
        &grantor_pk,
        win_a,
        LeaseFence::new(1),
        ResourceVector::ZERO,
        1_500,
    ) {
        Err(err @ QuotaCapError::ZeroDemand) => assert_eq!(err.code(), "zero_demand"),
        other => return Err(format!("expected ZeroDemand, got {other:?}")),
    }

    // Register out of alphabetical order ("zeta", then "alpha").
    sched
        .register_tenant(
            "zeta",
            std::slice::from_ref(&tok_a),
            &root_issuer_pk,
            &lease_a,
            &grantor_pk,
            win_a,
            LeaseFence::new(1),
            demand,
            1_500,
        )
        .map_err(|err| format!("register zeta failed: {err}"))?;

    // Duplicate tenant rejected.
    match sched.register_tenant(
        "zeta",
        std::slice::from_ref(&tok_a),
        &root_issuer_pk,
        &lease_a,
        &grantor_pk,
        win_a,
        LeaseFence::new(1),
        demand,
        1_500,
    ) {
        Err(ref err @ QuotaCapError::DuplicateTenant { ref tenant_id }) if tenant_id == "zeta" => {
            assert_eq!(err.code(), "duplicate_tenant");
        }
        other => return Err(format!("expected DuplicateTenant(zeta), got {other:?}")),
    }

    let lease_b = mint_lease(&grantor, holder_pk, 30_000, 1, 102)?;
    let win_b = lease_b
        .anchor_local(1_000)
        .map_err(|err| format!("anchor_local(b) failed: {err}"))?;
    let tok_b = QuotaCapToken::issue_root(
        "tok-reg-b",
        "tenant/b",
        limits,
        &lease_b,
        &grantor_pk,
        30_000,
        &root_issuer,
        holder_pk,
    )
    .map_err(|err| format!("issue_root(b) failed: {err}"))?;

    sched
        .register_tenant(
            "alpha",
            std::slice::from_ref(&tok_b),
            &root_issuer_pk,
            &lease_b,
            &grantor_pk,
            win_b,
            LeaseFence::new(1),
            demand,
            1_500,
        )
        .map_err(|err| format!("register alpha failed: {err}"))?;

    assert_eq!(
        sched.tenant_ids(),
        vec!["alpha".to_owned(), "zeta".to_owned()]
    );
    assert_eq!(sched.tenant_allocated("alpha"), Some(ResourceVector::ZERO));
    assert_eq!(sched.tenant_tasks_allocated("alpha"), Some(0));
    assert_eq!(sched.tenant_dominant_share("alpha"), Some(ExactShare::ZERO));
    assert_eq!(sched.tenant_limits("alpha"), Some(limits));
    assert!(
        sched
            .is_tenant_active("alpha", 1_500)
            .map_err(|err| format!("is_tenant_active failed: {err}"))?
    );
    match sched.is_tenant_active("ghost", 1_500) {
        Err(ref err @ QuotaCapError::UnknownTenant { ref tenant_id }) if tenant_id == "ghost" => {
            assert_eq!(err.code(), "unknown_tenant");
        }
        other => return Err(format!("expected UnknownTenant(ghost), got {other:?}")),
    }

    // set_tenant_demand validation and update.
    match sched.set_tenant_demand("alpha", ResourceVector::ZERO) {
        Err(err @ QuotaCapError::ZeroDemand) => assert_eq!(err.code(), "zero_demand"),
        other => {
            return Err(format!(
                "expected ZeroDemand on set_tenant_demand, got {other:?}"
            ));
        }
    }
    match sched.set_tenant_demand("ghost", demand) {
        Err(err @ QuotaCapError::UnknownTenant { .. }) => assert_eq!(err.code(), "unknown_tenant"),
        other => {
            return Err(format!(
                "expected UnknownTenant on set_tenant_demand, got {other:?}"
            ));
        }
    }
    sched
        .set_tenant_demand("alpha", vec6(50, 100, 150, 200, 250, 1))
        .map_err(|err| format!("set_tenant_demand failed: {err}"))?;

    // Monotonic fence merge: advancing fence on lease_a blocks registering another epoch-1 tenant
    // even if caller supplies LeaseFence::new(1).
    let _ = sched
        .advance_fence_epoch(&lease_a.lease_id(), 2)
        .map_err(|err| format!("advance_fence_epoch failed: {err}"))?;
    match sched.register_tenant(
        "zeta-2",
        std::slice::from_ref(&tok_a),
        &root_issuer_pk,
        &lease_a,
        &grantor_pk,
        win_a,
        LeaseFence::new(1),
        demand,
        1_500,
    ) {
        Err(
            err @ QuotaCapError::StaleLeaseEpoch {
                presented: 1,
                active: 2,
            },
        ) => {
            assert_eq!(err.code(), "stale_lease_epoch");
        }
        other => return Err(format!("expected StaleLeaseEpoch(1/2), got {other:?}")),
    }

    // Allocate to alpha, then unregister and confirm atomic pool restoration.
    let grant = sched
        .allocate_for_demand("alpha", vec6(50, 100, 150, 200, 250, 1), 1_600)
        .map_err(|err| format!("allocate_for_demand failed: {err}"))?;
    assert_eq!(grant.tasks_allocated, 1);
    let returned = sched
        .unregister_tenant("alpha")
        .map_err(|err| format!("unregister_tenant failed: {err}"))?;
    assert_eq!(returned, vec6(50, 100, 150, 200, 250, 1));
    assert_eq!(sched.pool_remaining(), pool);
    assert!(sched.conservation_invariant_holds());
    match sched.unregister_tenant("alpha") {
        Err(err @ QuotaCapError::UnknownTenant { .. }) => assert_eq!(err.code(), "unknown_tenant"),
        other => {
            return Err(format!(
                "expected UnknownTenant on second unregister, got {other:?}"
            ));
        }
    }

    Ok(())
}

#[test]
fn schedule_next_and_round_drf_fairness_lexicographic_tie_break() -> Result<(), String> {
    let grantor = key_from_seed(21);
    let grantor_pk = grantor.verifying_key().to_bytes();
    let root_issuer = key_from_seed(22);
    let root_issuer_pk = root_issuer.verifying_key().to_bytes();
    let holder = key_from_seed(23);
    let holder_pk = holder.verifying_key().to_bytes();

    // Classic Ghodsi et al. ratios scaled by 100 on compute_fuel (900) and memory_bytes (1800).
    let pool = vec6(900, 1_800, 10_000, 10_000, 10_000, 100);
    let mut sched =
        DrfScheduler::new(pool).map_err(|err| format!("DrfScheduler::new failed: {err}"))?;

    let lease_a = mint_lease(&grantor, holder_pk, 60_000, 1, 201)?;
    let lease_b = mint_lease(&grantor, holder_pk, 60_000, 1, 202)?;
    let win_a = lease_a
        .anchor_local(1_000)
        .map_err(|err| format!("anchor_local(a) failed: {err}"))?;
    let win_b = lease_b
        .anchor_local(1_000)
        .map_err(|err| format!("anchor_local(b) failed: {err}"))?;

    let tok_a = QuotaCapToken::issue_root(
        "tok-drf-a",
        "tenant/a",
        pool,
        &lease_a,
        &grantor_pk,
        60_000,
        &root_issuer,
        holder_pk,
    )
    .map_err(|err| format!("issue_root(a) failed: {err}"))?;
    let tok_b = QuotaCapToken::issue_root(
        "tok-drf-b",
        "tenant/b",
        pool,
        &lease_b,
        &grantor_pk,
        60_000,
        &root_issuer,
        holder_pk,
    )
    .map_err(|err| format!("issue_root(b) failed: {err}"))?;

    // a-mem: dominant dim MemoryBytes = 400 / 1800 = 2/9 per task.
    // b-cpu: dominant dim ComputeFuel = 300 / 900 = 1/3 per task.
    sched
        .register_tenant(
            "b-cpu",
            std::slice::from_ref(&tok_b),
            &root_issuer_pk,
            &lease_b,
            &grantor_pk,
            win_b,
            LeaseFence::new(1),
            vec6(300, 100, 1, 1, 1, 1),
            1_500,
        )
        .map_err(|err| format!("register b-cpu failed: {err}"))?;
    sched
        .register_tenant(
            "a-mem",
            std::slice::from_ref(&tok_a),
            &root_issuer_pk,
            &lease_a,
            &grantor_pk,
            win_a,
            LeaseFence::new(1),
            vec6(100, 400, 1, 1, 1, 1),
            1_500,
        )
        .map_err(|err| format!("register a-mem failed: {err}"))?;

    // Step 1: tie at 0/1 -> lexicographically smallest "a-mem" wins (share becomes 2/9).
    let g1 = sched
        .schedule_next(2_000)
        .ok_or_else(|| "expected grant 1".to_owned())?;
    assert_eq!(g1.tenant_id, "a-mem");
    assert_eq!(g1.dominant_dimension, ResourceDimension::MemoryBytes);
    assert_eq!(
        g1.new_dominant_share,
        ExactShare::new(2, 9).ok_or_else(|| "ExactShare::new(2,9) failed".to_owned())?
    );
    assert_eq!(g1.tasks_allocated, 1);
    assert!(sched.conservation_invariant_holds());

    // Step 2: b-cpu at 0/1 < a-mem at 2/9 -> "b-cpu" wins (share becomes 1/3).
    let g2 = sched
        .schedule_next(2_000)
        .ok_or_else(|| "expected grant 2".to_owned())?;
    assert_eq!(g2.tenant_id, "b-cpu");
    assert_eq!(g2.dominant_dimension, ResourceDimension::ComputeFuel);
    assert_eq!(
        g2.new_dominant_share,
        ExactShare::new(1, 3).ok_or_else(|| "ExactShare::new(1,3) failed".to_owned())?
    );
    assert_eq!(g2.tasks_allocated, 1);

    // Step 3: a-mem at 2/9 < b-cpu at 1/3 -> "a-mem" wins (share becomes 4/9).
    let g3 = sched
        .schedule_next(2_000)
        .ok_or_else(|| "expected grant 3".to_owned())?;
    assert_eq!(g3.tenant_id, "a-mem");
    assert_eq!(g3.tasks_allocated, 2);

    // Remaining round capped at 10 runs to pool saturation without violating conservation.
    let rest = sched.schedule_round(2_000, 10);
    assert!(!rest.is_empty());
    assert!(sched.schedule_next(2_000).is_none());
    assert!(sched.conservation_invariant_holds());

    Ok(())
}

#[test]
fn allocate_for_demand_and_fail_closed_over_release() -> Result<(), String> {
    let grantor = key_from_seed(31);
    let grantor_pk = grantor.verifying_key().to_bytes();
    let root_issuer = key_from_seed(32);
    let root_issuer_pk = root_issuer.verifying_key().to_bytes();
    let holder = key_from_seed(33);
    let holder_pk = holder.verifying_key().to_bytes();

    let pool = vec6(1_000, 1_000, 1_000, 1_000, 1_000, 10);
    let mut sched =
        DrfScheduler::new(pool).map_err(|err| format!("DrfScheduler::new failed: {err}"))?;

    let lease = mint_lease(&grantor, holder_pk, 20_000, 1, 301)?;
    let win = lease
        .anchor_local(1_000)
        .map_err(|err| format!("anchor_local failed: {err}"))?;
    let tok_limits = vec6(600, 1_000, 1_000, 1_000, 1_000, 10);
    let tok = QuotaCapToken::issue_root(
        "tok-alloc",
        "tenant/alloc",
        tok_limits,
        &lease,
        &grantor_pk,
        20_000,
        &root_issuer,
        holder_pk,
    )
    .map_err(|err| format!("issue_root failed: {err}"))?;

    sched
        .register_tenant(
            "t1",
            std::slice::from_ref(&tok),
            &root_issuer_pk,
            &lease,
            &grantor_pk,
            win,
            LeaseFence::new(1),
            vec6(100, 100, 100, 100, 100, 1),
            1_500,
        )
        .map_err(|err| format!("register t1 failed: {err}"))?;

    // Clock before anchor rejected.
    match sched.allocate_for_demand("t1", vec6(100, 0, 0, 0, 0, 0), 999) {
        Err(
            err @ QuotaCapError::ClockBeforeWindowAnchor {
                anchor_mono_ms: 1_000,
                now_mono_ms: 999,
            },
        ) => {
            assert_eq!(err.code(), "clock_before_window_anchor");
        }
        other => return Err(format!("expected ClockBeforeWindowAnchor, got {other:?}")),
    }

    // Quota ceiling exceeded on compute_fuel (601 > 600).
    match sched.allocate_for_demand("t1", vec6(601, 0, 0, 0, 0, 0), 1_500) {
        Err(
            err @ QuotaCapError::QuotaCeilingExceeded {
                dimension: ResourceDimension::ComputeFuel,
                requested_total: 601,
                ceiling: 600,
            },
        ) => assert_eq!(err.code(), "quota_ceiling_exceeded"),
        other => return Err(format!("expected QuotaCeilingExceeded, got {other:?}")),
    }

    // Allocate 400 fuel + 700 memory, then request 400 memory (exceeds pool remaining 300, within token 1000).
    let g = sched
        .allocate_for_demand("t1", vec6(400, 700, 0, 0, 0, 2), 1_500)
        .map_err(|err| format!("allocate_for_demand failed: {err}"))?;
    assert_eq!(g.new_allocated, vec6(400, 700, 0, 0, 0, 2));

    let lease_2 = mint_lease(&grantor, holder_pk, 20_000, 1, 302)?;
    let win_2 = lease_2
        .anchor_local(1_000)
        .map_err(|err| format!("anchor_local(2) failed: {err}"))?;
    let tok_2 = QuotaCapToken::issue_root(
        "tok-alloc-2",
        "tenant/alloc2",
        pool,
        &lease_2,
        &grantor_pk,
        20_000,
        &root_issuer,
        holder_pk,
    )
    .map_err(|err| format!("issue_root(2) failed: {err}"))?;
    sched
        .register_tenant(
            "t2",
            std::slice::from_ref(&tok_2),
            &root_issuer_pk,
            &lease_2,
            &grantor_pk,
            win_2,
            LeaseFence::new(1),
            vec6(100, 100, 100, 100, 100, 1),
            1_500,
        )
        .map_err(|err| format!("register t2 failed: {err}"))?;

    match sched.allocate_for_demand("t2", vec6(0, 400, 0, 0, 0, 0), 1_500) {
        Err(
            err @ QuotaCapError::PoolCapacityExhausted {
                dimension: ResourceDimension::MemoryBytes,
                requested: 400,
                available: 300,
            },
        ) => assert_eq!(err.code(), "pool_capacity_exhausted"),
        other => return Err(format!("expected PoolCapacityExhausted, got {other:?}")),
    }

    // Fail-closed over-release: 401 > 400 compute_fuel leaves state completely unchanged.
    let before_rem = sched.pool_remaining();
    match sched.release_allocation("t1", vec6(401, 100, 0, 0, 0, 0)) {
        Err(
            err @ QuotaCapError::OverRelease {
                dimension: ResourceDimension::ComputeFuel,
                allocated: 400,
                released: 401,
            },
        ) => assert_eq!(err.code(), "over_release"),
        other => return Err(format!("expected OverRelease, got {other:?}")),
    }
    assert_eq!(sched.pool_remaining(), before_rem);
    assert_eq!(
        sched.tenant_allocated("t1"),
        Some(vec6(400, 700, 0, 0, 0, 2))
    );

    // Valid partial release updates both tenant and pool accurately.
    let after = sched
        .release_allocation("t1", vec6(150, 200, 0, 0, 0, 1))
        .map_err(|err| format!("release_allocation failed: {err}"))?;
    assert_eq!(after, vec6(250, 500, 0, 0, 0, 1));
    assert!(sched.conservation_invariant_holds());

    Ok(())
}

#[test]
fn revoke_lease_and_advance_fence_epoch_reclamation_idempotency() -> Result<(), String> {
    let grantor = key_from_seed(41);
    let grantor_pk = grantor.verifying_key().to_bytes();
    let root_issuer = key_from_seed(42);
    let root_issuer_pk = root_issuer.verifying_key().to_bytes();
    let holder = key_from_seed(43);
    let holder_pk = holder.verifying_key().to_bytes();

    let pool = vec6(1_000, 1_000, 1_000, 1_000, 1_000, 10);
    let mut sched =
        DrfScheduler::new(pool).map_err(|err| format!("DrfScheduler::new failed: {err}"))?;

    let lease_rev = mint_lease(&grantor, holder_pk, 30_000, 1, 401)?;
    let lease_fence = mint_lease(&grantor, holder_pk, 30_000, 2, 402)?;
    let win_rev = lease_rev
        .anchor_local(1_000)
        .map_err(|err| format!("anchor_local(rev) failed: {err}"))?;
    let win_fence = lease_fence
        .anchor_local(1_000)
        .map_err(|err| format!("anchor_local(fence) failed: {err}"))?;

    let tok_rev = QuotaCapToken::issue_root(
        "tok-rev",
        "tenant/rev",
        pool,
        &lease_rev,
        &grantor_pk,
        30_000,
        &root_issuer,
        holder_pk,
    )
    .map_err(|err| format!("issue_root(rev) failed: {err}"))?;
    let tok_fence = QuotaCapToken::issue_root(
        "tok-fence",
        "tenant/fence",
        pool,
        &lease_fence,
        &grantor_pk,
        30_000,
        &root_issuer,
        holder_pk,
    )
    .map_err(|err| format!("issue_root(fence) failed: {err}"))?;

    sched
        .register_tenant(
            "rev-tenant",
            std::slice::from_ref(&tok_rev),
            &root_issuer_pk,
            &lease_rev,
            &grantor_pk,
            win_rev,
            LeaseFence::new(1),
            vec6(100, 100, 100, 100, 100, 1),
            1_500,
        )
        .map_err(|err| format!("register rev-tenant failed: {err}"))?;
    sched
        .register_tenant(
            "fence-tenant",
            std::slice::from_ref(&tok_fence),
            &root_issuer_pk,
            &lease_fence,
            &grantor_pk,
            win_fence,
            LeaseFence::new(2),
            vec6(100, 100, 100, 100, 100, 1),
            1_500,
        )
        .map_err(|err| format!("register fence-tenant failed: {err}"))?;

    let _ = sched
        .allocate_for_demand("rev-tenant", vec6(200, 0, 0, 0, 0, 1), 1_500)
        .map_err(|err| format!("alloc rev-tenant failed: {err}"))?;
    let _ = sched
        .allocate_for_demand("fence-tenant", vec6(300, 0, 0, 0, 0, 2), 1_500)
        .map_err(|err| format!("alloc fence-tenant failed: {err}"))?;

    // Revoke lease_rev -> reclaims rev-tenant, leaves fence-tenant intact, idempotent on repeat.
    let reclaimed_rev = sched.revoke_lease(&lease_rev.lease_id());
    assert_eq!(reclaimed_rev.len(), 1);
    assert_eq!(reclaimed_rev[0].tenant_id, "rev-tenant");
    assert_eq!(reclaimed_rev[0].reclaimed, vec6(200, 0, 0, 0, 0, 1));
    assert_eq!(reclaimed_rev[0].reason, ReclaimReason::LeaseRevoked);
    assert_eq!(
        sched.tenant_allocated("rev-tenant"),
        Some(ResourceVector::ZERO)
    );
    assert_eq!(sched.tenant_tasks_allocated("rev-tenant"), Some(0));
    assert!(sched.revoke_lease(&lease_rev.lease_id()).is_empty());
    assert!(
        sched
            .is_tenant_active("fence-tenant", 1_500)
            .map_err(|err| format!("is_tenant_active failed: {err}"))?
    );

    // Fence regression rejected (1 < 2).
    match sched.advance_fence_epoch(&lease_fence.lease_id(), 1) {
        Err(
            err @ QuotaCapError::FenceEpochRegression {
                current_epoch: 2,
                requested_epoch: 1,
            },
        ) => {
            assert_eq!(err.code(), "fence_epoch_regression");
        }
        other => return Err(format!("expected FenceEpochRegression(2/1), got {other:?}")),
    }

    // Advance fence to 3 -> reclaims fence-tenant (epoch 2 < 3), idempotent on repeat.
    let reclaimed_fence = sched
        .advance_fence_epoch(&lease_fence.lease_id(), 3)
        .map_err(|err| format!("advance_fence_epoch(3) failed: {err}"))?;
    assert_eq!(reclaimed_fence.len(), 1);
    assert_eq!(reclaimed_fence[0].tenant_id, "fence-tenant");
    assert_eq!(reclaimed_fence[0].reclaimed, vec6(300, 0, 0, 0, 0, 2));
    assert_eq!(reclaimed_fence[0].reason, ReclaimReason::StaleLeaseEpoch);
    assert!(
        sched
            .advance_fence_epoch(&lease_fence.lease_id(), 3)
            .map_err(|err| format!("repeat advance_fence_epoch failed: {err}"))?
            .is_empty()
    );
    assert_eq!(sched.pool_remaining(), pool);
    assert!(sched.conservation_invariant_holds());

    Ok(())
}

#[test]
fn reclaim_expired_effective_leaf_deadline_and_permanent_inactivity() -> Result<(), String> {
    let grantor = key_from_seed(51);
    let grantor_pk = grantor.verifying_key().to_bytes();
    let root_issuer = key_from_seed(52);
    let root_issuer_pk = root_issuer.verifying_key().to_bytes();
    let holder_a = key_from_seed(53);
    let holder_a_pk = holder_a.verifying_key().to_bytes();
    let holder_b = key_from_seed(54);
    let holder_b_pk = holder_b.verifying_key().to_bytes();

    let pool = vec6(1_000, 1_000, 1_000, 1_000, 1_000, 10);
    let mut sched =
        DrfScheduler::new(pool).map_err(|err| format!("DrfScheduler::new failed: {err}"))?;

    let lease = mint_lease(&grantor, holder_a_pk, 60_000, 1, 501)?;
    let win = lease
        .anchor_local(1_000)
        .map_err(|err| format!("anchor_local failed: {err}"))?;

    let root = QuotaCapToken::issue_root(
        "tok-exp-root",
        "tenant/exp",
        pool,
        &lease,
        &grantor_pk,
        60_000,
        &root_issuer,
        holder_a_pk,
    )
    .map_err(|err| format!("issue_root failed: {err}"))?;

    // Attenuated leaf has 5_000 ms TTL -> effective deadline = 1_000 + 5_000 = 6_000.
    let child = root
        .attenuate(
            "tok-exp-child",
            "tenant/exp/worker",
            vec6(500, 500, 500, 500, 500, 5),
            5_000,
            &holder_a,
            holder_b_pk,
        )
        .map_err(|err| format!("attenuate failed: {err}"))?;

    sched
        .register_tenant(
            "child-worker",
            &[root, child],
            &root_issuer_pk,
            &lease,
            &grantor_pk,
            win,
            LeaseFence::new(1),
            vec6(100, 100, 100, 100, 100, 1),
            1_500,
        )
        .map_err(|err| format!("register child-worker failed: {err}"))?;

    // Active at 5_999 (1 ms before leaf effective deadline).
    assert!(
        sched
            .is_tenant_active("child-worker", 5_999)
            .map_err(|err| format!("is_tenant_active(5999) failed: {err}"))?
    );
    let _ = sched
        .allocate_for_demand("child-worker", vec6(200, 200, 0, 0, 0, 2), 5_999)
        .map_err(|err| format!("allocate at 5_999 failed: {err}"))?;

    // Expired at 6_000 (far before parent lease deadline 61_000).
    assert!(
        !sched
            .is_tenant_active("child-worker", 6_000)
            .map_err(|err| format!("is_tenant_active(6000) failed: {err}"))?
    );
    assert!(sched.schedule_next(6_000).is_none());

    let reclaimed = sched.reclaim_expired(6_000);
    assert_eq!(reclaimed.len(), 1);
    assert_eq!(reclaimed[0].tenant_id, "child-worker");
    assert_eq!(reclaimed[0].reclaimed, vec6(200, 200, 0, 0, 0, 2));
    assert_eq!(reclaimed[0].reason, ReclaimReason::LeaseExpired);
    assert_eq!(sched.pool_remaining(), pool);
    assert!(sched.conservation_invariant_holds());

    // Idempotent second reclaim returns empty.
    assert!(sched.reclaim_expired(6_000).is_empty());

    // Permanent inactivity: earlier clock (2_000) cannot resurrect a reclaimed tenant.
    assert!(
        !sched
            .is_tenant_active("child-worker", 2_000)
            .map_err(|err| format!("is_tenant_active(2000) failed: {err}"))?
    );
    match sched.allocate_for_demand("child-worker", vec6(100, 0, 0, 0, 0, 0), 2_000) {
        Err(
            err @ QuotaCapError::LeaseExpired {
                now_mono_ms: 2_000,
                deadline_mono_ms: 6_000,
            },
        ) => {
            assert_eq!(err.code(), "lease_expired");
        }
        other => {
            return Err(format!(
                "expected LeaseExpired on resurrected clock, got {other:?}"
            ));
        }
    }

    Ok(())
}

// ---- fix-forward r11 content-compare union (published/wants-protocol-drift-20261225-140839-quota-cap-drf-contract-v1) ----
// Assertions unique to this generation, composed onto the generation
// already on main; main's items above are untouched. Provenance:
// run-2026-12-22-aggregate/compare_cc_r11.json + analyze_cc_r11.json.

#[test]
fn allocate_for_demand_and_fail_closed_over_release_cc11() -> Result<(), String> {
    let grantor = key_from_seed(31);
    let grantor_pk = grantor.verifying_key().to_bytes();
    let root_issuer = key_from_seed(32);
    let root_issuer_pk = root_issuer.verifying_key().to_bytes();
    let holder = key_from_seed(33);
    let holder_pk = holder.verifying_key().to_bytes();

    let pool = vec6(1_000, 1_000, 1_000, 1_000, 1_000, 10);
    let mut sched =
        DrfScheduler::new(pool).map_err(|err| format!("DrfScheduler::new failed: {err}"))?;

    let lease = mint_lease(&grantor, holder_pk, 20_000, 1, 301)?;
    let win = lease
        .anchor_local(1_000)
        .map_err(|err| format!("anchor_local failed: {err}"))?;
    let tok_limits = vec6(600, 1_000, 1_000, 1_000, 1_000, 10);
    let tok = QuotaCapToken::issue_root(
        "tok-alloc",
        "tenant/alloc",
        tok_limits,
        &lease,
        &grantor_pk,
        20_000,
        &root_issuer,
        holder_pk,
    )
    .map_err(|err| format!("issue_root failed: {err}"))?;

    sched
        .register_tenant(
            "t1",
            std::slice::from_ref(&tok),
            &root_issuer_pk,
            &lease,
            &grantor_pk,
            win,
            LeaseFence::new(1),
            vec6(100, 100, 100, 100, 100, 1),
            1_500,
        )
        .map_err(|err| format!("register t1 failed: {err}"))?;

    // Clock before anchor rejected.
    match sched.allocate_for_demand("t1", vec6(100, 0, 0, 0, 0, 0), 999) {
        Err(
            err @ QuotaCapError::ClockBeforeWindowAnchor {
                anchor_mono_ms: 1_000,
                now_mono_ms: 999,
            },
        ) => {
            assert_eq!(err.code(), "clock_before_window_anchor");
        }
        other => return Err(format!("expected ClockBeforeWindowAnchor, got {other:?}")),
    }

    // Quota ceiling exceeded on compute_fuel (601 > 600).
    match sched.allocate_for_demand("t1", vec6(601, 0, 0, 0, 0, 0), 1_500) {
        Err(
            err @ QuotaCapError::QuotaCeilingExceeded {
                dimension: ResourceDimension::ComputeFuel,
                requested_total: 601,
                ceiling: 600,
            },
        ) => assert_eq!(err.code(), "quota_ceiling_exceeded"),
        other => return Err(format!("expected QuotaCeilingExceeded, got {other:?}")),
    }

    // Allocate 400 fuel + 700 memory, then request 400 memory (exceeds pool remaining 300, within token 1000).
    let g = sched
        .allocate_for_demand("t1", vec6(400, 700, 0, 0, 0, 2), 1_500)
        .map_err(|err| format!("allocate_for_demand failed: {err}"))?;
    assert_eq!(g.new_allocated, vec6(400, 700, 0, 0, 0, 2));

    let lease_2 = mint_lease(&grantor, holder_pk, 20_000, 1, 302)?;
    let win_2 = lease_2
        .anchor_local(1_000)
        .map_err(|err| format!("anchor_local(2) failed: {err}"))?;
    let tok_2 = QuotaCapToken::issue_root(
        "tok-alloc-2",
        "tenant/alloc2",
        pool,
        &lease_2,
        &grantor_pk,
        20_000,
        &root_issuer,
        holder_pk,
    )
    .map_err(|err| format!("issue_root(2) failed: {err}"))?;
    sched
        .register_tenant(
            "t2",
            std::slice::from_ref(&tok_2),
            &root_issuer_pk,
            &lease_2,
            &grantor_pk,
            win_2,
            LeaseFence::new(1),
            vec6(100, 100, 100, 100, 100, 1),
            1_500,
        )
        .map_err(|err| format!("register t2 failed: {err}"))?;

    match sched.allocate_for_demand("t2", vec6(0, 400, 0, 0, 0, 0), 1_500) {
        Err(
            err @ QuotaCapError::PoolCapacityExhausted {
                dimension: ResourceDimension::MemoryBytes,
                requested: 400,
                available: 300,
            },
        ) => assert_eq!(err.code(), "pool_capacity_exhausted"),
        other => return Err(format!("expected PoolCapacityExhausted, got {other:?}")),
    }

    // Fail-closed over-release: 401 > 400 compute_fuel leaves state completely unchanged.
    let before_rem = sched.pool_remaining();
    match sched.release_allocation("t1", vec6(401, 100, 0, 0, 0, 0)) {
        Err(
            err @ QuotaCapError::OverRelease {
                dimension: ResourceDimension::ComputeFuel,
                allocated: 400,
                released: 401,
            },
        ) => assert_eq!(err.code(), "over_release"),
        other => return Err(format!("expected OverRelease, got {other:?}")),
    }
    assert_eq!(sched.pool_remaining(), before_rem);
    assert_eq!(
        sched.tenant_allocated("t1"),
        Some(vec6(400, 700, 0, 0, 0, 2))
    );

    // Valid partial release updates both tenant and pool accurately.
    let after = sched
        .release_allocation("t1", vec6(150, 200, 0, 0, 0, 1))
        .map_err(|err| format!("release_allocation failed: {err}"))?;
    assert_eq!(after, vec6(250, 500, 0, 0, 0, 1));
    assert!(sched.conservation_invariant_holds());

    Ok(())
}

#[test]
fn reclaim_expired_effective_leaf_deadline_and_permanent_inactivity_cc11() -> Result<(), String> {
    let grantor = key_from_seed(51);
    let grantor_pk = grantor.verifying_key().to_bytes();
    let root_issuer = key_from_seed(52);
    let root_issuer_pk = root_issuer.verifying_key().to_bytes();
    let holder_a = key_from_seed(53);
    let holder_a_pk = holder_a.verifying_key().to_bytes();
    let holder_b = key_from_seed(54);
    let holder_b_pk = holder_b.verifying_key().to_bytes();

    let pool = vec6(1_000, 1_000, 1_000, 1_000, 1_000, 10);
    let mut sched =
        DrfScheduler::new(pool).map_err(|err| format!("DrfScheduler::new failed: {err}"))?;

    let lease = mint_lease(&grantor, holder_a_pk, 60_000, 1, 501)?;
    let win = lease
        .anchor_local(1_000)
        .map_err(|err| format!("anchor_local failed: {err}"))?;

    let root = QuotaCapToken::issue_root(
        "tok-exp-root",
        "tenant/exp",
        pool,
        &lease,
        &grantor_pk,
        60_000,
        &root_issuer,
        holder_a_pk,
    )
    .map_err(|err| format!("issue_root failed: {err}"))?;

    // Attenuated leaf has 5_000 ms TTL -> effective deadline = 1_000 + 5_000 = 6_000.
    let child = root
        .attenuate(
            "tok-exp-child",
            "tenant/exp/worker",
            vec6(500, 500, 500, 500, 500, 5),
            5_000,
            &holder_a,
            holder_b_pk,
        )
        .map_err(|err| format!("attenuate failed: {err}"))?;

    sched
        .register_tenant(
            "child-worker",
            &[root, child],
            &root_issuer_pk,
            &lease,
            &grantor_pk,
            win,
            LeaseFence::new(1),
            vec6(100, 100, 100, 100, 100, 1),
            1_500,
        )
        .map_err(|err| format!("register child-worker failed: {err}"))?;

    // Active at 5_999 (1 ms before leaf effective deadline).
    assert!(
        sched
            .is_tenant_active("child-worker", 5_999)
            .map_err(|err| format!("is_tenant_active(5999) failed: {err}"))?
    );
    let _ = sched
        .allocate_for_demand("child-worker", vec6(200, 200, 0, 0, 0, 2), 5_999)
        .map_err(|err| format!("allocate at 5_999 failed: {err}"))?;

    // Expired at 6_000 (far before parent lease deadline 61_000).
    assert!(
        !sched
            .is_tenant_active("child-worker", 6_000)
            .map_err(|err| format!("is_tenant_active(6000) failed: {err}"))?
    );
    assert!(sched.schedule_next(6_000).is_none());

    let reclaimed = sched.reclaim_expired(6_000);
    assert_eq!(reclaimed.len(), 1);
    assert_eq!(reclaimed[0].tenant_id, "child-worker");
    assert_eq!(reclaimed[0].reclaimed, vec6(200, 200, 0, 0, 0, 2));
    assert_eq!(reclaimed[0].reason, ReclaimReason::LeaseExpired);
    assert_eq!(sched.pool_remaining(), pool);
    assert!(sched.conservation_invariant_holds());

    // Idempotent second reclaim returns empty.
    assert!(sched.reclaim_expired(6_000).is_empty());

    // Permanent inactivity: earlier clock (2_000) cannot resurrect a reclaimed tenant.
    assert!(
        !sched
            .is_tenant_active("child-worker", 2_000)
            .map_err(|err| format!("is_tenant_active(2000) failed: {err}"))?
    );
    match sched.allocate_for_demand("child-worker", vec6(100, 0, 0, 0, 0, 0), 2_000) {
        Err(
            err @ QuotaCapError::LeaseExpired {
                now_mono_ms: 2_000,
                deadline_mono_ms: 6_000,
            },
        ) => {
            assert_eq!(err.code(), "lease_expired");
        }
        other => {
            return Err(format!(
                "expected LeaseExpired on resurrected clock, got {other:?}"
            ));
        }
    }

    Ok(())
}

#[test]
fn register_tenant_validation_monotonic_fence_merge_and_unregister_cc11() -> Result<(), String> {
    let grantor = key_from_seed(11);
    let grantor_pk = grantor.verifying_key().to_bytes();
    let root_issuer = key_from_seed(12);
    let root_issuer_pk = root_issuer.verifying_key().to_bytes();
    let holder = key_from_seed(13);
    let holder_pk = holder.verifying_key().to_bytes();

    let pool = vec6(1_000, 2_000, 3_000, 4_000, 5_000, 20);
    let mut sched =
        DrfScheduler::new(pool).map_err(|err| format!("DrfScheduler::new failed: {err}"))?;

    let lease_a = mint_lease(&grantor, holder_pk, 30_000, 1, 101)?;
    let win_a = lease_a
        .anchor_local(1_000)
        .map_err(|err| format!("anchor_local failed: {err}"))?;
    let limits = vec6(500, 1_000, 1_500, 2_000, 2_500, 10);
    let demand = vec6(100, 200, 300, 400, 500, 1);

    let tok_a = QuotaCapToken::issue_root(
        "tok-reg-a",
        "tenant/a",
        limits,
        &lease_a,
        &grantor_pk,
        30_000,
        &root_issuer,
        holder_pk,
    )
    .map_err(|err| format!("issue_root failed: {err}"))?;

    // Invalid tenant_id rejected.
    let long_id = "t".repeat(MAX_QUOTA_TOKEN_ID_BYTES + 1);
    for bad_tid in ["", "  ", long_id.as_str(), "bad\x00id"] {
        match sched.register_tenant(
            bad_tid,
            std::slice::from_ref(&tok_a),
            &root_issuer_pk,
            &lease_a,
            &grantor_pk,
            win_a,
            LeaseFence::new(1),
            demand,
            1_500,
        ) {
            Err(
                err @ QuotaCapError::InvalidField {
                    field: "tenant_id", ..
                },
            ) => {
                assert_eq!(err.code(), "invalid_field");
            }
            other => {
                return Err(format!(
                    "expected InvalidField(tenant_id) for {bad_tid:?}, got {other:?}"
                ));
            }
        }
    }

    // Zero task_demand rejected.
    match sched.register_tenant(
        "zeta",
        std::slice::from_ref(&tok_a),
        &root_issuer_pk,
        &lease_a,
        &grantor_pk,
        win_a,
        LeaseFence::new(1),
        ResourceVector::ZERO,
        1_500,
    ) {
        Err(err @ QuotaCapError::ZeroDemand) => assert_eq!(err.code(), "zero_demand"),
        other => return Err(format!("expected ZeroDemand, got {other:?}")),
    }

    // Register out of alphabetical order ("zeta", then "alpha").
    sched
        .register_tenant(
            "zeta",
            std::slice::from_ref(&tok_a),
            &root_issuer_pk,
            &lease_a,
            &grantor_pk,
            win_a,
            LeaseFence::new(1),
            demand,
            1_500,
        )
        .map_err(|err| format!("register zeta failed: {err}"))?;

    // Duplicate tenant rejected.
    match sched.register_tenant(
        "zeta",
        std::slice::from_ref(&tok_a),
        &root_issuer_pk,
        &lease_a,
        &grantor_pk,
        win_a,
        LeaseFence::new(1),
        demand,
        1_500,
    ) {
        Err(ref err @ QuotaCapError::DuplicateTenant { ref tenant_id }) if tenant_id == "zeta" => {
            assert_eq!(err.code(), "duplicate_tenant");
        }
        other => return Err(format!("expected DuplicateTenant(zeta), got {other:?}")),
    }

    let lease_b = mint_lease(&grantor, holder_pk, 30_000, 1, 102)?;
    let win_b = lease_b
        .anchor_local(1_000)
        .map_err(|err| format!("anchor_local(b) failed: {err}"))?;
    let tok_b = QuotaCapToken::issue_root(
        "tok-reg-b",
        "tenant/b",
        limits,
        &lease_b,
        &grantor_pk,
        30_000,
        &root_issuer,
        holder_pk,
    )
    .map_err(|err| format!("issue_root(b) failed: {err}"))?;

    sched
        .register_tenant(
            "alpha",
            std::slice::from_ref(&tok_b),
            &root_issuer_pk,
            &lease_b,
            &grantor_pk,
            win_b,
            LeaseFence::new(1),
            demand,
            1_500,
        )
        .map_err(|err| format!("register alpha failed: {err}"))?;

    assert_eq!(
        sched.tenant_ids(),
        vec!["alpha".to_owned(), "zeta".to_owned()]
    );
    assert_eq!(sched.tenant_allocated("alpha"), Some(ResourceVector::ZERO));
    assert_eq!(sched.tenant_tasks_allocated("alpha"), Some(0));
    assert_eq!(sched.tenant_dominant_share("alpha"), Some(ExactShare::ZERO));
    assert_eq!(sched.tenant_limits("alpha"), Some(limits));
    assert!(
        sched
            .is_tenant_active("alpha", 1_500)
            .map_err(|err| format!("is_tenant_active failed: {err}"))?
    );
    match sched.is_tenant_active("ghost", 1_500) {
        Err(ref err @ QuotaCapError::UnknownTenant { ref tenant_id }) if tenant_id == "ghost" => {
            assert_eq!(err.code(), "unknown_tenant");
        }
        other => return Err(format!("expected UnknownTenant(ghost), got {other:?}")),
    }

    // set_tenant_demand validation and update.
    match sched.set_tenant_demand("alpha", ResourceVector::ZERO) {
        Err(err @ QuotaCapError::ZeroDemand) => assert_eq!(err.code(), "zero_demand"),
        other => {
            return Err(format!(
                "expected ZeroDemand on set_tenant_demand, got {other:?}"
            ));
        }
    }
    match sched.set_tenant_demand("ghost", demand) {
        Err(err @ QuotaCapError::UnknownTenant { .. }) => assert_eq!(err.code(), "unknown_tenant"),
        other => {
            return Err(format!(
                "expected UnknownTenant on set_tenant_demand, got {other:?}"
            ));
        }
    }
    sched
        .set_tenant_demand("alpha", vec6(50, 100, 150, 200, 250, 1))
        .map_err(|err| format!("set_tenant_demand failed: {err}"))?;

    // Monotonic fence merge: advancing fence on lease_a blocks registering another epoch-1 tenant
    // even if caller supplies LeaseFence::new(1).
    let _ = sched
        .advance_fence_epoch(&lease_a.lease_id(), 2)
        .map_err(|err| format!("advance_fence_epoch failed: {err}"))?;
    match sched.register_tenant(
        "zeta-2",
        std::slice::from_ref(&tok_a),
        &root_issuer_pk,
        &lease_a,
        &grantor_pk,
        win_a,
        LeaseFence::new(1),
        demand,
        1_500,
    ) {
        Err(
            err @ QuotaCapError::StaleLeaseEpoch {
                presented: 1,
                active: 2,
            },
        ) => {
            assert_eq!(err.code(), "stale_lease_epoch");
        }
        other => return Err(format!("expected StaleLeaseEpoch(1/2), got {other:?}")),
    }

    // Allocate to alpha, then unregister and confirm atomic pool restoration.
    let grant = sched
        .allocate_for_demand("alpha", vec6(50, 100, 150, 200, 250, 1), 1_600)
        .map_err(|err| format!("allocate_for_demand failed: {err}"))?;
    assert_eq!(grant.tasks_allocated, 1);
    let returned = sched
        .unregister_tenant("alpha")
        .map_err(|err| format!("unregister_tenant failed: {err}"))?;
    assert_eq!(returned, vec6(50, 100, 150, 200, 250, 1));
    assert_eq!(sched.pool_remaining(), pool);
    assert!(sched.conservation_invariant_holds());
    match sched.unregister_tenant("alpha") {
        Err(err @ QuotaCapError::UnknownTenant { .. }) => assert_eq!(err.code(), "unknown_tenant"),
        other => {
            return Err(format!(
                "expected UnknownTenant on second unregister, got {other:?}"
            ));
        }
    }

    Ok(())
}

#[test]
fn revoke_lease_and_advance_fence_epoch_reclamation_idempotency_cc11() -> Result<(), String> {
    let grantor = key_from_seed(41);
    let grantor_pk = grantor.verifying_key().to_bytes();
    let root_issuer = key_from_seed(42);
    let root_issuer_pk = root_issuer.verifying_key().to_bytes();
    let holder = key_from_seed(43);
    let holder_pk = holder.verifying_key().to_bytes();

    let pool = vec6(1_000, 1_000, 1_000, 1_000, 1_000, 10);
    let mut sched =
        DrfScheduler::new(pool).map_err(|err| format!("DrfScheduler::new failed: {err}"))?;

    let lease_rev = mint_lease(&grantor, holder_pk, 30_000, 1, 401)?;
    let lease_fence = mint_lease(&grantor, holder_pk, 30_000, 2, 402)?;
    let win_rev = lease_rev
        .anchor_local(1_000)
        .map_err(|err| format!("anchor_local(rev) failed: {err}"))?;
    let win_fence = lease_fence
        .anchor_local(1_000)
        .map_err(|err| format!("anchor_local(fence) failed: {err}"))?;

    let tok_rev = QuotaCapToken::issue_root(
        "tok-rev",
        "tenant/rev",
        pool,
        &lease_rev,
        &grantor_pk,
        30_000,
        &root_issuer,
        holder_pk,
    )
    .map_err(|err| format!("issue_root(rev) failed: {err}"))?;
    let tok_fence = QuotaCapToken::issue_root(
        "tok-fence",
        "tenant/fence",
        pool,
        &lease_fence,
        &grantor_pk,
        30_000,
        &root_issuer,
        holder_pk,
    )
    .map_err(|err| format!("issue_root(fence) failed: {err}"))?;

    sched
        .register_tenant(
            "rev-tenant",
            std::slice::from_ref(&tok_rev),
            &root_issuer_pk,
            &lease_rev,
            &grantor_pk,
            win_rev,
            LeaseFence::new(1),
            vec6(100, 100, 100, 100, 100, 1),
            1_500,
        )
        .map_err(|err| format!("register rev-tenant failed: {err}"))?;
    sched
        .register_tenant(
            "fence-tenant",
            std::slice::from_ref(&tok_fence),
            &root_issuer_pk,
            &lease_fence,
            &grantor_pk,
            win_fence,
            LeaseFence::new(2),
            vec6(100, 100, 100, 100, 100, 1),
            1_500,
        )
        .map_err(|err| format!("register fence-tenant failed: {err}"))?;

    let _ = sched
        .allocate_for_demand("rev-tenant", vec6(200, 0, 0, 0, 0, 1), 1_500)
        .map_err(|err| format!("alloc rev-tenant failed: {err}"))?;
    let _ = sched
        .allocate_for_demand("fence-tenant", vec6(300, 0, 0, 0, 0, 2), 1_500)
        .map_err(|err| format!("alloc fence-tenant failed: {err}"))?;

    // Revoke lease_rev -> reclaims rev-tenant, leaves fence-tenant intact, idempotent on repeat.
    let reclaimed_rev = sched.revoke_lease(&lease_rev.lease_id());
    assert_eq!(reclaimed_rev.len(), 1);
    assert_eq!(reclaimed_rev[0].tenant_id, "rev-tenant");
    assert_eq!(reclaimed_rev[0].reclaimed, vec6(200, 0, 0, 0, 0, 1));
    assert_eq!(reclaimed_rev[0].reason, ReclaimReason::LeaseRevoked);
    assert_eq!(
        sched.tenant_allocated("rev-tenant"),
        Some(ResourceVector::ZERO)
    );
    assert_eq!(sched.tenant_tasks_allocated("rev-tenant"), Some(0));
    assert!(sched.revoke_lease(&lease_rev.lease_id()).is_empty());
    assert!(
        sched
            .is_tenant_active("fence-tenant", 1_500)
            .map_err(|err| format!("is_tenant_active failed: {err}"))?
    );

    // Fence regression rejected (1 < 2).
    match sched.advance_fence_epoch(&lease_fence.lease_id(), 1) {
        Err(
            err @ QuotaCapError::FenceEpochRegression {
                current_epoch: 2,
                requested_epoch: 1,
            },
        ) => {
            assert_eq!(err.code(), "fence_epoch_regression");
        }
        other => return Err(format!("expected FenceEpochRegression(2/1), got {other:?}")),
    }

    // Advance fence to 3 -> reclaims fence-tenant (epoch 2 < 3), idempotent on repeat.
    let reclaimed_fence = sched
        .advance_fence_epoch(&lease_fence.lease_id(), 3)
        .map_err(|err| format!("advance_fence_epoch(3) failed: {err}"))?;
    assert_eq!(reclaimed_fence.len(), 1);
    assert_eq!(reclaimed_fence[0].tenant_id, "fence-tenant");
    assert_eq!(reclaimed_fence[0].reclaimed, vec6(300, 0, 0, 0, 0, 2));
    assert_eq!(reclaimed_fence[0].reason, ReclaimReason::StaleLeaseEpoch);
    assert!(
        sched
            .advance_fence_epoch(&lease_fence.lease_id(), 3)
            .map_err(|err| format!("repeat advance_fence_epoch failed: {err}"))?
            .is_empty()
    );
    assert_eq!(sched.pool_remaining(), pool);
    assert!(sched.conservation_invariant_holds());

    Ok(())
}
