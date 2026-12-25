//! Cross-module property tests for `lease_policy`, `quota_cap::token`, and
//! `quota_cap::drf` negotiation, attenuation, expiry, revocation, and
//! dominant-resource conservation invariants.
//!
//! Producer Run 63 (`2026-12-24T21:04:02Z` / `2026-12-24T15:04:02-06:00`),
//! Rank #2 slice (`lease_policy × quota_cap::token × quota_cap::drf`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_caps::lease_policy::{LeasePolicyError, LeasePolicyTable, OwnershipScope};
use id_caps::quota_cap::{
    DrfScheduler, QuotaCapError, QuotaCapToken, ReclaimReason, ResourceVector, is_valid_subscope,
    verify_chain,
};
use id_core::jini_lease::{
    LEASE_WIRE_VERSION, LeaseFence, LeaseGrant, LeaseId, LeaseToken, LocalLeaseWindow,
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

fn mint_policy_lease(
    grantor: &SigningKey,
    holder_pk: [u8; 32],
    scope_id: &str,
    granted_ttl_ms: u64,
    max_renew_ttl_ms: u64,
    renewable: bool,
    epoch: u64,
    nonce: u64,
) -> LeaseToken {
    let grantor_pk = grantor.verifying_key().to_bytes();
    let table = LeasePolicyTable::default_policy();
    let domain = OwnershipScope::DelegatedCapability
        .lease_domain()
        .unwrap();
    let lease_id = LeaseId::derive_deterministic(&grantor_pk, domain, "quota-hub", nonce);
    let _ = table.policy_for_domain(domain);
    let grant = LeaseGrant {
        version: LEASE_WIRE_VERSION,
        lease_id,
        domain,
        resource_id: "quota-hub".to_owned(),
        scope_id: scope_id.to_owned(),
        scope_digest: [u8::try_from((nonce % 250) + 1).unwrap_or(1); 32],
        issuer_pk: grantor_pk,
        holder_pk,
        epoch,
        granted_ttl_ms,
        renewable,
        max_renew_ttl_ms,
        renewer_delegate_pk: None,
    };
    LeaseToken::sign(grant, grantor).unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// Policy-negotiated `DelegatedCapability` lease TTL drives a valid root ->
    /// attenuated `QuotaCapToken` chain with canonical CBOR round-trip and exact
    /// effective leaf deadline enforcement.
    #[test]
    fn policy_negotiated_lease_drives_quota_cap_chain_and_cbor_roundtrip(
        req_ttl_ms in 10_000u64..=10_000_000,
        child_ttl_frac in 1u64..=100,
        root_cpu in 20u64..=500,
        root_mem in 20u64..=500,
        child_cpu_pct in 1u64..=100,
        child_mem_pct in 1u64..=100,
        granted_at in 1_000u64..=500_000,
        epoch in 1u64..=10,
    ) {
        let table = LeasePolicyTable::default_policy();
        let terms = table
            .negotiate_for_scope(OwnershipScope::DelegatedCapability, Some(req_ttl_ms), true)
            .unwrap();
        let policy = table
            .policy_for_scope(OwnershipScope::DelegatedCapability)
            .unwrap();
        prop_assert!(terms.granted_ttl_ms >= policy.min_ttl_ms);
        prop_assert!(terms.granted_ttl_ms <= policy.max_ttl_ms);

        let root_issuer = key_from_seed(11);
        let grantor = key_from_seed(12);
        let parent_holder = key_from_seed(13);
        let child_holder = key_from_seed(14);

        let root_pk = root_issuer.verifying_key().to_bytes();
        let grantor_pk = grantor.verifying_key().to_bytes();
        let parent_pk = parent_holder.verifying_key().to_bytes();
        let child_pk = child_holder.verifying_key().to_bytes();

        let lease = mint_policy_lease(
            &grantor,
            parent_pk,
            "world:alpha",
            terms.granted_ttl_ms,
            terms.max_renew_ttl_ms,
            terms.renewable,
            epoch,
            42,
        );

        let root_limits = rvec(root_cpu, root_mem, 1_000, 1_000, 1_000, 16);
        let root_tok = QuotaCapToken::issue_root(
            "tok-root",
            "world/alpha",
            root_limits,
            &lease,
            &grantor_pk,
            terms.granted_ttl_ms,
            &root_issuer,
            parent_pk,
        )
        .unwrap();

        let child_cpu = (root_cpu * child_cpu_pct / 100).max(1);
        let child_mem = (root_mem * child_mem_pct / 100).max(1);
        let child_limits = rvec(child_cpu, child_mem, 500, 500, 500, 8);
        let child_ttl = (terms.granted_ttl_ms * child_ttl_frac / 100).max(1);
        prop_assert!(is_valid_subscope("world/alpha", "world/alpha/sub"));

        let child_tok = root_tok
            .attenuate(
                "tok-child",
                "world/alpha/sub",
                child_limits,
                child_ttl,
                &parent_holder,
                child_pk,
            )
            .unwrap();

        // Canonical CBOR round-trip preserves digest and self-verification.
        let encoded = child_tok.encode_canonical_cbor().unwrap();
        let decoded = QuotaCapToken::decode_canonical_cbor(&encoded).unwrap();
        prop_assert!(decoded.verify_self().is_ok());
        prop_assert_eq!(decoded.digest().unwrap(), child_tok.digest().unwrap());

        let window = LocalLeaseWindow::new(granted_at, lease.granted_ttl_ms).unwrap();
        let fence = LeaseFence::new(epoch);
        let chain = [root_tok, decoded];

        // Valid before effective leaf deadline; expired at or after it.
        let before_deadline = granted_at.saturating_add(child_ttl - 1);
        let leaf = verify_chain(
            &chain,
            &root_pk,
            &lease,
            &grantor_pk,
            &window,
            &fence,
            |_| false,
            before_deadline,
        )
        .unwrap();
        prop_assert_eq!(leaf.limits, child_limits);

        let at_deadline = granted_at.saturating_add(child_ttl);
        prop_assert!(verify_chain(
            &chain,
            &root_pk,
            &lease,
            &grantor_pk,
            &window,
            &fence,
            |_| false,
            at_deadline,
        )
        .is_err());
    }

    /// Local ownership scopes and out-of-bounds TTL / batch sizes fail closed
    /// under `LeasePolicyTable::default_policy()`.
    #[test]
    fn lease_policy_local_scopes_and_bounds_fail_closed(
        over_batch in 1usize..=64,
        over_ttl in 1u64..=10_000_000,
    ) {
        let table = LeasePolicyTable::default_policy();
        prop_assert!(table.validate().is_ok());

        for local_scope in [OwnershipScope::LocalOwner, OwnershipScope::LocalPetname] {
            prop_assert!(local_scope.is_local_non_expiring());
            prop_assert!(!local_scope.is_lease_eligible());
            prop_assert!(table.negotiate_for_scope(local_scope, None, false).is_err());
            prop_assert!(table.validate_batch_size(local_scope, 1).is_err());
        }

        let scope = OwnershipScope::DelegatedCapability;
        let policy = table.policy_for_scope(scope).unwrap();

        prop_assert_eq!(
            table.negotiate_for_scope(scope, Some(0), true),
            Err(LeasePolicyError::ZeroRequestedTtl)
        );
        if policy.min_ttl_ms > 1 {
            prop_assert!(matches!(
                table.negotiate_for_scope(scope, Some(policy.min_ttl_ms - 1), true),
                Err(LeasePolicyError::RequestedTtlBelowMin { .. })
            ), "expected Err(LeasePolicyError::RequestedTtlBelowMin)");
        }

        let clamped = table
            .negotiate_for_scope(scope, Some(policy.max_ttl_ms.saturating_add(over_ttl)), true)
            .unwrap();
        prop_assert_eq!(clamped.granted_ttl_ms, policy.max_ttl_ms);

        prop_assert!(matches!(
            table.validate_batch_size(scope, 0),
            Err(LeasePolicyError::BatchSizeOutOfBounds { .. })
        ), "expected Err(LeasePolicyError::BatchSizeOutOfBounds)");
        prop_assert!(matches!(
            table.validate_batch_size(scope, policy.max_batch_size + over_batch),
            Err(LeasePolicyError::BatchSizeOutOfBounds { .. })
        ), "expected Err(LeasePolicyError::BatchSizeOutOfBounds)");
    }

    /// `QuotaCapToken::attenuate` rejects resource widening, TTL widening,
    /// non-subscope widening, and non-holder signers.
    #[test]
    fn quota_cap_attenuation_rejects_widening_and_wrong_signer(
        base_cpu in 10u64..=500,
        widen_delta in 1u64..=100,
    ) {
        let table = LeasePolicyTable::default_policy();
        let terms = table
            .negotiate_for_scope(OwnershipScope::DelegatedCapability, None, true)
            .unwrap();

        let root_issuer = key_from_seed(21);
        let grantor = key_from_seed(22);
        let holder = key_from_seed(23);
        let wrong_signer = key_from_seed(24);
        let child_holder = key_from_seed(25);

        let grantor_pk = grantor.verifying_key().to_bytes();
        let holder_pk = holder.verifying_key().to_bytes();
        let child_pk = child_holder.verifying_key().to_bytes();

        let lease = mint_policy_lease(
            &grantor,
            holder_pk,
            "world:beta",
            terms.granted_ttl_ms,
            terms.max_renew_ttl_ms,
            true,
            1,
            7,
        );
        let parent_limits = rvec(base_cpu, 100, 100, 100, 100, 4);
        let root = QuotaCapToken::issue_root(
            "tok-parent",
            "world/beta",
            parent_limits,
            &lease,
            &grantor_pk,
            terms.granted_ttl_ms,
            &root_issuer,
            holder_pk,
        )
        .unwrap();

        // Wrong signer must fail with SignerNotParentHolder.
        prop_assert_eq!(
            root.attenuate(
                "tok-wrong-signer",
                "world/beta/child",
                parent_limits,
                terms.granted_ttl_ms,
                &wrong_signer,
                child_pk,
            ),
            Err(QuotaCapError::SignerNotParentHolder)
        );

        // Widening compute_fuel must be rejected.
        let widened_limits = rvec(base_cpu + widen_delta, 100, 100, 100, 100, 4);
        prop_assert!(root
            .attenuate(
                "tok-wide-res",
                "world/beta/child",
                widened_limits,
                terms.granted_ttl_ms,
                &holder,
                child_pk,
            )
            .is_err());

        // Widening TTL beyond parent must be rejected.
        prop_assert!(root
            .attenuate(
                "tok-wide-ttl",
                "world/beta/child",
                parent_limits,
                terms.granted_ttl_ms.saturating_add(widen_delta),
                &holder,
                child_pk,
            )
            .is_err());

        // Escaping scope prefix must be rejected.
        prop_assert!(!is_valid_subscope("world/beta", "world/gamma"));
        prop_assert!(root
            .attenuate(
                "tok-wide-scope",
                "world/gamma",
                parent_limits,
                terms.granted_ttl_ms,
                &holder,
                child_pk,
            )
            .is_err());
    }

    /// `DrfScheduler` preserves exact conservation across scheduling,
    /// fence-epoch advancement (rejecting regression), lease revocation, and
    /// lease-deadline expiry reclamation.
    #[test]
    fn drf_scheduler_conservation_across_expiry_revocation_and_fence_advance(
        cap_cpu in 40u64..=400,
        cap_mem in 40u64..=400,
        demand_cpu in 1u64..=10,
        demand_mem in 1u64..=10,
        epoch in 1u64..=10,
        epoch_bump in 1u64..=5,
        mode in 0u8..=2,
    ) {
        let table = LeasePolicyTable::default_policy();
        let terms = table
            .negotiate_for_scope(OwnershipScope::DelegatedCapability, None, true)
            .unwrap();

        let root_issuer = key_from_seed(31);
        let grantor = key_from_seed(32);
        let holder_a = key_from_seed(33);
        let holder_b = key_from_seed(34);

        let root_pk = root_issuer.verifying_key().to_bytes();
        let grantor_pk = grantor.verifying_key().to_bytes();
        let pk_a = holder_a.verifying_key().to_bytes();
        let pk_b = holder_b.verifying_key().to_bytes();

        let lease_a = mint_policy_lease(
            &grantor,
            pk_a,
            "tenant:a",
            terms.granted_ttl_ms,
            terms.max_renew_ttl_ms,
            true,
            epoch,
            101,
        );
        let lease_b = mint_policy_lease(
            &grantor,
            pk_b,
            "tenant:b",
            terms.granted_ttl_ms,
            terms.max_renew_ttl_ms,
            true,
            epoch,
            102,
        );

        let pool = rvec(cap_cpu, cap_mem, 1_000, 1_000, 1_000, 100);
        let tok_a = QuotaCapToken::issue_root(
            "tok-a",
            "tenant/a",
            pool,
            &lease_a,
            &grantor_pk,
            terms.granted_ttl_ms,
            &root_issuer,
            pk_a,
        )
        .unwrap();
        let tok_b = QuotaCapToken::issue_root(
            "tok-b",
            "tenant/b",
            pool,
            &lease_b,
            &grantor_pk,
            terms.granted_ttl_ms,
            &root_issuer,
            pk_b,
        )
        .unwrap();

        let mut sched = DrfScheduler::new(pool).unwrap();
        let t0 = 5_000u64;
        let demand = rvec(demand_cpu, demand_mem, 10, 10, 10, 1);

        sched
            .register_tenant(
                "a",
                &[tok_a],
                &root_pk,
                &lease_a,
                &grantor_pk,
                LocalLeaseWindow::new(t0, lease_a.granted_ttl_ms).unwrap(),
                LeaseFence::new(epoch),
                demand,
                t0,
            )
            .unwrap();
        sched
            .register_tenant(
                "b",
                &[tok_b],
                &root_pk,
                &lease_b,
                &grantor_pk,
                LocalLeaseWindow::new(t0, lease_b.granted_ttl_ms).unwrap(),
                LeaseFence::new(epoch),
                demand,
                t0,
            )
            .unwrap();

        let grants = sched.schedule_round(t0 + 1, 6);
        prop_assert!(!grants.is_empty());
        prop_assert!(sched.conservation_invariant_holds());

        match mode {
            0 => {
                // Expiry reclaims both tenants and restores full pool capacity.
                let reclaimed = sched.reclaim_expired(t0.saturating_add(terms.granted_ttl_ms));
                prop_assert_eq!(reclaimed.len(), 2);
                prop_assert!(reclaimed.iter().all(|r| r.reason == ReclaimReason::LeaseExpired));
                prop_assert_eq!(sched.pool_remaining(), pool);
            }
            1 => {
                // Revoking lease_a reclaims tenant a while tenant b remains intact.
                let reclaimed = sched.revoke_lease(&lease_a.lease_id());
                prop_assert_eq!(reclaimed.len(), 1);
                prop_assert_eq!(reclaimed[0].reason, ReclaimReason::LeaseRevoked);
                prop_assert_eq!(sched.is_tenant_active("a", t0 + 2), Ok(false));
                prop_assert_eq!(sched.is_tenant_active("b", t0 + 2), Ok(true));
            }
            _ => {
                // Advancing fence epoch reclaims stale tenant a; regression fails closed.
                let next_epoch = epoch.saturating_add(epoch_bump);
                let reclaimed = sched
                    .advance_fence_epoch(&lease_a.lease_id(), next_epoch)
                    .unwrap();
                prop_assert_eq!(reclaimed.len(), 1);
                prop_assert_eq!(reclaimed[0].reason, ReclaimReason::StaleLeaseEpoch);
                prop_assert!(matches!(
                    sched.advance_fence_epoch(&lease_a.lease_id(), epoch),
                    Err(QuotaCapError::FenceEpochRegression { .. })
                ), "expected Err(QuotaCapError::FenceEpochRegression)");
            }
        }
        prop_assert!(sched.conservation_invariant_holds());
    }
}
