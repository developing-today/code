//! Property-based tests for `constitution_workflow`, `platform_performance`, and `population_budget`.

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_caps::constitution::{Charter, Power};
use id_caps::constitution_workflow::{
    Appeal, AppealError, AppealStatus, AppealedDecision, PreApprovalQueue, QueueState,
};
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{SignedPlatformDeclaration, roc_world_platform_declaration};
use id_caps::platform_performance::{
    PERFORMANCE_EVIDENCE_FORMAT_VERSION, PlatformPerformanceEvidence,
    SignedPlatformPerformanceEvidence, assess_update_budget,
};
use id_caps::population_budget::{
    Charge, EventBudget, EventMeter, MAX_WINDOW_SECS, PopulationPolicy, PopulationRefusal,
    StandingPopulation,
};
use id_caps::role_config::RoleRegistry;
use proptest::prelude::*;

proptest! {
    #[test]
    fn appeal_window_and_escalation_invariants(
        decided_at in 1_000_u64..=1_000_000,
        offset in 0_u64..=10_000,
        reverse_at_first in any::<bool>(),
    ) {
        let charter = Charter::default();
        let decision = AppealedDecision {
            power: Power::ContentRules,
            decided_at_ms: decided_at,
        };
        let in_window = decided_at.saturating_add(offset.min(charter.appeal_window_ms));
        let filed = Appeal::file(&charter, decision, in_window);
        prop_assert!(filed.is_ok());
        if let Ok(mut appeal) = filed {
            prop_assert_eq!(appeal.status(), AppealStatus::Open { level: 1 });
            if reverse_at_first {
                prop_assert_eq!(appeal.decide(&charter, true), Ok(AppealStatus::Reversed));
                prop_assert_eq!(appeal.decide(&charter, false), Err(AppealError::AlreadyClosed));
            } else {
                for lvl in 1..=charter.appeal_levels {
                    let expected = if lvl >= charter.appeal_levels {
                        AppealStatus::Upheld
                    } else {
                        AppealStatus::Open { level: lvl + 1 }
                    };
                    prop_assert_eq!(appeal.decide(&charter, false), Ok(expected));
                }
                prop_assert_eq!(appeal.decide(&charter, true), Err(AppealError::AlreadyClosed));
            }
        }
        // Host/admin/invariant decisions are refused
        let host_dec = AppealedDecision {
            power: Power::RunWorld,
            decided_at_ms: decided_at,
        };
        prop_assert_eq!(Appeal::file(&charter, host_dec, decided_at), Err(AppealError::HostDecision));

        // Pre-approval queue submit/reject lifecycle
        let mut queue = PreApprovalQueue::new();
        let submitted = queue.submit(&charter, 1);
        prop_assert!(submitted.is_ok());
        if let Ok(QueueState::Queued { .. }) = submitted {
            prop_assert_eq!(queue.reject(1, "mod-a"), Ok(QueueState::Rejected));
            prop_assert!(!queue.is_published(1));
        }
    }

    #[test]
    fn signed_platform_performance_evidence_verifies_and_checks_budget(
        key_byte in 1_u8..=200,
        min_ups in 100_u64..=100_000,
        required_ups in 100_u64..=100_000,
    ) {
        let key = SigningKey::from_bytes(&[key_byte; 32]);
        let platform = roc_world_platform_declaration(
            ProviderIdentity::from_verifying_key(&key.verifying_key()),
            1,
            1_700_000_000,
        );
        let ev = PlatformPerformanceEvidence {
            format_version: PERFORMANCE_EVIDENCE_FORMAT_VERSION,
            base_declaration_digest: platform.digest(),
            guest: "bench-world".to_owned(),
            guest_version: "0.1.0".to_owned(),
            runtime: "wasmtime".to_owned(),
            runtime_version: "28.0.0".to_owned(),
            fixture: "tick-fixture".to_owned(),
            fixture_version: "1".to_owned(),
            fixture_digest: "0".repeat(64),
            entity_count: 1000,
            update_count: 5000,
            query_profile: vec!["pos".to_owned()],
            component_access: vec!["pos".to_owned()],
            host_profile: "x86_64-linux".to_owned(),
            cpu_model: "epyc".to_owned(),
            cpu_cores: 8,
            memory_bytes: 16 * 1024 * 1024 * 1024,
            os_release: "linux-6.12".to_owned(),
            minimum_updates_per_second: min_ups,
            sample_count: 10,
            measurement_window_ms: 1000,
        };
        let signed = SignedPlatformPerformanceEvidence::sign(ev.clone(), &key);
        let signed_decl = SignedPlatformDeclaration::sign(platform, &key);
        prop_assert_eq!(signed.verify_for(&signed_decl), Ok(()));
        let budget_status = assess_update_budget(&signed_decl, Some(&signed), &signed.evidence.host_profile, required_ups);
        prop_assert_eq!(budget_status.meets_budget(), min_ups >= required_ups);
    }

    #[test]
    fn population_policy_and_event_meter_enforce_caps(
        cap in 1_u32..=5,
        events in 1_u32..=5,
        window_secs in 10_u64..=MAX_WINDOW_SECS,
    ) {
        let mut registry = RoleRegistry::new("world-1");
        registry.install_starters("owner", 1_000);
        let policy = PopulationPolicy {
            population_caps: BTreeMap::from([("participant".to_owned(), cap)]),
            event_budgets: BTreeMap::from([(
                "participant".to_owned(),
                EventBudget { events, window_secs },
            )]),
        };
        prop_assert_eq!(policy.validate(&registry), Ok(()));
        prop_assert!(!policy.is_unlimited());

        let mut pop = StandingPopulation::new();
        for i in 0..cap {
            prop_assert_eq!(pop.admit(&policy, "participant", &format!("k-{i}")), Ok(()));
        }
        prop_assert_eq!(pop.count("participant"), cap as usize);
        prop_assert_eq!(
            pop.admit(&policy, "participant", "overflow-key"),
            Err(PopulationRefusal::CapReached {
                role: "participant".to_owned(),
                cap,
            })
        );

        let mut meter = EventMeter::new();
        for _ in 0..events {
            prop_assert!(matches!(meter.charge(&policy, "participant", 1_000), Charge::Charged { .. }), "condition must hold");
        }
        prop_assert!(matches!(meter.charge(&policy, "participant", 1_000), Charge::Exhausted(_)));
        // After window elapses, charging succeeds again
        prop_assert!(matches!(
            meter.charge(&policy, "participant", 1_000 + window_secs),
            Charge::Charged { .. }
        ), "condition must hold");
    }
}
