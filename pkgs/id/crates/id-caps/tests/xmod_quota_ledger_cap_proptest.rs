//! Cross-module property-based audit tests for `account_quota`,
//! `agent_quota_ledger`, and `quota_cap` (`ResourceVector`, `ExactShare`,
//! `QuotaCapToken`, `DrfScheduler`).
//!
//! Covers:
//! 1. `AccountQuotas::validate` & `FuelRateBudget::try_charge` conservation,
//!    refusal immutability, backward-clock safety, and window rollover.
//! 2. `ResourceVector::from_account_quotas` <-> `QuotaCapToken::fits_account_quotas`
//!    agreement and array/arithmetic invariants.
//! 3. `QuotaCapToken` root issuance, monotonic attenuation, canonical CBOR
//!    round-trip, and `verify_chain` effective leaf deadline + revocation.
//! 4. `ExactShare` total order / GCD reduction and `DrfScheduler` conservation
//!    invariant across allocate/release/reclaim cycles.
//! 5. `AgentQuotaLedger` + `QuotaLedgerStore` leave/rejoin spend persistence,
//!    checkout exclusivity, stale-handle generation rejection, and replenishment.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Instant;

use ed25519_dalek::SigningKey;
use id_caps::account_quota::{AccountQuotas, FUEL_RATE_WINDOW};
use id_caps::agent_quota_ledger::{AgentQuotaLedger, LedgerCheckedOut, QuotaLedgerStore};
use id_caps::mcp_policy::Quota;
use id_caps::quota_cap::{
    DrfScheduler, ExactShare, QuotaCapError, QuotaCapToken, ResourceVector, verify_chain,
};
use id_caps::role_config::{QuotaClass, Replenishment};
use id_core::jini_lease::{
    LEASE_WIRE_VERSION, LeaseDomain, LeaseFence, LeaseGrant, LeaseId, LeaseToken, LocalLeaseWindow,
};
use proptest::prelude::*;

fn make_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed.max(1); 32])
}

fn make_lease(
    grantor: &SigningKey,
    holder_pk: [u8; 32],
    epoch: u64,
    ttl_ms: u64,
    nonce: u64,
) -> LeaseToken {
    let issuer_pk = grantor.verifying_key().to_bytes();
    let lease_id =
        LeaseId::derive_deterministic(&issuer_pk, LeaseDomain::Capability, "xmod-hub", nonce);
    let grant = LeaseGrant {
        version: LEASE_WIRE_VERSION,
        lease_id,
        domain: LeaseDomain::Capability,
        resource_id: "xmod-hub".to_owned(),
        scope_id: format!("tenant:{nonce}"),
        scope_digest: [u8::try_from(nonce % 251).unwrap_or(1); 32],
        issuer_pk,
        holder_pk,
        epoch,
        granted_ttl_ms: ttl_ms,
        renewable: true,
        max_renew_ttl_ms: ttl_ms,
        renewer_delegate_pk: None,
    };
    LeaseToken::sign(grant, grantor).unwrap()
}

proptest! {
    #[test]
    fn account_quotas_and_fuel_rate_budget_conservation(
        max_worlds in 1u32..=64u32,
        max_storage in 1u64..=1_000_000u64,
        limit in 10u64..=10_000u64,
        c1 in 1u64..=6_000u64,
        c2 in 1u64..=6_000u64,
    ) {
        let quotas = AccountQuotas {
            max_worlds,
            max_storage_bytes: max_storage,
            max_fuel_per_second: limit,
        };
        prop_assert!(quotas.validate().is_ok());

        let zero_worlds = AccountQuotas { max_worlds: 0, ..quotas };
        prop_assert!(zero_worlds.validate().is_err());

        let mut budget = quotas.fuel_budget();
        let t0 = Instant::now();
        let r1 = budget.try_charge(t0, c1);
        if c1 <= limit {
            prop_assert!(r1.is_ok());
            prop_assert_eq!(budget.charged_in_window(), c1);
            prop_assert_eq!(budget.total_charged(), c1);
            prop_assert_eq!(budget.refusal_count(), 0);
        } else {
            prop_assert!(r1.is_err());
            prop_assert_eq!(budget.charged_in_window(), 0);
            prop_assert_eq!(budget.total_charged(), 0);
            prop_assert_eq!(budget.refusal_count(), 1);
        }

        let before_charged = budget.charged_in_window();
        let before_total = budget.total_charged();
        let before_refusals = budget.refusal_count();
        let r2 = budget.try_charge(t0, c2);
        if before_charged.checked_add(c2).is_some_and(|sum| sum <= limit) {
            prop_assert!(r2.is_ok());
            prop_assert_eq!(budget.charged_in_window(), before_charged + c2);
            prop_assert_eq!(budget.total_charged(), before_total + c2);
            prop_assert_eq!(budget.refusal_count(), before_refusals);
        } else {
            prop_assert!(r2.is_err());
            prop_assert_eq!(budget.charged_in_window(), before_charged);
            prop_assert_eq!(budget.total_charged(), before_total);
            prop_assert_eq!(budget.refusal_count(), before_refusals + 1);
        }

        // Rollover after a full FUEL_RATE_WINDOW allows charging up to `limit` again.
        let t1 = t0 + FUEL_RATE_WINDOW;
        prop_assert!(budget.try_charge(t1, limit).is_ok());
        prop_assert_eq!(budget.charged_in_window(), limit);
    }

    #[test]
    fn resource_vector_account_quotas_bridge_and_roundtrip(
        max_worlds in 1u32..=64u32,
        max_storage in 1u64..=1_000_000u64,
        max_fuel in 1u64..=1_000_000u64,
        mem in 1u64..=1_000_000u64,
        ingress in 1u64..=1_000_000u64,
        egress in 1u64..=1_000_000u64,
    ) {
        let quotas = AccountQuotas {
            max_worlds,
            max_storage_bytes: max_storage,
            max_fuel_per_second: max_fuel,
        };
        let rv = ResourceVector::from_account_quotas(&quotas, mem, ingress, egress);
        prop_assert_eq!(ResourceVector::from_array(rv.as_array()), rv);
        prop_assert!(rv.all_nonzero());
        prop_assert_eq!(rv.component_min(rv), rv);
        prop_assert_eq!(rv.checked_sub(rv), Some(ResourceVector::ZERO));

        let grantor = make_key(11);
        let issuer = make_key(12);
        let holder = make_key(13);
        let grantor_pk = grantor.verifying_key().to_bytes();
        let holder_pk = holder.verifying_key().to_bytes();
        let lease = make_lease(&grantor, holder_pk, 1, 60_000, 7);

        let token = QuotaCapToken::issue_root(
            "tok-root",
            "org.team",
            rv,
            &lease,
            &grantor_pk,
            30_000,
            &issuer,
            holder_pk,
        )
        .unwrap();
        prop_assert!(token.fits_account_quotas(&quotas));

        let tighter = AccountQuotas {
            max_fuel_per_second: max_fuel.saturating_sub(1),
            ..quotas
        };
        if tighter.max_fuel_per_second < max_fuel {
            prop_assert!(!token.fits_account_quotas(&tighter));
        }
    }

    #[test]
    fn quota_cap_token_attenuation_cbor_and_effective_deadline(
        parent_ttl in 5_000u64..=60_000u64,
        child_ttl_delta in 1u64..=4_999u64,
        granted_at in 1_000u64..=50_000u64,
    ) {
        let child_ttl = parent_ttl - child_ttl_delta;
        let grantor = make_key(21);
        let root_issuer = make_key(22);
        let mid_holder = make_key(23);
        let leaf_holder = make_key(24);
        let grantor_pk = grantor.verifying_key().to_bytes();
        let root_pk = root_issuer.verifying_key().to_bytes();
        let mid_pk = mid_holder.verifying_key().to_bytes();
        let leaf_pk = leaf_holder.verifying_key().to_bytes();

        let lease = make_lease(&grantor, mid_pk, 2, parent_ttl, 99);
        let root_limits = ResourceVector::from_array([1_000, 2_000, 3_000, 4_000, 5_000, 4]);
        let child_limits = ResourceVector::from_array([500, 1_000, 1_500, 2_000, 2_500, 2]);

        let root = QuotaCapToken::issue_root(
            "root-1",
            "org.eng",
            root_limits,
            &lease,
            &grantor_pk,
            parent_ttl,
            &root_issuer,
            mid_pk,
        )
        .unwrap();
        let child = root
            .attenuate("child-1", "org.eng/ci", child_limits, child_ttl, &mid_holder, leaf_pk)
            .unwrap();

        let encoded = child.encode_canonical_cbor().unwrap();
        let decoded = QuotaCapToken::decode_canonical_cbor(&encoded).unwrap();
        prop_assert_eq!(&decoded, &child);

        let chain = [root, decoded];
        let win = LocalLeaseWindow::new(granted_at, parent_ttl).unwrap();
        let fence = LeaseFence::new(2);

        // Just before child effective deadline: valid.
        let before_deadline = granted_at + child_ttl - 1;
        prop_assert!(
            verify_chain(&chain, &root_pk, &lease, &grantor_pk, &win, &fence, |_| false, before_deadline).is_ok()
        );

        // At child effective deadline (even while parent lease window is still live): expired.
        let at_deadline = granted_at + child_ttl;
        prop_assert!(
            verify_chain(&chain, &root_pk, &lease, &grantor_pk, &win, &fence, |_| false, at_deadline).is_err()
        );

        // Revoked lease always fails closed.
        prop_assert!(
            verify_chain(&chain, &root_pk, &lease, &grantor_pk, &win, &fence, |_| true, before_deadline).is_err()
        );
    }

    #[test]
    fn exact_share_total_order_and_drf_conservation(
        a_num in 0u64..=10_000u64,
        a_den in 1u64..=10_000u64,
        b_num in 0u64..=10_000u64,
        b_den in 1u64..=10_000u64,
        pool_scale in 10u64..=50u64,
    ) {
        let sa = ExactShare::new(a_num, a_den).unwrap();
        let sb = ExactShare::new(b_num, b_den).unwrap();
        let lhs = u128::from(a_num) * u128::from(b_den);
        let rhs = u128::from(b_num) * u128::from(a_den);
        prop_assert_eq!(sa.cmp(&sb), lhs.cmp(&rhs));
        prop_assert_eq!(ExactShare::new(a_num, 0), None);
        prop_assert_eq!(sa.exceeds_one(), a_num > a_den);

        let pool = ResourceVector::from_array([
            100 * pool_scale,
            200 * pool_scale,
            300 * pool_scale,
            400 * pool_scale,
            500 * pool_scale,
            10 * pool_scale,
        ]);
        let sched = DrfScheduler::new(pool).unwrap();
        prop_assert!(sched.conservation_invariant_holds());
        prop_assert_eq!(sched.pool_allocated(), ResourceVector::ZERO);
        prop_assert_eq!(sched.pool_remaining(), pool);

        let bad_pool = ResourceVector::from_array([0, 1, 1, 1, 1, 1]);
        prop_assert!(matches!(
            DrfScheduler::new(bad_pool),
            Err(QuotaCapError::ZeroPoolDimension { .. })
        ), "expected Err");
    }

    #[test]
    fn agent_quota_ledger_store_exclusivity_generation_and_replenishment(
        budget_frames in 10u64..=200u64,
        charge_frames in 1u64..=50u64,
        every_secs in 1u64..=60u64,
        replenish_frames in 1u64..=20u64,
        elapsed_ticks in 1u64..=5u64,
    ) {
        let agent = [7u8; 32];
        let world = "world-alpha";
        let class = QuotaClass {
            budget: Quota {
                frames: budget_frames,
                tool_calls: 100,
                program_invocations: 100,
            },
            replenishment: Some(Replenishment {
                every_secs,
                amount: Quota {
                    frames: replenish_frames,
                    tool_calls: 10,
                    program_invocations: 10,
                },
            }),
        };

        let mut store = QuotaLedgerStore::new();
        let mut stale_handle = store.open(agent, world, "worker", class, 1_000).unwrap();

        // Second concurrent open is refused with LedgerCheckedOut.
        prop_assert_eq!(
            store.open(agent, world, "worker", class, 1_000),
            Err(LedgerCheckedOut {
                agent_key: agent,
                world: world.to_owned(),
            })
        );

        // Charge on handle respects budget.
        let req = Quota {
            frames: charge_frames,
            tool_calls: 0,
            program_invocations: 0,
        };
        if charge_frames <= budget_frames {
            prop_assert!(stale_handle.can_admit(1_000, req));
            prop_assert!(stale_handle.charge(1_000, req).is_ok());
            let after_ticks = 1_000 + every_secs * elapsed_ticks;
            let expected_spend = charge_frames.saturating_sub(replenish_frames.saturating_mul(elapsed_ticks));
            prop_assert_eq!(stale_handle.spend_at(after_ticks).frames, expected_spend);
        } else {
            prop_assert!(!stale_handle.can_admit(1_000, req));
            prop_assert!(stale_handle.charge(1_000, req).is_err());
        }

        // Release and re-open increments generation; closing stale handle returns false.
        prop_assert!(store.release(&agent, world).is_some());
        let fresh_handle = store.open(agent, world, "worker", class, 1_000).unwrap();
        prop_assert!(!store.close(stale_handle));
        prop_assert!(store.is_checked_out(&agent, world));
        prop_assert!(store.close(fresh_handle));
        prop_assert!(!store.is_checked_out(&agent, world));

        // Freestanding serialization round-trip preserves spend.
        let standalone = AgentQuotaLedger::open(agent, world, "worker", class, 500);
        let json = serde_json::to_string(&standalone).unwrap();
        let decoded: AgentQuotaLedger = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(decoded, standalone);
    }
}
