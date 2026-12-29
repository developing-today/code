//! Cross-module property-based tests for `id_caps::lease_policy` and
//! `id_caps::performance_rank` (run `193758z`, Refs #4403, Refs #25105).

use id_caps::lease_policy::{
    DomainLeasePolicy, LeasePolicyError, LeasePolicyTable, MAX_POLICY_BATCH_SIZE,
    MAX_POLICY_RENEWAL_DELEGATION_DEPTH, MAX_POLICY_TTL_MS, OwnershipScope,
};
use id_caps::performance_rank::{
    PerformanceMeasurement, PerformanceRank, PetnameTrust, ShieldAction, classify, shield_action,
    shield_decision,
};
use proptest::prelude::*;

fn arb_local_scope() -> impl Strategy<Value = OwnershipScope> {
    prop_oneof![
        Just(OwnershipScope::LocalOwner),
        Just(OwnershipScope::LocalPetname),
    ]
}

fn arb_lease_eligible_scope() -> impl Strategy<Value = OwnershipScope> {
    prop_oneof![
        Just(OwnershipScope::DelegatedCapability),
        Just(OwnershipScope::GrantHold),
        Just(OwnershipScope::WorldSession),
        Just(OwnershipScope::WriteEpoch),
        Just(OwnershipScope::NamespaceRegistration),
    ]
}

fn arb_rank() -> impl Strategy<Value = PerformanceRank> {
    prop_oneof![
        Just(PerformanceRank::Excellent),
        Just(PerformanceRank::Good),
        Just(PerformanceRank::Medium),
        Just(PerformanceRank::Poor),
        Just(PerformanceRank::VeryPoor),
    ]
}

fn arb_trust() -> impl Strategy<Value = PetnameTrust> {
    prop_oneof![
        Just(PetnameTrust::Trusted),
        Just(PetnameTrust::Known),
        Just(PetnameTrust::Stranger),
        Just(PetnameTrust::Untrusted),
    ]
}

fn arb_measurement() -> impl Strategy<Value = PerformanceMeasurement> {
    (
        prop_oneof![0u64..=(5u64 << 30), Just(u64::MAX)],
        prop_oneof![0u64..=6_000_000u64, Just(u64::MAX)],
        prop_oneof![0u64..=(600u64 << 20), Just(u64::MAX)],
        prop_oneof![0u64..=30_000u64, Just(u64::MAX)],
    )
        .prop_map(
            |(wasm_memory_bytes, per_tick_fuel, blob_download_bytes, media_complexity)| {
                PerformanceMeasurement {
                    wasm_memory_bytes,
                    per_tick_fuel,
                    blob_download_bytes,
                    media_complexity,
                }
            },
        )
}

proptest! {
    #[test]
    fn prop_local_ownership_never_expires_for_any_ttl_or_batch(
        scope in arb_local_scope(),
        requested_ttl in proptest::option::of(any::<u64>()),
        renewable in any::<bool>(),
        batch_len in prop_oneof![0usize..=2048usize, Just(usize::MAX)],
    ) {
        let table = LeasePolicyTable::default_policy();
        prop_assert!(scope.is_local_non_expiring());
        prop_assert!(!scope.is_lease_eligible());
        prop_assert_eq!(scope.lease_domain(), None);
        prop_assert_eq!(
            scope.require_lease_domain(),
            Err(LeasePolicyError::LocalOwnershipCannotExpire { scope })
        );
        prop_assert_eq!(
            table.policy_for_scope(scope),
            Err(LeasePolicyError::LocalOwnershipCannotExpire { scope })
        );
        prop_assert_eq!(
            table.negotiate_for_scope(scope, requested_ttl, renewable),
            Err(LeasePolicyError::LocalOwnershipCannotExpire { scope })
        );
        prop_assert_eq!(
            table.validate_batch_size(scope, batch_len),
            Err(LeasePolicyError::LocalOwnershipCannotExpire { scope })
        );
    }

    #[test]
    fn prop_lease_domain_bijection_and_negotiation_clamping(
        scope in arb_lease_eligible_scope(),
        requested_ttl in proptest::option::of(any::<u64>()),
        renewable in any::<bool>(),
        batch_len in 0usize..=(MAX_POLICY_BATCH_SIZE + 16),
    ) {
        let table = LeasePolicyTable::default_policy();
        prop_assert!(table.validate().is_ok());
        prop_assert!(!scope.is_local_non_expiring());
        prop_assert!(scope.is_lease_eligible());

        let Ok(domain) = scope.require_lease_domain() else {
            return Err(TestCaseError::fail("lease-eligible scope must map to a domain"));
        };
        prop_assert_eq!(OwnershipScope::from_lease_domain(domain), scope);

        let policy = table.policy_for_domain(domain);
        let negotiated = table.negotiate_for_scope(scope, requested_ttl, renewable);
        match requested_ttl {
            None => {
                let Ok(terms) = negotiated else {
                    return Err(TestCaseError::fail("default TTL negotiation must succeed"));
                };
                prop_assert_eq!(terms.scope, scope);
                prop_assert_eq!(terms.domain, domain);
                prop_assert_eq!(terms.granted_ttl_ms, policy.default_ttl_ms);
                prop_assert_eq!(terms.renewable, renewable);
                prop_assert_eq!(
                    terms.max_renew_ttl_ms,
                    if renewable { policy.max_ttl_ms } else { 0 }
                );
                prop_assert_eq!(
                    terms.recommended_renew_after_ms,
                    policy.recommended_renew_after_ms(terms.granted_ttl_ms)
                );
            }
            Some(0) => {
                prop_assert_eq!(negotiated, Err(LeasePolicyError::ZeroRequestedTtl));
            }
            Some(req) if req < policy.min_ttl_ms => {
                prop_assert_eq!(
                    negotiated,
                    Err(LeasePolicyError::RequestedTtlBelowMin {
                        domain,
                        requested_ttl_ms: req,
                        min_ttl_ms: policy.min_ttl_ms,
                    })
                );
            }
            Some(req) => {
                let Ok(terms) = negotiated else {
                    return Err(TestCaseError::fail("in-range or above-max TTL must clamp"));
                };
                let expected = req.min(policy.max_ttl_ms);
                prop_assert_eq!(terms.granted_ttl_ms, expected);
                prop_assert!(terms.granted_ttl_ms >= policy.min_ttl_ms);
                prop_assert!(terms.granted_ttl_ms <= policy.max_ttl_ms);
            }
        }

        let batch_res = table.validate_batch_size(scope, batch_len);
        if batch_len >= 1 && batch_len <= policy.max_batch_size {
            prop_assert!(batch_res.is_ok());
        } else {
            prop_assert!(
                matches!(
                    batch_res,
                    Err(LeasePolicyError::BatchSizeOutOfBounds { .. })
                ),
                "expected BatchSizeOutOfBounds"
            );
        }
    }

    #[test]
    fn prop_domain_lease_policy_validation_bounds(
        min_ttl_ms in 0u64..=5_000u64,
        default_delta in 0u64..=5_000u64,
        max_delta in 0u64..=5_000u64,
        margin in 0u64..=6_000u64,
        depth in 0u8..=(MAX_POLICY_RENEWAL_DELEGATION_DEPTH + 2),
        max_batch_size in 0usize..=(MAX_POLICY_BATCH_SIZE + 4),
    ) {
        let default_ttl_ms = min_ttl_ms.saturating_add(default_delta);
        let max_ttl_ms = default_ttl_ms.saturating_add(max_delta);
        let policy = DomainLeasePolicy {
            min_ttl_ms,
            default_ttl_ms,
            max_ttl_ms,
            min_renewal_margin_ms: margin,
            max_renewal_delegation_depth: depth,
            max_batch_size,
        };
        let scope = OwnershipScope::WorldSession;
        let Ok(domain) = scope.require_lease_domain() else {
            return Err(TestCaseError::fail("WorldSession must map to a domain"));
        };
        let valid = min_ttl_ms > 0
            && max_ttl_ms <= MAX_POLICY_TTL_MS
            && min_ttl_ms <= default_ttl_ms
            && default_ttl_ms <= max_ttl_ms
            && margin > 0
            && margin < min_ttl_ms
            && depth <= MAX_POLICY_RENEWAL_DELEGATION_DEPTH
            && max_batch_size > 0
            && max_batch_size <= MAX_POLICY_BATCH_SIZE;
        prop_assert_eq!(policy.validate(domain).is_ok(), valid);
    }

    #[test]
    fn prop_performance_rank_monotonicity_and_worst_dimension_dominance(
        a in arb_measurement(),
        d_mem in 0u64..=(64u64 << 20),
        d_fuel in 0u64..=100_000u64,
        d_blob in 0u64..=(16u64 << 20),
        d_media in 0u64..=1_000u64,
    ) {
        let b = PerformanceMeasurement {
            wasm_memory_bytes: a.wasm_memory_bytes.saturating_add(d_mem),
            per_tick_fuel: a.per_tick_fuel.saturating_add(d_fuel),
            blob_download_bytes: a.blob_download_bytes.saturating_add(d_blob),
            media_complexity: a.media_complexity.saturating_add(d_media),
        };
        let ra = classify(&a);
        let rb = classify(&b);
        prop_assert!(ra <= rb);

        let only_mem = classify(&PerformanceMeasurement {
            wasm_memory_bytes: a.wasm_memory_bytes,
            per_tick_fuel: 0,
            blob_download_bytes: 0,
            media_complexity: 0,
        });
        let only_fuel = classify(&PerformanceMeasurement {
            wasm_memory_bytes: 0,
            per_tick_fuel: a.per_tick_fuel,
            blob_download_bytes: 0,
            media_complexity: 0,
        });
        let only_blob = classify(&PerformanceMeasurement {
            wasm_memory_bytes: 0,
            per_tick_fuel: 0,
            blob_download_bytes: a.blob_download_bytes,
            media_complexity: 0,
        });
        let only_media = classify(&PerformanceMeasurement {
            wasm_memory_bytes: 0,
            per_tick_fuel: 0,
            blob_download_bytes: 0,
            media_complexity: a.media_complexity,
        });
        let max_dim = [only_mem, only_fuel, only_blob, only_media]
            .into_iter()
            .max()
            .unwrap_or(PerformanceRank::Excellent);
        prop_assert_eq!(ra, max_dim);

        let Ok(json) = serde_json::to_string(&a) else {
            return Err(TestCaseError::fail("PerformanceMeasurement must serialize"));
        };
        let Ok(decoded) = serde_json::from_str::<PerformanceMeasurement>(&json) else {
            return Err(TestCaseError::fail("PerformanceMeasurement must deserialize"));
        };
        prop_assert_eq!(decoded, a);
    }

    #[test]
    fn prop_shield_action_table_and_cross_module_session_lease_isolation(
        m in arb_measurement(),
        minimum in arb_rank(),
        trust in arb_trust(),
        req_ttl in proptest::option::of(15_000u64..=10_000_000u64),
    ) {
        let decision = shield_decision(&m, minimum, trust);
        let rank = classify(&m);
        prop_assert_eq!(decision.rank, rank);
        prop_assert_eq!(decision.minimum, minimum);
        prop_assert_eq!(decision.trust, trust);
        prop_assert_eq!(decision.action, shield_action(rank, minimum, trust));

        if rank <= minimum {
            prop_assert_eq!(decision.action, ShieldAction::Show);
        } else {
            let expected = match trust {
                PetnameTrust::Trusted => ShieldAction::Degrade,
                PetnameTrust::Known => ShieldAction::SubstituteFallback,
                PetnameTrust::Stranger | PetnameTrust::Untrusted => ShieldAction::Block,
            };
            prop_assert_eq!(decision.action, expected);
        }

        // Cross-module invariant: local petname/owner scopes never expire
        // regardless of performance shield verdict, while WorldSession leases
        // remain clamped to the default table ceiling.
        let table = LeasePolicyTable::default_policy();
        prop_assert!(table
            .negotiate_for_scope(OwnershipScope::LocalPetname, req_ttl, true)
            .is_err());
        let Ok(terms) = table.negotiate_for_scope(OwnershipScope::WorldSession, req_ttl, true)
        else {
            return Err(TestCaseError::fail("WorldSession negotiation in range must succeed"));
        };
        prop_assert!(terms.granted_ttl_ms <= table.world_session.max_ttl_ms);
        prop_assert!(terms.granted_ttl_ms >= table.world_session.min_ttl_ms);
    }
}
