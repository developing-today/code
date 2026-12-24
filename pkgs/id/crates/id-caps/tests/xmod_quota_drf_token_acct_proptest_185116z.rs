//! Cross-module property-based tests for the `quota_cap/drf` x `quota_cap/token` x `account_quota` seam.
//!
//! Run telemetry:
//! - Model: Gemini (runtime exposes only the generic name `Gemini`)
//! - Timestamp (UTC): `2026-12-23T18:51:16Z`
//! - Timestamp (`America/Chicago`): `2026-12-23T12:51:16-06:00`
//! - Seed: `Gemini|2026-12-23T18:51:16Z|2026-12-23T12:51:16-06:00`

use std::time::{Duration, Instant};

use ed25519_dalek::SigningKey;
use id_caps::account_quota::AccountQuotas;
use id_caps::quota_cap::{
    DrfScheduler, MAX_QUOTA_CHAIN_DEPTH, QUOTA_CAP_DIGEST_DOMAIN, QUOTA_CAP_SIGNING_DOMAIN,
    QUOTA_CAP_VERSION, QuotaCapToken, ResourceVector, is_valid_subscope,
};
use id_core::jini_lease::{
    LEASE_WIRE_VERSION, LeaseDomain, LeaseError, LeaseFence, LeaseGrant, LeaseId, LeaseToken,
    LocalLeaseWindow,
};
use proptest::prelude::*;

fn signing_key_from_seed(seed: u8) -> SigningKey {
    let byte = if seed == 0 { 1 } else { seed };
    SigningKey::from_bytes(&[byte; 32])
}

fn mint_test_lease(
    grantor: &SigningKey,
    holder_pk: [u8; 32],
    ttl_ms: u64,
    epoch: u64,
    nonce: u64,
) -> Result<LeaseToken, LeaseError> {
    let issuer_pk = grantor.verifying_key().to_bytes();
    let lease_id = LeaseId::derive_deterministic(&issuer_pk, LeaseDomain::Capability, "hub", nonce);
    let digest_byte = u8::try_from((nonce % 250) + 1).unwrap_or(1);
    let grant = LeaseGrant {
        version: LEASE_WIRE_VERSION,
        lease_id,
        domain: LeaseDomain::Capability,
        resource_id: "hub".to_owned(),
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
    LeaseToken::sign(grant, grantor)
}

fn valid_account_quotas_strategy() -> impl Strategy<Value = AccountQuotas> {
    (
        1_u32..=64_u32,
        1_024_u64..=1_073_741_824_u64,
        1_000_u64..=100_000_000_u64,
    )
        .prop_map(
            |(max_worlds, max_storage_bytes, max_fuel_per_second)| AccountQuotas {
                max_worlds,
                max_storage_bytes,
                max_fuel_per_second,
            },
        )
}

proptest! {
    #[test]
    fn prop_account_quotas_to_resource_vector_and_token_fit(
        quotas in valid_account_quotas_strategy(),
        mem_bytes in 1_024_u64..=67_108_864_u64,
        ingress_bps in 1_024_u64..=16_777_216_u64,
        egress_bps in 1_024_u64..=16_777_216_u64,
        ttl_ms in 1_000_u64..=600_000_u64,
        nonce in 1_u64..=10_000_u64,
        issuer_seed in 1_u8..=120_u8,
        holder_seed in 121_u8..=240_u8,
    ) {
        prop_assert!(quotas.validate().is_ok());
        prop_assert_eq!(QUOTA_CAP_VERSION, 1);
        prop_assert!(!QUOTA_CAP_SIGNING_DOMAIN.is_empty());
        prop_assert!(!QUOTA_CAP_DIGEST_DOMAIN.is_empty());
        prop_assert!(MAX_QUOTA_CHAIN_DEPTH >= 1);

        let limits = ResourceVector::from_account_quotas(&quotas, mem_bytes, ingress_bps, egress_bps);
        prop_assert!(limits.all_nonzero());

        let grantor = signing_key_from_seed(issuer_seed);
        let issuer = signing_key_from_seed(issuer_seed.saturating_add(1));
        let holder = signing_key_from_seed(holder_seed);
        let grantor_pk = grantor.verifying_key().to_bytes();
        let holder_pk = holder.verifying_key().to_bytes();

        let Ok(lease) = mint_test_lease(&grantor, holder_pk, ttl_ms, 1, nonce) else {
            prop_assert!(false, "mint_test_lease should succeed for valid inputs");
            return Ok(());
        };

        let Ok(token) = QuotaCapToken::issue_root(
            format!("tok-{nonce}"),
            format!("acct-{nonce}"),
            limits,
            &lease,
            &grantor_pk,
            ttl_ms,
            &issuer,
            holder_pk,
        ) else {
            prop_assert!(false, "issue_root should succeed for nonzero limits and valid lease");
            return Ok(());
        };

        prop_assert!(token.fits_account_quotas(&quotas));
        prop_assert!(token.verify_self().is_ok());

        let Ok(encoded) = token.encode_canonical_cbor() else {
            prop_assert!(false, "encode_canonical_cbor should succeed");
            return Ok(());
        };
        let Ok(decoded) = QuotaCapToken::decode_canonical_cbor(&encoded) else {
            prop_assert!(false, "decode_canonical_cbor should round-trip");
            return Ok(());
        };
        prop_assert_eq!(token.digest().ok(), decoded.digest().ok());
        prop_assert!(decoded.fits_account_quotas(&quotas));
    }

    #[test]
    fn prop_subscope_attenuation_monotone_and_fits_account_quotas(
        quotas in valid_account_quotas_strategy(),
        mem_bytes in 2_048_u64..=67_108_864_u64,
        ingress_bps in 2_048_u64..=16_777_216_u64,
        egress_bps in 2_048_u64..=16_777_216_u64,
        parent_ttl_ms in 2_000_u64..=600_000_u64,
        nonce in 1_u64..=10_000_u64,
        child_suffix in "[a-z0-9]{1,12}",
    ) {
        let parent_scope = format!("acct-{nonce}");
        let child_scope = format!("{parent_scope}/{child_suffix}");
        prop_assert!(is_valid_subscope(&parent_scope, &child_scope));
        prop_assert!(!is_valid_subscope(&child_scope, &parent_scope));

        let parent_limits =
            ResourceVector::from_account_quotas(&quotas, mem_bytes, ingress_bps, egress_bps);
        let child_limits = ResourceVector {
            compute_fuel: (parent_limits.compute_fuel / 2).max(1),
            memory_bytes: (parent_limits.memory_bytes / 2).max(1),
            storage_bytes: (parent_limits.storage_bytes / 2).max(1),
            ingress_bandwidth_bps: (parent_limits.ingress_bandwidth_bps / 2).max(1),
            egress_bandwidth_bps: (parent_limits.egress_bandwidth_bps / 2).max(1),
            concurrent_slots: (parent_limits.concurrent_slots / 2).max(1),
        };
        prop_assert!(child_limits.is_dominated_by(&parent_limits));

        let grantor = signing_key_from_seed(11);
        let issuer = signing_key_from_seed(12);
        let holder = signing_key_from_seed(13);
        let child_holder = signing_key_from_seed(14);
        let grantor_pk = grantor.verifying_key().to_bytes();
        let holder_pk = holder.verifying_key().to_bytes();
        let child_holder_pk = child_holder.verifying_key().to_bytes();

        let Ok(lease) = mint_test_lease(&grantor, holder_pk, parent_ttl_ms, 1, nonce) else {
            prop_assert!(false, "mint_test_lease should succeed");
            return Ok(());
        };
        let Ok(root) = QuotaCapToken::issue_root(
            format!("root-{nonce}"),
            parent_scope,
            parent_limits,
            &lease,
            &grantor_pk,
            parent_ttl_ms,
            &issuer,
            holder_pk,
        ) else {
            prop_assert!(false, "issue_root should succeed");
            return Ok(());
        };

        let child_ttl_ms = (parent_ttl_ms / 2).max(1);
        let Ok(child) = root.attenuate(
            format!("child-{nonce}"),
            child_scope,
            child_limits,
            child_ttl_ms,
            &holder,
            child_holder_pk,
        ) else {
            prop_assert!(false, "attenuate should succeed for dominated subscope");
            return Ok(());
        };
        prop_assert!(child.verify_self().is_ok());
        prop_assert!(child.fits_account_quotas(&quotas));

        let escalated_limits = ResourceVector {
            compute_fuel: parent_limits.compute_fuel.saturating_add(1),
            ..parent_limits
        };
        let escalated = root.attenuate(
            format!("esc-{nonce}"),
            format!("acct-{nonce}/esc"),
            escalated_limits,
            child_ttl_ms,
            &holder,
            child_holder_pk,
        );
        prop_assert!(escalated.is_err());
    }

    #[test]
    fn prop_drf_scheduler_conservation_from_account_quotas(
        quotas in valid_account_quotas_strategy(),
        mem_bytes in 4_096_u64..=33_554_432_u64,
        ingress_bps in 4_096_u64..=16_777_216_u64,
        egress_bps in 4_096_u64..=16_777_216_u64,
        ttl_ms in 5_000_u64..=600_000_u64,
        nonce in 1_u64..=10_000_u64,
    ) {
        let tenant_limits =
            ResourceVector::from_account_quotas(&quotas, mem_bytes, ingress_bps, egress_bps);
        let Some(pool_capacity) = tenant_limits.checked_mul_scalar(2) else {
            return Ok(());
        };
        let task_demand = ResourceVector {
            compute_fuel: (tenant_limits.compute_fuel / 4).max(1),
            memory_bytes: (tenant_limits.memory_bytes / 4).max(1),
            storage_bytes: (tenant_limits.storage_bytes / 4).max(1),
            ingress_bandwidth_bps: (tenant_limits.ingress_bandwidth_bps / 4).max(1),
            egress_bandwidth_bps: (tenant_limits.egress_bandwidth_bps / 4).max(1),
            concurrent_slots: 1,
        };

        let grantor = signing_key_from_seed(21);
        let issuer = signing_key_from_seed(22);
        let holder = signing_key_from_seed(23);
        let grantor_pk = grantor.verifying_key().to_bytes();
        let issuer_pk = issuer.verifying_key().to_bytes();
        let holder_pk = holder.verifying_key().to_bytes();

        let Ok(lease) = mint_test_lease(&grantor, holder_pk, ttl_ms, 1, nonce) else {
            prop_assert!(false, "mint_test_lease should succeed");
            return Ok(());
        };
        let Ok(token) = QuotaCapToken::issue_root(
            format!("drf-tok-{nonce}"),
            format!("drf-acct-{nonce}"),
            tenant_limits,
            &lease,
            &grantor_pk,
            ttl_ms,
            &issuer,
            holder_pk,
        ) else {
            prop_assert!(false, "issue_root should succeed");
            return Ok(());
        };
        let Ok(window) = LocalLeaseWindow::from_token(&lease, 1_000) else {
            prop_assert!(false, "LocalLeaseWindow::from_token should succeed");
            return Ok(());
        };
        let Ok(mut scheduler) = DrfScheduler::new(pool_capacity) else {
            prop_assert!(false, "DrfScheduler::new should succeed for nonzero pool");
            return Ok(());
        };
        let tenant_id = format!("tenant-{nonce}");
        let reg = scheduler.register_tenant(
            &tenant_id,
            &[token],
            &issuer_pk,
            &lease,
            &grantor_pk,
            window,
            LeaseFence::new(1),
            task_demand,
            1_000,
        );
        prop_assert!(reg.is_ok());
        prop_assert!(scheduler.conservation_invariant_holds());

        let grant = scheduler.allocate_for_demand(&tenant_id, task_demand, 1_500);
        prop_assert!(grant.is_ok());
        prop_assert!(scheduler.conservation_invariant_holds());
        prop_assert_eq!(scheduler.pool_allocated(), task_demand);
        prop_assert_eq!(
            scheduler.pool_allocated().checked_add(scheduler.pool_remaining()),
            Some(scheduler.pool_capacity())
        );

        let release = scheduler.release_allocation(&tenant_id, task_demand);
        prop_assert!(release.is_ok());
        prop_assert!(scheduler.conservation_invariant_holds());
        prop_assert_eq!(scheduler.pool_allocated(), ResourceVector::ZERO);
    }

    #[test]
    fn prop_fuel_rate_budget_window_cap_consistency(
        quotas in valid_account_quotas_strategy(),
        first_frac in 1_u64..=100_u64,
    ) {
        let mut budget = quotas.fuel_budget();
        prop_assert_eq!(budget.limit_per_second(), quotas.max_fuel_per_second);
        prop_assert_eq!(budget.charged_in_window(), 0);
        prop_assert_eq!(budget.total_charged(), 0);
        prop_assert_eq!(budget.refusal_count(), 0);

        let now = Instant::now();
        let first_charge = ((quotas.max_fuel_per_second / 100).saturating_mul(first_frac))
            .min(quotas.max_fuel_per_second);
        prop_assert!(budget.try_charge(now, first_charge).is_ok());
        prop_assert_eq!(budget.charged_in_window(), first_charge);
        prop_assert_eq!(budget.total_charged(), first_charge);

        let over_cap = quotas
            .max_fuel_per_second
            .saturating_sub(first_charge)
            .saturating_add(1);
        prop_assert!(budget.try_charge(now, over_cap).is_err());
        prop_assert_eq!(budget.refusal_count(), 1);
        prop_assert_eq!(budget.charged_in_window(), first_charge);

        let next_window = now + Duration::from_secs(2);
        prop_assert!(budget.try_charge(next_window, 1).is_ok());
        prop_assert_eq!(budget.charged_in_window(), 1);
        prop_assert_eq!(budget.total_charged(), first_charge.saturating_add(1));
    }
}
