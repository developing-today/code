//! Cross-module property-based tests for `use_count_bounds` and `numeric_registry`
//! (#4405, #10277, #22349).
//!
//! Covers:
//! - `HostUseEnforcer` finite-budget accounting and non-consuming denials,
//! - `LocalUsePolicy::unlimited()` `u64::MAX` saturation and monotonic `set_policy`,
//! - `CapabilityGrant` serde isolation (zero use-count state) and independent
//!   per-host `HostUseEnforcer` round-trips,
//! - `NumericRegistry` bitmask kind gating and `NumericNamespacePolicy::ordered()`,
//! - operational `NumericLimits::max_magnitude_bytes` boundaries and kind-before-budget
//!   error precedence,
//! - composed host-local use-count enforcement over `NumericRegistry` write admission.

use id_core::numeric_value::{
    BigInt, KIND_DECIMAL, KIND_INTEGER, NumericLimits, NumericValue,
};
use id_store::numeric_registry::{
    ALL_KINDS, NumericNamespacePolicy, NumericRegistry, NumericRegistryError, POLICY_VERSION,
};
use id_store::use_count_bounds::{
    CapabilityGrant, HostUseEnforcer, LocalUsePolicy, UseDecision,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// A finite `LocalUsePolicy` admits exactly `limit` uses with exact `used` and
    /// `remaining` counts, and subsequent denials never mutate `used`.
    #[test]
    fn prop_use_enforcer_limited_budget_exact_and_denial_non_consuming(
        limit in 0u64..=32u64,
        extra_attempts in 0usize..=16usize,
    ) {
        let grant = CapabilityGrant::new("g-limited", "numeric.write", "host-a");
        let policy = LocalUsePolicy::limited(limit);
        prop_assert!(policy.is_limited());
        prop_assert!(!policy.is_unlimited());

        let mut enforcer = HostUseEnforcer::new(&grant, policy);
        prop_assert_eq!(enforcer.used, 0);
        prop_assert_eq!(enforcer.remaining(), Some(limit));
        prop_assert_eq!(enforcer.would_admit(), limit > 0);
        prop_assert_eq!(enforcer.is_exhausted(), limit == 0);

        for step in 1u64..=limit {
            let decision = enforcer.record_use();
            prop_assert!(decision.is_admitted());
            prop_assert!(!decision.is_denied());
            prop_assert_eq!(
                decision,
                UseDecision::Admitted {
                    used: step,
                    remaining: Some(limit.saturating_sub(step)),
                }
            );
            prop_assert_eq!(enforcer.used, step);
            prop_assert_eq!(enforcer.remaining(), Some(limit.saturating_sub(step)));
        }

        prop_assert!(!enforcer.would_admit());
        prop_assert!(enforcer.is_exhausted());
        prop_assert_eq!(enforcer.remaining(), Some(0));

        for _ in 0..extra_attempts {
            let decision = enforcer.record_use();
            prop_assert!(decision.is_denied());
            prop_assert!(!decision.is_admitted());
            prop_assert_eq!(decision, UseDecision::DeniedLocalLimit { limit });
            prop_assert_eq!(enforcer.used, limit);
            prop_assert_eq!(enforcer.remaining(), Some(0));
        }
    }

    /// Unlimited policies saturate cleanly at `u64::MAX` without wrapping, and
    /// switching to a finite policy via `set_policy` preserves the monotonic `used` counter.
    #[test]
    fn prop_use_enforcer_unlimited_saturation_and_policy_tightening(
        offset_from_max in 0u64..=4u64,
        steps in 1usize..=8usize,
        new_limit in 0u64..=100u64,
    ) {
        let grant = CapabilityGrant::new("g-unlim", "numeric.write", "host-b");
        let policy = LocalUsePolicy::unlimited();
        prop_assert!(policy.is_unlimited());
        prop_assert!(!policy.is_limited());

        let mut enforcer = HostUseEnforcer::new(&grant, policy);
        enforcer.used = u64::MAX.saturating_sub(offset_from_max);

        for _ in 0..steps {
            prop_assert!(enforcer.would_admit());
            prop_assert!(!enforcer.is_exhausted());
            prop_assert_eq!(enforcer.remaining(), None);
            let prev = enforcer.used;
            let decision = enforcer.record_use();
            prop_assert_eq!(
                decision,
                UseDecision::Admitted {
                    used: prev.saturating_add(1),
                    remaining: None,
                }
            );
            prop_assert!(enforcer.used >= prev);
        }

        let saturated_used = enforcer.used;
        enforcer.set_policy(LocalUsePolicy::limited(new_limit));
        prop_assert_eq!(enforcer.used, saturated_used);
        prop_assert_eq!(enforcer.would_admit(), saturated_used < new_limit);
        prop_assert_eq!(
            enforcer.remaining(),
            Some(new_limit.saturating_sub(saturated_used))
        );
    }

    /// `CapabilityGrant` JSON serialization carries no use-count state, while
    /// independent `HostUseEnforcer`s serialize and diverge locally without interference.
    #[test]
    fn prop_capability_grant_serde_isolation_and_host_independence(
        grant_id in "[a-z0-9_-]{1,16}",
        capability in "[a-z.]{1,16}",
        holder in "[a-z0-9_-]{1,16}",
        limit_a in 1u64..=8u64,
        limit_b in 1u64..=8u64,
    ) {
        let grant = CapabilityGrant::new(grant_id, capability, holder);
        let json = serde_json::to_string(&grant)
            .map_err(|err| TestCaseError::fail(format!("grant serialize failed: {err}")))?;
        prop_assert!(!json.contains("max_uses"));
        prop_assert!(!json.contains("\"used\""));

        let decoded: CapabilityGrant = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(format!("grant deserialize failed: {err}")))?;
        prop_assert_eq!(&decoded, &grant);

        let mut host_a = HostUseEnforcer::new(&decoded, LocalUsePolicy::limited(limit_a));
        let mut host_b = HostUseEnforcer::new(&decoded, LocalUsePolicy::limited(limit_b));

        for _ in 0..limit_a {
            prop_assert!(host_a.record_use().is_admitted());
        }
        // Exhausting host_a does not affect host_b.
        prop_assert!(host_a.is_exhausted());
        prop_assert_eq!(host_b.used, 0);
        prop_assert!(host_b.would_admit());
        prop_assert!(host_b.record_use().is_admitted());

        let enforcer_json = serde_json::to_string(&host_a)
            .map_err(|err| TestCaseError::fail(format!("enforcer serialize failed: {err}")))?;
        let enforcer_rt: HostUseEnforcer = serde_json::from_str(&enforcer_json)
            .map_err(|err| TestCaseError::fail(format!("enforcer deserialize failed: {err}")))?;
        prop_assert_eq!(enforcer_rt, host_a);
    }

    /// `NumericRegistry` enforces the `allowed_kinds` bitmask across integer and
    /// decimal values, while `NumericNamespacePolicy::ordered()` admits all kinds.
    #[test]
    fn prop_numeric_registry_kind_mask_gating_and_ordered_default(
        allowed_kinds in 0u8..=7u8,
        int_n in any::<i64>(),
        dec_coeff in any::<i64>(),
        dec_exp in -20i64..=20i64,
    ) {
        let ordered_policy = NumericNamespacePolicy::ordered();
        prop_assert_eq!(ordered_policy.version, POLICY_VERSION);
        prop_assert_eq!(ordered_policy.allowed_kinds, ALL_KINDS);

        let ordered_reg = NumericRegistry::new(ordered_policy);
        prop_assert_eq!(ordered_reg.policy(), ordered_policy);

        let int_val = NumericValue::integer(BigInt::from_i64(int_n));
        let dec_val = NumericValue::decimal(&BigInt::from_i64(dec_coeff), &BigInt::from_i64(dec_exp));

        let ok_int = ordered_reg
            .admit(int_val.clone())
            .map_err(|err| TestCaseError::fail(format!("ordered int admit failed: {err}")))?;
        prop_assert_eq!(ok_int.value(), &int_val);
        let ok_dec = ordered_reg
            .admit(dec_val.clone())
            .map_err(|err| TestCaseError::fail(format!("ordered dec admit failed: {err}")))?;
        prop_assert_eq!(ok_dec.value(), &dec_val);

        let masked = NumericRegistry::new(NumericNamespacePolicy::with_limits(
            allowed_kinds,
            NumericLimits::default(),
        ));
        let int_allowed = (allowed_kinds & (1u8 << KIND_INTEGER)) != 0;
        let dec_allowed = (allowed_kinds & (1u8 << KIND_DECIMAL)) != 0;

        match masked.admit(int_val.clone()) {
            Ok(key) => {
                prop_assert!(int_allowed);
                prop_assert_eq!(key.value(), &int_val);
            }
            Err(err) => {
                prop_assert!(!int_allowed);
                prop_assert_eq!(err.clone(), NumericRegistryError::KindNotAllowed { kind: KIND_INTEGER });
                prop_assert_eq!(err.code(), "kind_not_allowed");
            }
        }

        match masked.admit(dec_val.clone()) {
            Ok(key) => {
                prop_assert!(dec_allowed);
                prop_assert_eq!(key.value(), &dec_val);
            }
            Err(err) => {
                prop_assert!(!dec_allowed);
                prop_assert_eq!(err.clone(), NumericRegistryError::KindNotAllowed { kind: KIND_DECIMAL });
                prop_assert_eq!(err.code(), "kind_not_allowed");
            }
        }
    }

    /// Operational `max_magnitude_bytes` admits magnitudes up to the configured budget,
    /// refuses larger magnitudes with `"resource_limit"`, and evaluates kind checks
    /// strictly before comparator budget checks.
    #[test]
    fn prop_numeric_registry_magnitude_budget_and_kind_precedence(
        max_bytes in 1usize..=16usize,
        extra_bytes in 1usize..=8usize,
        negative in any::<bool>(),
    ) {
        let limits = NumericLimits {
            max_magnitude_bytes: max_bytes,
        };
        let all_reg = NumericRegistry::new(NumericNamespacePolicy::with_limits(ALL_KINDS, limits));

        let within = NumericValue::integer(BigInt::from_be_magnitude(negative, &vec![0xffu8; max_bytes]));
        let admitted = all_reg
            .admit(within.clone())
            .map_err(|err| TestCaseError::fail(format!("within-budget admit failed: {err}")))?;
        prop_assert_eq!(admitted.value(), &within);

        let oversized = NumericValue::integer(BigInt::from_be_magnitude(
            negative,
            &vec![0xffu8; max_bytes.saturating_add(extra_bytes)],
        ));
        let budget_err = match all_reg.admit(oversized.clone()) {
            Ok(_) => return Err(TestCaseError::fail("expected resource_limit error".to_owned())),
            Err(err) => err,
        };
        prop_assert!(matches!(budget_err, NumericRegistryError::Numeric(_)));
        prop_assert_eq!(budget_err.code(), "resource_limit");

        // Kind validation runs before comparator budget checks.
        let decimal_only = NumericRegistry::new(NumericNamespacePolicy::with_limits(
            1u8 << KIND_DECIMAL,
            limits,
        ));
        let kind_err = match decimal_only.admit(oversized) {
            Ok(_) => return Err(TestCaseError::fail("expected KindNotAllowed error".to_owned())),
            Err(err) => err,
        };
        prop_assert_eq!(
            kind_err.clone(),
            NumericRegistryError::KindNotAllowed { kind: KIND_INTEGER }
        );
        prop_assert_eq!(kind_err.code(), "kind_not_allowed");
    }

    /// Composing `NumericRegistry` validation with `HostUseEnforcer`: invalid numeric
    /// keys do not consume host-local budget, and exhausting the host budget blocks
    /// further valid keys.
    #[test]
    fn prop_enforcer_gated_numeric_admission(
        budget in 1u64..=10u64,
        inputs in prop::collection::vec((any::<bool>(), any::<i64>()), 1..=24),
    ) {
        let grant = CapabilityGrant::new("g-num-write", "numeric.registry.write", "node-1");
        let mut enforcer = HostUseEnforcer::new(&grant, LocalUsePolicy::limited(budget));
        let registry = NumericRegistry::new(NumericNamespacePolicy::with_limits(
            1u8 << KIND_INTEGER,
            NumericLimits::default(),
        ));

        let mut accepted_keys = 0u64;
        for (is_int, n) in inputs {
            let value = if is_int {
                NumericValue::integer(BigInt::from_i64(n))
            } else {
                NumericValue::decimal(&BigInt::from_i64(n), &BigInt::zero())
            };

            if !enforcer.would_admit() {
                prop_assert!(enforcer.record_use().is_denied());
                continue;
            }

            if registry.admit(value).is_ok() {
                prop_assert!(is_int);
                prop_assert!(enforcer.record_use().is_admitted());
                accepted_keys = accepted_keys.saturating_add(1);
            } else {
                prop_assert!(!is_int);
            }
        }

        prop_assert_eq!(enforcer.used, accepted_keys);
        prop_assert!(accepted_keys <= budget);
        prop_assert_eq!(enforcer.remaining(), Some(budget.saturating_sub(accepted_keys)));
    }
}
