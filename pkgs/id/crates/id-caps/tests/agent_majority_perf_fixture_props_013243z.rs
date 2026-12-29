//! Property-based tests for `agent_majority` and `platform_performance_fixture` invariants.
//!
//! Telemetry:
//! - Active Model: Gemini (generic runtime name)
//! - Run Timestamp: 2026-12-28T01:32:43Z / 2026-12-27T19:32:43-06:00
//! - Seed: Gemini|2026-12-28T01:32:43Z|2026-12-27T19:32:43-06:00
//! - Refs #4403, Refs #25105

use id_caps::agent_majority::{
    DEFAULT_SUMMARY_CADENCE_SECS, ReviewProminence, VISITOR_ROLE, VisitorDefaults, WorldProfile,
};
use id_caps::platform_performance_fixture::{EcsWorkloadFixture, PerformanceFixtureError};
use proptest::prelude::*;

proptest! {
    #[test]
    fn agent_majority_world_profile_serde_round_trip_and_starter_defaults(
        agent_maj in any::<bool>(),
        presence_emphasis in any::<bool>(),
        cadence in 1u64..=86_400u64,
        prominence_idx in 0u8..=2u8,
        role_suffix in "[a-z0-9_-]{1,12}",
    ) {
        let ordinary = WorldProfile::ordinary();
        prop_assert!(!ordinary.agent_majority);
        prop_assert_eq!(ordinary.visitor_role, VISITOR_ROLE);
        prop_assert_eq!(ordinary.visitor_defaults.summary_cadence_secs, DEFAULT_SUMMARY_CADENCE_SECS);

        let starter = WorldProfile::agent_majority();
        prop_assert!(starter.agent_majority);
        prop_assert!(starter.visitor_defaults.presence_emphasis);
        prop_assert_eq!(starter.visitor_defaults.review_prominence, ReviewProminence::Prominent);

        let prominence = match prominence_idx {
            0 => ReviewProminence::Collapsed,
            1 => ReviewProminence::Normal,
            _ => ReviewProminence::Prominent,
        };
        let profile = WorldProfile {
            agent_majority: agent_maj,
            visitor_role: format!("role-{role_suffix}"),
            visitor_defaults: VisitorDefaults {
                presence_emphasis,
                summary_cadence_secs: cadence,
                review_prominence: prominence,
            },
            ..WorldProfile::ordinary()
        };
        let encoded = serde_json::to_string(&profile)
            .map_err(|e| TestCaseError::fail(format!("WorldProfile serialize failed: {e}")))?;
        let decoded: WorldProfile = serde_json::from_str(&encoded)
            .map_err(|e| TestCaseError::fail(format!("WorldProfile deserialize failed: {e}")))?;
        prop_assert_eq!(decoded, profile);
    }

    #[test]
    fn platform_performance_fixture_determinism_zero_work_and_overflow_guards(
        entities in 1u64..=64u64,
        updates in 1u64..=16u64,
    ) {
        prop_assert_eq!(EcsWorkloadFixture::new(0, updates), Err(PerformanceFixtureError::ZeroWork));
        prop_assert_eq!(EcsWorkloadFixture::new(entities, 0), Err(PerformanceFixtureError::ZeroWork));
        prop_assert_eq!(
            EcsWorkloadFixture::new(u64::MAX, 2),
            Err(PerformanceFixtureError::WorkCountOverflow)
        );

        let fixture = EcsWorkloadFixture::new(entities, updates)
            .map_err(|e| TestCaseError::fail(format!("EcsWorkloadFixture::new failed: {e:?}")))?;
        prop_assert_eq!(fixture.entity_count(), entities);
        prop_assert_eq!(fixture.updates_per_batch(), updates);
        prop_assert_eq!(fixture.update_operations_per_batch(), entities * updates);

        let d1 = fixture.digest();
        let d2 = fixture.digest();
        prop_assert_eq!(&d1, &d2);
        prop_assert_eq!(d1.len(), 64);

        let c1 = fixture
            .run_batch()
            .map_err(|e| TestCaseError::fail(format!("run_batch 1 failed: {e:?}")))?;
        let c2 = fixture
            .run_batch()
            .map_err(|e| TestCaseError::fail(format!("run_batch 2 failed: {e:?}")))?;
        prop_assert_eq!(c1, c2);
    }
}
