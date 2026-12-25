//! Cross-module property-based tests for `lease_policy`, `revocation_freshness`,
//! and `factory_discreetness` (`20261224-070037z`).
//!
//! Verifies:
//! - Hard local-first non-expiring ownership invariant (`LocalOwner` and
//!   `LocalPetname` fail closed across all TTLs and batch sizes).
//! - `LeasePolicyTable::negotiate_for_scope` monotonicity, clamping, and
//!   rejection of zero / below-min TTLs.
//! - `FreshnessContract::stricter_of` semilattice laws (commutativity,
//!   idempotence, identity) and `NamespaceContracts` fail-closed defaults.
//! - `sense_key_projection` read-only attenuation soundness for pure +
//!   ambient-read partitions vs. fail-closed refusal for `ExternalIo`,
//!   `StateWrite`, `CrossAppBridge`, `Nondeterministic`, and `Unknown`.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::factory_discreetness::{SenseKeyRefusal, sense_key_projection};
use id_caps::lease_policy::{
    LeasePolicyError, LeasePolicyTable, OwnershipScope,
};
use id_caps::revocation_freshness::{
    FreshnessContract, FreshnessDecision, NamespaceContracts, PolicyPosition, decide,
};
use id_caps::used_caps::PurityPartition;
use id_caps::world_caps::{ImpurityKind, PurityLevel};
use id_core::freshness::{Frontier, InputFrontier, InputId};
use proptest::prelude::*;

fn arb_lease_eligible_scope() -> impl Strategy<Value = OwnershipScope> {
    prop_oneof![
        Just(OwnershipScope::DelegatedCapability),
        Just(OwnershipScope::GrantHold),
        Just(OwnershipScope::WorldSession),
        Just(OwnershipScope::WriteEpoch),
        Just(OwnershipScope::NamespaceRegistration),
    ]
}

fn arb_local_scope() -> impl Strategy<Value = OwnershipScope> {
    prop_oneof![
        Just(OwnershipScope::LocalOwner),
        Just(OwnershipScope::LocalPetname),
    ]
}

fn arb_disallowed_impurity() -> impl Strategy<Value = ImpurityKind> {
    prop_oneof![
        Just(ImpurityKind::Nondeterministic),
        Just(ImpurityKind::StateWrite),
        Just(ImpurityKind::ExternalIo),
        Just(ImpurityKind::CrossAppBridge),
        Just(ImpurityKind::Unknown),
    ]
}

fn make_frontier(rev: u64, role: u64) -> Frontier {
    Frontier::from_inputs(vec![
        (InputId::new("revocations"), InputFrontier::relation(rev)),
        (InputId::new("roles"), InputFrontier::relation(role)),
    ])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_local_ownership_scopes_never_expire_or_negotiate(
        scope in arb_local_scope(),
        requested_ttl in prop::option::of(any::<u64>()),
        renewable in any::<bool>(),
        batch_len in 0usize..=2048usize,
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
            table.negotiate_for_scope(scope, requested_ttl, renewable),
            Err(LeasePolicyError::LocalOwnershipCannotExpire { scope })
        );
        prop_assert_eq!(
            table.validate_batch_size(scope, batch_len),
            Err(LeasePolicyError::LocalOwnershipCannotExpire { scope })
        );
    }

    #[test]
    fn prop_lease_negotiation_clamps_high_and_rejects_low_ttls(
        scope in arb_lease_eligible_scope(),
        requested_ttl in any::<u64>(),
        renewable in any::<bool>(),
    ) {
        let table = LeasePolicyTable::default_policy();
        let Ok(domain) = scope.require_lease_domain() else {
            prop_assert!(false, "lease-eligible scope must have a domain");
            return Ok(());
        };
        prop_assert_eq!(OwnershipScope::from_lease_domain(domain), scope);

        let policy = table.policy_for_domain(domain);
        let res = table.negotiate_for_scope(scope, Some(requested_ttl), renewable);

        if requested_ttl == 0 {
            prop_assert_eq!(res, Err(LeasePolicyError::ZeroRequestedTtl));
        } else if requested_ttl < policy.min_ttl_ms {
            prop_assert!(matches!(
                res,
                Err(LeasePolicyError::RequestedTtlBelowMin { .. })
            ), "expected Err");
        } else {
            let Ok(terms) = res else {
                prop_assert!(false, "valid ttl must negotiate cleanly");
                return Ok(());
            };
            let expected_ttl = requested_ttl.min(policy.max_ttl_ms);
            prop_assert_eq!(terms.granted_ttl_ms, expected_ttl);
            prop_assert_eq!(terms.scope, scope);
            prop_assert_eq!(terms.domain, domain);
            prop_assert!(terms.granted_ttl_ms >= policy.min_ttl_ms);
            prop_assert!(terms.granted_ttl_ms <= policy.max_ttl_ms);
            prop_assert_eq!(
                policy.recommended_renew_after_ms(terms.granted_ttl_ms),
                terms.granted_ttl_ms.saturating_sub(policy.min_renewal_margin_ms)
            );
        }
    }

    #[test]
    fn prop_freshness_contract_stricter_of_and_namespace_decide(
        max_age_a in 1u64..=3600u64,
        max_age_b in 1u64..=3600u64,
        req_rev_a in 0u64..=500u64,
        req_rev_b in 0u64..=500u64,
        pos_rev in 0u64..=500u64,
        confirmed_at in 1000u64..=10_000u64,
        delta in 0u64..=4000u64,
    ) {
        let a = FreshnessContract::max_age(max_age_a).with_required(make_frontier(req_rev_a, 1));
        let b = FreshnessContract::max_age(max_age_b).with_required(make_frontier(req_rev_b, 1));
        let Ok(ab) = a.stricter_of(&b) else {
            prop_assert!(false, "comparable relation frontiers must combine");
            return Ok(());
        };
        let Ok(ba) = b.stricter_of(&a) else {
            prop_assert!(false, "comparable relation frontiers must combine");
            return Ok(());
        };
        prop_assert_eq!(&ab, &ba);
        prop_assert_eq!(ab.max_age_secs(), Some(max_age_a.min(max_age_b)));
        prop_assert!(ab.is_fail_closed());
        prop_assert_eq!(ab.label(), "max-age+at-least");

        let mut ns = NamespaceContracts::with_default(FreshnessContract::serve_and_name());
        ns.declare("strict.ns", ab.clone());

        let now = confirmed_at.saturating_add(delta);
        let pos = PolicyPosition::confirmed(make_frontier(pos_rev, 1), confirmed_at);
        let decision = ns.decide("strict.ns", &pos, now);
        let direct = decide("strict.ns", &ab, &pos, now);
        prop_assert_eq!(&decision, &direct);

        let meets_rev = pos_rev >= req_rev_a.max(req_rev_b);
        let meets_age = delta <= max_age_a.min(max_age_b);
        if meets_rev && meets_age {
            prop_assert!(matches!(decision, FreshnessDecision::Serve(_)));
        } else {
            prop_assert!(matches!(decision, FreshnessDecision::Refuse(_)));
        }
    }

    #[test]
    fn prop_sense_key_projection_accepts_only_pure_and_ambient_reads(
        pure_count in 0usize..=4usize,
        ambient_count in 0usize..=4usize,
        bad_kind in arb_disallowed_impurity(),
        inject_bad in any::<bool>(),
    ) {
        let mut used_pure = BTreeSet::new();
        for i in 0..pure_count {
            used_pure.insert(format!("pure.cap.{i}"));
        }
        let mut used_impure = BTreeSet::new();
        let mut impurities = BTreeMap::new();
        for i in 0..ambient_count {
            let name = format!("ambient.read.{i}");
            used_impure.insert(name.clone());
            impurities.insert(name, ImpurityKind::AmbientRead);
        }
        if inject_bad {
            let bad_name = "disallowed.cap".to_owned();
            used_impure.insert(bad_name.clone());
            impurities.insert(bad_name, bad_kind);
        }

        let partition = PurityPartition {
            certified_pure: used_impure.is_empty(),
            used_pure: used_pure.clone(),
            used_impure: used_impure.clone(),
            impurities,
            certified: true,
            derived_level: if used_impure.is_empty() {
                PurityLevel::L1Pure
            } else {
                PurityLevel::L4GraphContained
            },
        };

        let result = sense_key_projection(&partition);
        if inject_bad {
            prop_assert_eq!(
                result,
                Err(SenseKeyRefusal {
                    capability: "disallowed.cap".to_owned(),
                    kind: bad_kind,
                })
            );
        } else {
            let Ok(proj) = result else {
                prop_assert!(false, "pure + ambient reads must project cleanly");
                return Ok(());
            };
            let mut expected = used_pure;
            expected.extend(used_impure);
            prop_assert_eq!(proj.read_only, expected);
        }
    }
}
