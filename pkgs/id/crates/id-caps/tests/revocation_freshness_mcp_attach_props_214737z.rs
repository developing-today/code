//! Property-based tests for `revocation_freshness` and `mcp_attach` invariants.
//!
//! Telemetry:
//! - Active Model: Gemini (generic runtime name)
//! - Run Timestamp: 2026-12-27T21:47:37Z / 2026-12-27T15:47:37-06:00
//! - Seed: Gemini|2026-12-27T21:47:37Z|2026-12-27T15:47:37-06:00
//! - Refs #4403, Refs #25105

use id_caps::mcp_attach::{
    AttachOrigin, McpAttachRegistry, McpDetachRefusal, McpPublicationResolver, McpResolution,
    RemovabilityPolicy,
};
use id_caps::revocation_freshness::{
    FreshnessContract, FreshnessDecision, FreshnessRefusal, NamespaceContracts, PolicyPosition,
};
use id_core::freshness::{Frontier, InputFrontier, InputId};
use proptest::prelude::*;

struct PrefixResolver;

impl McpPublicationResolver for PrefixResolver {
    fn resolve(&self, target: &str) -> McpResolution {
        if let Some(rest) = target.strip_prefix("mcp:") {
            McpResolution::Mcp {
                endpoint: format!("ep-{rest}"),
            }
        } else if target.starts_with("plain:") {
            McpResolution::NotMcp
        } else {
            McpResolution::Unresolved {
                reason: "unresolved target".to_owned(),
            }
        }
    }
}

fn origin_strategy() -> impl Strategy<Value = AttachOrigin> {
    prop_oneof![
        Just(AttachOrigin::Config),
        Just(AttachOrigin::Flag),
        Just(AttachOrigin::AdminRuntime),
    ]
}

proptest! {
    #[test]
    fn freshness_max_age_boundary_is_exact(
        confirmed_at in 0u64..=10_000_000u64,
        max_age in 0u64..=86_400u64,
        delta in 0u64..=172_800u64,
        checkpoint in 0u64..=10_000u64,
    ) {
        let mut contracts = NamespaceContracts::new();
        contracts.declare("ns-age", FreshnessContract::max_age(max_age));

        let frontier = Frontier::from_inputs(vec![(
            InputId::new("revocations"),
            InputFrontier::relation(checkpoint),
        )]);
        let pos = PolicyPosition::confirmed(frontier, confirmed_at);
        let now = confirmed_at.saturating_add(delta);
        let dec = contracts.decide("ns-age", &pos, now);

        if delta <= max_age {
            prop_assert!(dec.is_served());
            let Some(read) = dec.position() else {
                return Err(TestCaseError::fail("served decision must carry ReadPosition"));
            };
            prop_assert_eq!(read.age_secs, Some(delta));
            prop_assert_eq!(read.contract, "max-age");
        } else {
            prop_assert!(dec.is_refused());
            prop_assert_eq!(
                dec.refusal(),
                Some(&FreshnessRefusal::Stale {
                    age_secs: delta,
                    max_age_secs: max_age,
                })
            );
        }
    }

    #[test]
    fn freshness_at_least_and_stricter_of_monotonicity(
        req_a in 0u64..=1_000u64,
        req_b in 0u64..=1_000u64,
        actual in 0u64..=1_200u64,
        age_a in 1u64..=3_600u64,
        age_b in 1u64..=3_600u64,
    ) {
        let f_a = Frontier::from_inputs(vec![(InputId::new("rev"), InputFrontier::relation(req_a))]);
        let f_b = Frontier::from_inputs(vec![(InputId::new("rev"), InputFrontier::relation(req_b))]);
        let c_a = FreshnessContract::at_least(f_a).with_max_age(age_a);
        let c_b = FreshnessContract::at_least(f_b).with_max_age(age_b);

        let stricter_ab = c_a
            .stricter_of(&c_b)
            .map_err(|e| TestCaseError::fail(format!("stricter_of ab failed: {e}")))?;
        let stricter_ba = c_b
            .stricter_of(&c_a)
            .map_err(|e| TestCaseError::fail(format!("stricter_of ba failed: {e}")))?;
        prop_assert_eq!(stricter_ab.max_age_secs(), Some(age_a.min(age_b)));
        prop_assert_eq!(stricter_ab.clone(), stricter_ba);
        prop_assert!(stricter_ab.is_fail_closed());

        let mut contracts = NamespaceContracts::new();
        contracts.declare("strict", stricter_ab);
        let pos = PolicyPosition::confirmed(
            Frontier::from_inputs(vec![(InputId::new("rev"), InputFrontier::relation(actual))]),
            1_000,
        );
        let dec = contracts.decide("strict", &pos, 1_000);
        if actual >= req_a.max(req_b) {
            prop_assert!(dec.is_served());
        } else {
            prop_assert!(dec.is_refused());
        }
    }

    #[test]
    fn mcp_attach_classifies_targets_and_enforces_removability(
        slugs in proptest::collection::btree_set("[a-z0-9]{1,10}", 1..=5),
        origin in origin_strategy(),
        allow_remove in any::<bool>(),
    ) {
        let policy = RemovabilityPolicy::default().with(origin, allow_remove);
        let mut reg = McpAttachRegistry::new(policy);
        prop_assert_eq!(reg.removable(origin), allow_remove);

        let mut targets: Vec<String> = slugs.iter().map(|s| format!("mcp:{s}")).collect();
        targets.push("plain:ignored".to_owned());
        targets.push("unknown-entry".to_owned());
        targets.push("   ".to_owned());

        let report = reg.attach(targets.iter().map(String::as_str), origin, &PrefixResolver);
        prop_assert_eq!(report.staged.len(), slugs.len());
        prop_assert_eq!(report.not_mcp, vec!["plain:ignored".to_owned()]);
        prop_assert_eq!(report.unresolved.len(), 1);
        prop_assert_eq!(report.invalid, vec!["   ".to_owned()]);
        prop_assert!(reg.has_staged());

        let snap1 = reg.begin_tick();
        prop_assert!(snap1.list_changed);
        prop_assert_eq!(snap1.entries.len(), slugs.len());
        let snap2 = reg.begin_tick();
        prop_assert!(!snap2.list_changed);

        if let Some(first_slug) = slugs.iter().next() {
            let key = format!("mcp:{first_slug}");
            let detach_res = reg.detach(&key);
            if allow_remove {
                prop_assert!(detach_res.is_ok());
                let snap3 = reg.begin_tick();
                prop_assert!(snap3.list_changed);
                prop_assert!(snap3.get(&key).is_none());
            } else {
                prop_assert_eq!(
                    detach_res,
                    Err(McpDetachRefusal::NotRemovable { origin })
                );
            }
        }
    }

    #[test]
    fn freshness_gate_composes_with_mcp_attach_tick(
        age in 0u64..=120u64,
        limit in 0u64..=60u64,
        name in "[a-z0-9]{2,10}",
    ) {
        let mut contracts = NamespaceContracts::new();
        contracts.declare("mcp-world", FreshnessContract::max_age(limit));
        let pos = PolicyPosition::confirmed(
            Frontier::from_inputs(vec![(InputId::new("rev"), InputFrontier::relation(1))]),
            1_000,
        );
        let dec = contracts.decide("mcp-world", &pos, 1_000u64.saturating_add(age));

        let mut reg = McpAttachRegistry::new(RemovabilityPolicy::default());
        let target = format!("mcp:{name}");
        if matches!(dec, FreshnessDecision::Serve(_)) {
            reg.attach([target.as_str()], AttachOrigin::AdminRuntime, &PrefixResolver);
        }
        let snap = reg.begin_tick();
        prop_assert_eq!(snap.get(&target).is_some(), age <= limit);
    }
}
