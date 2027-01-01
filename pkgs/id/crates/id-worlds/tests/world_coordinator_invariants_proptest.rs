//! Property-based invariant tests for the coordinator re-exported at
//! [`id_worlds::world`] (the `coordinator` submodule itself is private).
//!
//! Covers [`Coordinator`] initial state, `register_owner` tracking,
//! `start_handoff` / `cancel` round-trip lifecycle, duplicate-entity
//! handoff refusal, and [`STUCK_THRESHOLD_MS`] positivity.

use id_worlds::world::{Coordinator, CoordinatorError, STUCK_THRESHOLD_MS};
use proptest::prelude::*;

proptest! {
    #[test]
    fn coordinator_new_preserves_epoch_and_starts_empty(
        epoch in any::<u64>(),
        entity in "[a-zA-Z0-9_-]{1,24}",
        now_ms in any::<u64>(),
    ) {
        let coord = Coordinator::new(epoch);
        prop_assert_eq!(coord.region_map_epoch(), epoch);
        prop_assert_eq!(coord.world_jurisdiction(), None);
        prop_assert!(coord.journal().is_empty());
        prop_assert!(coord.tracked_entities().is_empty());
        prop_assert!(coord.owner_of(&entity).is_none());
        prop_assert!(coord.active_handoff(&entity).is_none());
        prop_assert!(coord.in_transit_status(&entity, now_ms).is_none());
        prop_assert!(STUCK_THRESHOLD_MS > 0);
    }

    #[test]
    fn register_owner_persists_region_and_epoch(
        map_epoch in any::<u64>(),
        owner_epoch in any::<u64>(),
        entity in "[a-zA-Z0-9_-]{1,20}",
        region in "[a-z0-9-]{2,12}",
    ) {
        let mut coord = Coordinator::new(map_epoch);
        let res = coord.register_owner(&entity, &region, owner_epoch);
        prop_assert!(res.is_ok());
        let owner = coord.owner_of(&entity);
        prop_assert!(owner.is_some());
        if let Some(owner) = owner {
            prop_assert_eq!(owner.region, region);
            prop_assert_eq!(owner.owner_epoch, owner_epoch);
        }
        prop_assert!(coord.tracked_entities().contains(&entity));
    }

    #[test]
    fn start_handoff_blocks_re_registration_until_canceled(
        map_epoch in any::<u64>(),
        owner_epoch in any::<u64>(),
        entity in "[a-zA-Z0-9_-]{1,16}",
        source in "[a-z]{2,8}",
        target in "[a-z]{2,8}",
        handoff_id in "[a-z0-9]{4,16}",
        requested_at in any::<u64>(),
    ) {
        prop_assume!(source != target);
        let mut coord = Coordinator::new(map_epoch);
        prop_assert!(coord.register_owner(&entity, &source, owner_epoch).is_ok());
        let started = coord.start_handoff(
            &handoff_id,
            &entity,
            &target,
            "sha256:0000",
            "schema-v1",
            requested_at,
        );
        prop_assert!(started.is_ok());
        prop_assert!(coord.active_handoff(&entity).is_some());

        let rereg = coord.register_owner(&entity, &target, owner_epoch.wrapping_add(1));
        prop_assert!(matches!(rereg, Err(CoordinatorError::InvalidTransition(_))));

        if let Some(active) = coord.active_handoff(&entity) {
            prop_assert!(active.can_cancel());
            prop_assert_eq!(active.age_ms(requested_at), 0);
            prop_assert!(!active.is_stuck(requested_at));
        }

        let canceled = coord.cancel(&handoff_id, "cancelled-by-test", false);
        prop_assert!(canceled.is_ok());
        prop_assert!(coord.active_handoff(&entity).is_none());
        prop_assert!(coord.register_owner(&entity, &target, owner_epoch.wrapping_add(1)).is_ok());
    }
}
