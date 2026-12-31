//! Property-based tests for `id_caps::platform_performance_fixture` and `id_caps::governance`.
//!
//! Run `053933z` (`Refs #4403`, `Refs #25105`).

use id_caps::governance::GovernanceScopes;
use id_caps::platform_performance_fixture::{EcsWorkloadFixture, PerformanceFixtureError};
use proptest::prelude::*;

proptest! {
    #[test]
    fn ecs_workload_fixture_validation_digest_and_determinism(
        entities in 1u64..=64,
        updates in 1u64..=32,
    ) {
        prop_assert_eq!(EcsWorkloadFixture::new(0, updates), Err(PerformanceFixtureError::ZeroWork));
        prop_assert_eq!(EcsWorkloadFixture::new(entities, 0), Err(PerformanceFixtureError::ZeroWork));
        prop_assert_eq!(
            EcsWorkloadFixture::new(u64::MAX, 2),
            Err(PerformanceFixtureError::WorkCountOverflow)
        );

        let fixture = match EcsWorkloadFixture::new(entities, updates) {
            Ok(f) => f,
            Err(e) => {
                prop_assert!(false, "valid fixture failed: {:?}", e);
                return Ok(());
            }
        };
        prop_assert_eq!(fixture.entity_count(), entities);
        prop_assert_eq!(fixture.updates_per_batch(), updates);
        prop_assert_eq!(fixture.update_operations_per_batch(), entities * updates);

        let d1 = fixture.digest();
        let d2 = fixture.digest();
        prop_assert_eq!(&d1, &d2);
        prop_assert_eq!(d1.len(), 64);

        let c1 = fixture.run_batch();
        let c2 = fixture.run_batch();
        prop_assert!(c1.is_ok());
        prop_assert_eq!(c1, c2);
    }

    #[test]
    fn governance_scopes_bitmask_algebra_and_attenuation(
        raw_a in any::<u16>(),
        raw_b in any::<u16>(),
    ) {
        let all_bits = GovernanceScopes::all_recognized().bits();
        if raw_a & !all_bits != 0 {
            prop_assert_eq!(GovernanceScopes::from_bits(raw_a), None);
        } else {
            let Some(sa) = GovernanceScopes::from_bits(raw_a) else {
                prop_assert!(false, "valid bits must decode");
                return Ok(());
            };
            prop_assert_eq!(sa.bits(), raw_a);
            prop_assert_eq!(sa.implied(), sa);
            prop_assert!(sa.contains(sa));
            prop_assert!(sa.contains(GovernanceScopes::EMPTY));
            prop_assert_eq!(sa.is_successor(), sa.contains(GovernanceScopes::SUCCEED));

            let Some(sb) = GovernanceScopes::from_bits(raw_b & all_bits) else {
                prop_assert!(false, "masked bits must decode");
                return Ok(());
            };
            prop_assert_eq!(sa.union(sb), sb.union(sa));
            prop_assert_eq!(sa.intersect(sb), sb.intersect(sa));
            prop_assert!(sa.union(sb).contains(sa));
            prop_assert!(sa.contains(sa.intersect(sb)));

            // Attenuation requires DELEGATE and subset; never manufactures SUCCEED.
            let att = sa.attenuate(sb);
            let expected_ok = sa.contains(GovernanceScopes::DELEGATE) && sa.contains(sb);
            prop_assert_eq!(att.is_some(), expected_ok);
            if let Some(delegated) = att {
                prop_assert_eq!(delegated, sb);
                if !sa.contains(GovernanceScopes::SUCCEED) {
                    prop_assert!(!delegated.contains(GovernanceScopes::SUCCEED));
                }
            }
        }
    }

    #[test]
    fn governance_scopes_roles_and_wire_names(
        unknown in "[a-z]{10,16}",
    ) {
        prop_assert_eq!(GovernanceScopes::from_role("moderator"), Some(GovernanceScopes::MODERATION));
        prop_assert_eq!(GovernanceScopes::from_role(&unknown), None);

        let all = GovernanceScopes::from_names([
            "flag",
            "hide",
            "close_report",
            "decide_appeal",
            "revoke",
            "admit",
            "expel",
            "succeed",
            "delegate",
        ]);
        prop_assert_eq!(all, Some(GovernanceScopes::all_recognized()));
        prop_assert_eq!(GovernanceScopes::from_names([unknown.as_str()]), None);
    }
}
