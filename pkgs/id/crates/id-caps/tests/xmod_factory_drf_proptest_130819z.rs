//! Cross-module property-based tests for `factory_discreetness` and `quota_cap::drf`
//! (#4403, #25105).
//!
//! Covers:
//! - `verify_factory_discreetness` precedence (uncertified -> undeclared -> discreet proof)
//! - `sense_key_projection` read-only filtering vs. exfiltration/write refusal
//! - `DrfScheduler` conservation invariant across multi-tenant scheduling, release,
//!   and lease revocation
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::factory_discreetness::{
    DiscreetnessRefusal, sense_key_projection, verify_factory_discreetness,
};
use id_caps::quota_cap::{
    DrfScheduler, QuotaCapToken, ReclaimReason, ResourceVector,
};
use id_caps::used_caps::UsedCaps;
use id_caps::world_caps::{ImpurityKind, WANTS_VERSION};
use id_core::jini_lease::{
    LEASE_WIRE_VERSION, LeaseDomain, LeaseFence, LeaseGrant, LeaseId, LeaseToken, LocalLeaseWindow,
};
use proptest::prelude::*;

fn certified_used(names: &[&str]) -> UsedCaps {
    let record = serde_json::json!({
        "v": WANTS_VERSION,
        "subject": "xmod-factory-drf",
        "used": names,
        "certified": true,
        "entry_points": ["init"],
        "scope": "whole-world",
        "unreachable_refs": [],
    });
    let (_, parsed) = UsedCaps::parse_record(&record.to_string()).unwrap();
    parsed
}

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
    fn prop_factory_discreetness_and_sense_key_projection(
        include_time in any::<bool>(),
        declare_time in any::<bool>(),
        include_fetch in any::<bool>(),
    ) {
        // Uncertified scan is always rejected first.
        let uncert = UsedCaps::new(
            BTreeSet::new(),
            false,
            BTreeSet::from(["init".to_owned()]),
            false,
            BTreeSet::new(),
        )
        .unwrap();
        prop_assert_eq!(
            verify_factory_discreetness(&uncert, &BTreeSet::new()),
            Err(DiscreetnessRefusal::UncertifiedScan)
        );

        let mut used_names: Vec<&str> = Vec::new();
        let mut declared = BTreeSet::new();
        if include_time {
            used_names.push("time.now");
        }
        if declare_time {
            declared.insert("time.now".to_owned());
        }
        if include_fetch {
            used_names.push("http.fetch");
            declared.insert("http.fetch".to_owned());
        }

        let used = certified_used(&used_names);
        let partition = used.partition_by_purity();
        let result = verify_factory_discreetness(&used, &declared);

        if include_time && !declare_time {
            prop_assert!(matches!(result, Err(DiscreetnessRefusal::UndeclaredUse { .. })), "expected UndeclaredUse refusal");
        } else if include_fetch {
            prop_assert!(result.is_err());
            prop_assert!(sense_key_projection(&partition).is_err());
        } else {
            let proof = result.unwrap();
            prop_assert_eq!(proof.used, used.used().clone());
            prop_assert_eq!(proof.declared, declared);
            // Sense-key projection is narrower than discreetness
            // (factory_discreetness.rs `sense_key_projection`): only pure
            // and AmbientRead capabilities project. `time.now` is
            // Nondeterministic (world_caps purity table), which
            // discreetness tolerates but a sense key cannot carry.
            match sense_key_projection(&partition) {
                Ok(proj) => {
                    prop_assert!(!include_time);
                    prop_assert_eq!(proj.read_only.contains("time.now"), include_time);
                }
                Err(refusal) => {
                    prop_assert!(include_time);
                    prop_assert_eq!(refusal.capability, "time.now");
                    prop_assert_eq!(refusal.kind, ImpurityKind::Nondeterministic);
                }
            }
        }
    }

    #[test]
    fn prop_drf_scheduler_conservation_across_schedule_and_revoke(
        pool_cpu in 100u64..=1_000u64,
        pool_mem in 100u64..=1_000u64,
        demand_a in 10u64..=100u64,
        demand_b in 10u64..=100u64,
        rounds in 1usize..=8usize,
    ) {
        let pool = rvec(pool_cpu, pool_mem, 1_000, 1_000, 1_000, 100);
        let mut sched = DrfScheduler::new(pool).unwrap();
        prop_assert!(sched.conservation_invariant_holds());

        let root_sk = SigningKey::from_bytes(&[1u8; 32]);
        let grantor_sk = SigningKey::from_bytes(&[2u8; 32]);
        let holder_a = SigningKey::from_bytes(&[3u8; 32]);
        let holder_b = SigningKey::from_bytes(&[4u8; 32]);
        let root_pk = root_sk.verifying_key().to_bytes();
        let grantor_pk = grantor_sk.verifying_key().to_bytes();

        let (lease_a, tok_a) = mint_lease_and_token(
            &root_sk, &grantor_sk, &holder_a, "tenant-a", pool, 60_000, 1, 10,
        );
        let (lease_b, tok_b) = mint_lease_and_token(
            &root_sk, &grantor_sk, &holder_b, "tenant-b", pool, 60_000, 1, 20,
        );

        let window = LocalLeaseWindow::new(1_000, 60_000).unwrap();
        let fence = LeaseFence::new(1);
        sched
            .register_tenant(
                "tenant-a",
                &[tok_a],
                &root_pk,
                &lease_a,
                &grantor_pk,
                window,
                fence,
                rvec(demand_a, demand_a, 10, 10, 10, 1),
                1_000,
            )
            .unwrap();
        sched
            .register_tenant(
                "tenant-b",
                &[tok_b],
                &root_pk,
                &lease_b,
                &grantor_pk,
                window,
                fence,
                rvec(demand_b, demand_b, 10, 10, 10, 1),
                1_000,
            )
            .unwrap();

        let _grants = sched.schedule_round(1_000, rounds);
        prop_assert!(sched.conservation_invariant_holds());

        let reclaimed_a = sched.revoke_lease(&lease_a.lease_id());
        prop_assert_eq!(reclaimed_a.len(), 1);
        prop_assert_eq!(reclaimed_a[0].reason, ReclaimReason::LeaseRevoked);
        prop_assert!(sched.conservation_invariant_holds());

        let reclaimed_b = sched.revoke_lease(&lease_b.lease_id());
        prop_assert_eq!(reclaimed_b.len(), 1);
        prop_assert!(sched.conservation_invariant_holds());
        prop_assert_eq!(sched.pool_remaining(), pool);
    }
}
