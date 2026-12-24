#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Cross-module property-based invariants across `lease_policy`,
//! `revocation_freshness`, and `admission_lock`.

use id_caps::admission_lock::{
    LockError, LockExpr, LockRef, MAX_LOCK_DEPTH, Verb, decode_key_hex, scope_by_name,
    validate_lock,
};
use id_caps::lease_policy::{
    DomainLeasePolicy, LeasePolicyError, MAX_POLICY_BATCH_SIZE,
    MAX_POLICY_RENEWAL_DELEGATION_DEPTH, MAX_POLICY_TTL_MS, OwnershipScope,
};
use id_caps::revocation_freshness::{
    FreshnessContract, FreshnessDecision, FreshnessRefusal, NamespaceContracts, PolicyPosition,
};
use id_core::freshness::Frontier;
use proptest::prelude::*;

proptest! {
    #[test]
    fn proptest_lease_policy_ownership_bijection_and_domain_validation(
        min_ttl in 2u64..=10_000u64,
        default_delta in 0u64..=10_000u64,
        max_delta in 0u64..=10_000u64,
        margin_offset in 1u64..=9_999u64,
        depth in 0u8..=MAX_POLICY_RENEWAL_DELEGATION_DEPTH,
        batch in 1usize..=MAX_POLICY_BATCH_SIZE,
        remaining in 0u64..=20_000u64,
    ) {
        // OwnershipScope bijection & local non-expiring invariant.
        for scope in OwnershipScope::ALL {
            if scope.is_local_non_expiring() {
                prop_assert!(!scope.is_lease_eligible());
                prop_assert!(scope.lease_domain().is_none());
                prop_assert_eq!(
                    scope.require_lease_domain(),
                    Err(LeasePolicyError::LocalOwnershipCannotExpire { scope })
                );
            } else {
                prop_assert!(scope.is_lease_eligible());
                let domain = scope.require_lease_domain().unwrap();
                prop_assert_eq!(OwnershipScope::from_lease_domain(domain), scope);
            }
        }

        let default_ttl = min_ttl.saturating_add(default_delta).min(MAX_POLICY_TTL_MS);
        let max_ttl = default_ttl.saturating_add(max_delta).min(MAX_POLICY_TTL_MS);
        let margin = (margin_offset % (min_ttl - 1)).max(1);

        let policy = DomainLeasePolicy {
            min_ttl_ms: min_ttl,
            default_ttl_ms: default_ttl,
            max_ttl_ms: max_ttl,
            min_renewal_margin_ms: margin,
            max_renewal_delegation_depth: depth,
            max_batch_size: batch,
        };
        let domain = OwnershipScope::DelegatedCapability.require_lease_domain().unwrap();
        prop_assert!(policy.validate(domain).is_ok());
        prop_assert_eq!(policy.allows_renewal_delegation(), depth > 0);
        prop_assert_eq!(policy.is_within_renewal_window(remaining), remaining <= margin);
        prop_assert!(policy.recommended_renew_after_ms(default_ttl) <= default_ttl);

        // Exceeding MAX_POLICY_TTL_MS is refused fail-closed.
        let mut bad = policy;
        bad.max_ttl_ms = MAX_POLICY_TTL_MS.saturating_add(1);
        prop_assert!(bad.validate(domain).is_err());
    }

    #[test]
    fn proptest_revocation_freshness_contract_stricter_and_age_enforcement(
        max_age_a in 1u64..=3600u64,
        max_age_b in 1u64..=3600u64,
        confirmed_at in 1u64..=1_000_000u64,
        age_delta in 0u64..=7200u64,
    ) {
        let ca = FreshnessContract::max_age(max_age_a);
        let cb = FreshnessContract::max_age(max_age_b);
        let stricter = ca.stricter_of(&cb).unwrap();
        prop_assert_eq!(stricter.max_age_secs(), Some(max_age_a.min(max_age_b)));
        prop_assert!(stricter.is_fail_closed());

        let mut contracts = NamespaceContracts::new();
        contracts.declare("ns.strict", ca);

        // Unconfirmed position is always refused under max_age contract.
        let unconf = PolicyPosition::unconfirmed(Frontier::new());
        let now = confirmed_at.saturating_add(age_delta);
        prop_assert_eq!(
            contracts.decide("ns.strict", &unconf, now),
            FreshnessDecision::Refuse(FreshnessRefusal::NeverConfirmed)
        );

        // Confirmed position is served iff age_delta <= max_age_a.
        let conf = PolicyPosition::confirmed(Frontier::new(), confirmed_at);
        let decision = contracts.decide("ns.strict", &conf, now);
        if age_delta <= max_age_a {
            match decision {
                FreshnessDecision::Serve(pos) => {
                    prop_assert_eq!(pos.age_secs, Some(age_delta));
                    prop_assert_eq!(pos.namespace.as_str(), "ns.strict");
                }
                FreshnessDecision::Refuse(r) => prop_assert!(false, "unexpected refusal: {r:?}"),
            }
        } else {
            prop_assert!(matches!(decision, FreshnessDecision::Refuse(_)));
        }

        // Default serve-and-name contract serves even unconfirmed reads.
        prop_assert!(matches!(
            contracts.decide("ns.default", &unconf, now),
            FreshnessDecision::Serve(_)
        ));
    }

    #[test]
    fn proptest_admission_lock_validation_unnegatable_and_depth_bounds(
        key_bytes in any::<[u8; 32]>(),
        verb_idx in 0usize..Verb::ALL.len(),
        extra_depth in 1usize..=4usize,
    ) {
        let hex: String = key_bytes.iter().map(|b| format!("{b:02x}")).collect();
        prop_assert_eq!(decode_key_hex(&hex), Some(key_bytes));

        let verb = Verb::ALL[verb_idx];
        prop_assert_eq!(Verb::from_name(verb.name()), Some(verb));
        prop_assert!(scope_by_name("join").is_some());
        prop_assert!(scope_by_name("unknown_scope_xyz").is_none());

        // Negating Scope or Lock is always rejected fail-closed.
        let bad_neg_scope = LockExpr::Not(Box::new(LockExpr::Scope("join".to_owned())));
        prop_assert!(matches!(validate_lock(&bad_neg_scope), Err(LockError::NegatedPresentedFact)));

        let bad_neg_lock = LockExpr::Not(Box::new(LockExpr::Lock(LockRef {
            domain: "room:stage".to_owned(),
            verb,
        })));
        prop_assert!(matches!(validate_lock(&bad_neg_lock), Err(LockError::NegatedPresentedFact)));

        // Valid Key lock passes.
        let ok_key = LockExpr::Key(hex);
        prop_assert!(validate_lock(&ok_key).is_ok());

        // Exceeding MAX_LOCK_DEPTH is refused fail-closed.
        let mut deep = LockExpr::Const(true);
        for _ in 0..(MAX_LOCK_DEPTH + extra_depth) {
            deep = LockExpr::AllOf(vec![deep]);
        }
        prop_assert!(deep.depth() > MAX_LOCK_DEPTH);
        prop_assert!(validate_lock(&deep).is_err());
    }
}
