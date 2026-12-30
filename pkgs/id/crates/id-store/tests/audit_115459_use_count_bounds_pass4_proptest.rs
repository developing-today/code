//! Property-based audit suite for `id_store::use_count_bounds` (Pass 4, run 115459).
//!
//! Audited module: `pkgs/id/crates/id-store/src/use_count_bounds.rs` (`IDEA-0291`, Refs #22349)

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::use_count_bounds::{
    CapabilityGrant, HostUseEnforcer, LocalUsePolicy, UseDecision,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn limited_policy_admits_exact_budget_and_denials_never_consume_count(
        grant_id in "[a-z0-9_-]{1,16}",
        cap in "[a-z0-9._-]{1,16}",
        holder in "[a-z0-9_-]{1,16}",
        limit in 0u64..=32,
        extra_calls in 1u64..=12,
    ) {
        let grant = CapabilityGrant::new(grant_id.clone(), cap, holder);
        let policy = LocalUsePolicy::limited(limit);
        prop_assert!(policy.is_limited());
        prop_assert!(!policy.is_unlimited());

        let mut enforcer = HostUseEnforcer::new(&grant, policy);
        prop_assert_eq!(&enforcer.grant_id, &grant_id);
        prop_assert_eq!(enforcer.used, 0);
        prop_assert_eq!(enforcer.remaining(), Some(limit));
        prop_assert_eq!(enforcer.would_admit(), limit > 0);
        prop_assert_eq!(enforcer.is_exhausted(), limit == 0);

        for step in 1..=limit {
            prop_assert!(enforcer.would_admit());
            let decision = enforcer.record_use();
            prop_assert!(decision.is_admitted());
            prop_assert!(!decision.is_denied());
            prop_assert_eq!(
                decision,
                UseDecision::Admitted {
                    used: step,
                    remaining: Some(limit - step),
                }
            );
            prop_assert_eq!(enforcer.used, step);
            prop_assert_eq!(enforcer.remaining(), Some(limit - step));
        }

        prop_assert!(!enforcer.would_admit());
        prop_assert!(enforcer.is_exhausted());
        prop_assert_eq!(enforcer.remaining(), Some(0));

        for _ in 0..extra_calls {
            let decision = enforcer.record_use();
            prop_assert!(decision.is_denied());
            prop_assert!(!decision.is_admitted());
            prop_assert_eq!(decision, UseDecision::DeniedLocalLimit { limit });
            prop_assert_eq!(enforcer.used, limit);
            prop_assert_eq!(enforcer.remaining(), Some(0));
        }
    }

    #[test]
    fn unlimited_policy_saturates_at_u64_max_and_preserves_count_across_policy_change(
        start_offset in 0u64..=4,
        calls in 1u64..=8,
        tight_limit in 0u64..=100,
    ) {
        let grant = CapabilityGrant::new("g-sat", "cap.read", "actor-1");
        let policy = LocalUsePolicy::unlimited();
        prop_assert!(policy.is_unlimited());
        prop_assert!(!policy.is_limited());

        let mut enforcer = HostUseEnforcer::new(&grant, policy);
        enforcer.used = u64::MAX - start_offset;

        for idx in 1..=calls {
            prop_assert!(enforcer.would_admit());
            prop_assert!(!enforcer.is_exhausted());
            prop_assert_eq!(enforcer.remaining(), None);
            let decision = enforcer.record_use();
            let expected_used = (u64::MAX - start_offset).saturating_add(idx);
            prop_assert_eq!(
                decision,
                UseDecision::Admitted {
                    used: expected_used,
                    remaining: None,
                }
            );
        }

        let used_before = enforcer.used;
        enforcer.set_policy(LocalUsePolicy::limited(tight_limit));
        prop_assert_eq!(enforcer.used, used_before);
        prop_assert_eq!(enforcer.remaining(), Some(tight_limit.saturating_sub(used_before)));
        if used_before >= tight_limit {
            prop_assert!(enforcer.is_exhausted());
            prop_assert_eq!(
                enforcer.record_use(),
                UseDecision::DeniedLocalLimit { limit: tight_limit }
            );
        }
    }

    #[test]
    fn serde_roundtrip_preserves_grant_policy_and_enforcer_and_rejects_unknown_fields(
        grant_id in "[a-z0-9_-]{1,16}",
        cap in "[a-z0-9._-]{1,16}",
        holder in "[a-z0-9_-]{1,16}",
        max_uses in prop::option::of(0u64..=1_000),
        used in 0u64..=1_000,
    ) {
        let grant = CapabilityGrant::new(grant_id, cap, holder);
        let g_json = serde_json::to_string(&grant).unwrap();
        let g_decoded: CapabilityGrant = serde_json::from_str(&g_json).unwrap();
        prop_assert_eq!(&g_decoded, &grant);

        // CapabilityGrant deliberately carries no use-count field and denies unknown fields.
        let bad_grant = r#"{"grant_id":"g","capability":"c","holder":"h","max_uses":5}"#;
        prop_assert!(serde_json::from_str::<CapabilityGrant>(bad_grant).is_err());

        let policy = LocalUsePolicy { max_uses };
        let p_json = serde_json::to_string(&policy).unwrap();
        let p_decoded: LocalUsePolicy = serde_json::from_str(&p_json).unwrap();
        prop_assert_eq!(p_decoded, policy);

        let mut enforcer = HostUseEnforcer::new(&grant, policy);
        enforcer.used = used;
        let e_json = serde_json::to_string(&enforcer).unwrap();
        let e_decoded: HostUseEnforcer = serde_json::from_str(&e_json).unwrap();
        prop_assert_eq!(e_decoded, enforcer);
    }

    #[test]
    fn independent_hosts_enforce_same_grant_with_divergent_local_limits(
        limit_a in 0u64..=10,
        limit_b in 0u64..=10,
        attempts in 1u64..=12,
    ) {
        let grant = CapabilityGrant::new("shared-grant", "world.write", "peer-x");
        let mut host_a = HostUseEnforcer::new(&grant, LocalUsePolicy::limited(limit_a));
        let mut host_b = HostUseEnforcer::new(&grant, LocalUsePolicy::limited(limit_b));

        let mut admitted_a = 0u64;
        let mut admitted_b = 0u64;
        for _ in 0..attempts {
            if host_a.record_use().is_admitted() {
                admitted_a += 1;
            }
            if host_b.record_use().is_admitted() {
                admitted_b += 1;
            }
        }

        prop_assert_eq!(admitted_a, attempts.min(limit_a));
        prop_assert_eq!(admitted_b, attempts.min(limit_b));
        prop_assert_eq!(host_a.used, admitted_a);
        prop_assert_eq!(host_b.used, admitted_b);
    }
}
