#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Cross-module property tests spanning `quota_cap::drf`, `quota_cap::token`,
//! and `account_quota`.

use std::time::{Duration, Instant};

use ed25519_dalek::SigningKey;
use id_caps::account_quota::{AccountQuotas, FUEL_RATE_WINDOW, FuelRateBudget};
use id_caps::quota_cap::{
    DrfScheduler, ExactShare, QuotaCapToken, ResourceVector, is_valid_subscope, verify_chain,
};
use id_core::jini_lease::{
    LEASE_WIRE_VERSION, LeaseDomain, LeaseFence, LeaseGrant, LeaseId, LeaseToken, LocalLeaseWindow,
};
use proptest::prelude::*;

fn mint_lease(grantor: &SigningKey, holder_pk: [u8; 32], ttl_ms: u64, nonce: u64) -> LeaseToken {
    let issuer_pk = grantor.verifying_key().to_bytes();
    let lease_id =
        LeaseId::derive_deterministic(&issuer_pk, LeaseDomain::Capability, "pool", nonce);
    let grant = LeaseGrant {
        version: LEASE_WIRE_VERSION,
        lease_id,
        domain: LeaseDomain::Capability,
        resource_id: "pool".to_owned(),
        scope_id: format!("tenant:{nonce}"),
        scope_digest: [u8::try_from((nonce % 250) + 1).unwrap_or(1); 32],
        issuer_pk,
        holder_pk,
        epoch: 1,
        granted_ttl_ms: ttl_ms,
        renewable: true,
        max_renew_ttl_ms: ttl_ms,
        renewer_delegate_pk: None,
    };
    LeaseToken::sign(grant, grantor).unwrap()
}

proptest! {
    #[test]
    fn exact_share_and_subscope_invariants(
        n1 in 0u64..100_000,
        d1 in 1u64..100_000,
        n2 in 0u64..100_000,
        d2 in 1u64..100_000,
        parent in "[a-z]{2,6}",
        child in "[a-z]{2,6}",
    ) {
        let s1 = ExactShare::new(n1, d1).unwrap();
        let s2 = ExactShare::new(n2, d2).unwrap();
        let lhs = u128::from(n1) * u128::from(d2);
        let rhs = u128::from(n2) * u128::from(d1);
        prop_assert_eq!(s1.cmp(&s2), lhs.cmp(&rhs));
        prop_assert_eq!(s1.exceeds_one(), n1 > d1);

        let sub = format!("{parent}/{child}");
        prop_assert!(is_valid_subscope(&parent, &parent));
        prop_assert!(is_valid_subscope(&parent, &sub));
        prop_assert!(!is_valid_subscope(&sub, &parent));
    }

    #[test]
    fn quota_token_cbor_attenuation_chain_and_drf_conservation(
        root_seed in 1u8..200,
        child_seed in 201u8..250,
        grantor_seed in 10u8..50,
        fuel_frac in 1u64..=10,
        ttl_ms in 1_000u64..60_000,
    ) {
        let grantor = SigningKey::from_bytes(&[grantor_seed; 32]);
        let root_key = SigningKey::from_bytes(&[root_seed; 32]);
        let child_key = SigningKey::from_bytes(&[child_seed; 32]);
        let root_pk = root_key.verifying_key().to_bytes();
        let child_pk = child_key.verifying_key().to_bytes();
        let grantor_pk = grantor.verifying_key().to_bytes();

        let quotas = AccountQuotas::default();
        quotas.validate().unwrap();
        let pool = ResourceVector::from_account_quotas(
            &quotas,
            64 * 1024 * 1024,
            16 * 1024 * 1024,
            16 * 1024 * 1024,
        );

        let lease = mint_lease(&grantor, root_pk, ttl_ms, u64::from(root_seed));
        let root_tok = QuotaCapToken::issue_root(
            "tok-root",
            "org",
            pool,
            &lease,
            &grantor_pk,
            ttl_ms,
            &root_key,
            root_pk,
        )
        .unwrap();
        prop_assert!(root_tok.fits_account_quotas(&quotas));

        // Canonical CBOR round-trip preserves digest and signature verification.
        let encoded = root_tok.encode_canonical_cbor().unwrap();
        let decoded = QuotaCapToken::decode_canonical_cbor(&encoded).unwrap();
        prop_assert_eq!(decoded.digest().unwrap(), root_tok.digest().unwrap());
        decoded.verify_self().unwrap();

        let child_limits = ResourceVector {
            compute_fuel: (pool.compute_fuel / 10).max(1) * fuel_frac,
            memory_bytes: (pool.memory_bytes / 10).max(1) * fuel_frac,
            storage_bytes: (pool.storage_bytes / 10).max(1) * fuel_frac,
            ingress_bandwidth_bps: (pool.ingress_bandwidth_bps / 10).max(1) * fuel_frac,
            egress_bandwidth_bps: (pool.egress_bandwidth_bps / 10).max(1) * fuel_frac,
            concurrent_slots: (pool.concurrent_slots / 10).max(1),
        };
        let child_tok = root_tok
            .attenuate(
                "tok-child",
                "org/team",
                child_limits,
                ttl_ms / 2,
                &root_key,
                child_pk,
            )
            .unwrap();
        prop_assert!(child_tok.fits_account_quotas(&quotas));

        let chain = [root_tok, child_tok];
        let window = LocalLeaseWindow::from_token(&lease, 100).unwrap();
        let fence = LeaseFence::new(1);
        verify_chain(&chain, &root_pk, &lease, &grantor_pk, &window, &fence, |_| false, 150).unwrap();

        // Register into DrfScheduler and verify conservation across schedule + reclaim.
        let mut sched = DrfScheduler::new(pool).unwrap();
        let demand = ResourceVector {
            compute_fuel: (child_limits.compute_fuel / 4).max(1),
            memory_bytes: (child_limits.memory_bytes / 4).max(1),
            storage_bytes: (child_limits.storage_bytes / 4).max(1),
            ingress_bandwidth_bps: (child_limits.ingress_bandwidth_bps / 4).max(1),
            egress_bandwidth_bps: (child_limits.egress_bandwidth_bps / 4).max(1),
            concurrent_slots: 1,
        };
        sched
            .register_tenant("t1", &chain, &root_pk, &lease, &grantor_pk, window, fence, demand, 150)
            .unwrap();
        let grants = sched.schedule_round(150, 4);
        prop_assert!(!grants.is_empty());
        prop_assert!(sched.conservation_invariant_holds());

        let reclaimed = sched.revoke_lease(&lease.lease_id());
        prop_assert_eq!(reclaimed.len(), 1);
        prop_assert!(sched.conservation_invariant_holds());
        prop_assert_eq!(sched.pool_allocated(), ResourceVector::ZERO);
    }

    #[test]
    fn fuel_rate_budget_enforces_per_second_cap_and_resets_across_windows(
        limit in 100u64..100_000,
        charges in proptest::collection::vec(1u64..40_000, 1..20),
    ) {
        let mut budget = FuelRateBudget::new(limit);
        let t0 = Instant::now();
        let mut accepted = 0u64;
        let mut refused = 0u64;

        for amt in charges {
            match budget.try_charge(t0, amt) {
                Ok(()) => {
                    accepted += amt;
                    prop_assert!(budget.charged_in_window() <= limit);
                }
                Err(_) => {
                    refused += 1;
                }
            }
        }
        prop_assert_eq!(budget.charged_in_window(), accepted);
        prop_assert_eq!(budget.total_charged(), accepted);
        prop_assert_eq!(budget.refusal_count(), refused);

        // Advancing past FUEL_RATE_WINDOW resets the window charge cleanly.
        let t1 = t0 + FUEL_RATE_WINDOW + Duration::from_millis(1);
        budget.try_charge(t1, limit).unwrap();
        prop_assert_eq!(budget.charged_in_window(), limit);
        prop_assert_eq!(budget.total_charged(), accepted + limit);
    }
}
