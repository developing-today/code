//! Property-based tests for `platform_operand` and `surface_host` invariants.
//!
//! Run tag: 205442z | Refs #4403, Refs #25105.

use id_caps::platform_operand::{Absence, Degraded, Fallback, RequiredAbsent};
use id_caps::surface_host::{EVENT_HOST_REFUSED, RetryOutcome, SurfaceHost};
use id_caps::work_surfaces::WorkSurfaces;
use proptest::prelude::*;

proptest! {
    #[test]
    fn required_absent_display_names_platform_and_components(
        platform in "[a-z][a-z0-9_-]{1,16}",
        comp_a in "[a-z][a-z0-9_.-]{1,16}",
        comp_b in "[a-z][a-z0-9_.-]{1,16}",
        missing_cap in "[a-z][a-z0-9_.]{1,16}",
    ) {
        let err = RequiredAbsent {
            platform: platform.clone(),
            missing: vec![
                Degraded {
                    component: comp_a.clone(),
                    why: Absence::MissingComponent,
                },
                Degraded {
                    component: comp_b.clone(),
                    why: Absence::MissingCapabilities(vec![missing_cap]),
                },
            ],
        };
        let rendered = err.to_string();
        prop_assert!(rendered.contains(&platform));
        prop_assert!(rendered.contains(&comp_a));
        prop_assert!(rendered.contains(&comp_b));
        prop_assert_ne!(Fallback::Unspecialized, Fallback::Refuse);
    }

    #[test]
    fn retry_outcome_predicates_are_mutually_consistent(
        edited in any::<bool>(),
        revision in any::<u64>(),
        rejections in any::<u32>(),
    ) {
        let outcome = if edited {
            RetryOutcome::Edited { revision, rejections }
        } else {
            RetryOutcome::Abandoned { rejections }
        };
        prop_assert_eq!(outcome.is_edited(), edited);
        prop_assert_eq!(outcome.is_abandoned(), !edited);
        prop_assert_eq!(outcome.revision(), if edited { Some(revision) } else { None });
        prop_assert_eq!(outcome.rejections(), rejections);
        prop_assert_eq!(outcome.had_conflicts(), rejections > 0);
        prop_assert!(!EVENT_HOST_REFUSED.is_empty());
    }

    #[test]
    fn surface_host_serializes_and_round_trips_work_surfaces(
        world_name in "[a-z][a-z0-9_-]{1,16}",
    ) {
        let surfaces = WorkSurfaces::new(world_name.clone());
        let host = SurfaceHost::new(surfaces);
        prop_assert!(host.serializes());
        let observed_world = host.read(|s| s.world().to_owned());
        prop_assert_eq!(observed_world, world_name.clone());
        let recovered = host.into_surfaces();
        prop_assert_eq!(recovered.world(), world_name.as_str());
    }
}
