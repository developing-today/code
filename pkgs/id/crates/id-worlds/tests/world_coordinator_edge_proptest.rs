//! Property-based edge-case tests for `id_worlds::world::coordinator`
//! handoff lifecycle transitions, idempotent receipt observation, cancellation,
//! stuck-threshold detection, and journal recovery.

use id_worlds::world::{
    Coordinator, ExportReceipt, HandoffStage, ImportReceipt, STUCK_THRESHOLD_MS,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn full_handoff_lifecycle_idempotent_receipts_and_journal_recovery(
        entity_ref in "entity-[a-z0-9]{1,10}",
        handoff_id in "h-[a-z0-9]{1,10}",
        region_map_epoch in 1u64..1_000u64,
        owner_epoch in 1u64..10_000u64,
        t0 in 100u64..100_000u64,
        dt1 in 1u64..5_000u64,
        dt2 in 1u64..5_000u64,
    ) {
        let mut coord = Coordinator::new(region_map_epoch);
        prop_assert_eq!(coord.region_map_epoch(), region_map_epoch);
        prop_assert!(coord.register_owner(&entity_ref, "region-a", owner_epoch).is_ok());

        let initial_owner = coord.owner_of(&entity_ref);
        prop_assert!(initial_owner.is_some());

        prop_assert!(coord
            .start_handoff(
                &handoff_id,
                &entity_ref,
                "region-b",
                "mod-hash-1",
                "entity-payload/v1",
                t0,
            )
            .is_ok());
        prop_assert!(coord.in_transit_status(&entity_ref, t0).is_none());

        if let Some(active) = coord.active_handoff(&entity_ref) {
            prop_assert_eq!(active.stage, HandoffStage::Started);
            prop_assert!(active.is_at_source());
            prop_assert!(active.can_cancel());
        }

        let export = ExportReceipt {
            handoff_id: handoff_id.clone(),
            entity_ref: entity_ref.clone(),
            source_region: "region-a".to_owned(),
            target_region: "region-b".to_owned(),
            destination_jurisdiction: None,
            prior_owner_epoch: owner_epoch,
            program_module_hash: "mod-hash-1".to_owned(),
            payload_schema: "entity-payload/v1".to_owned(),
            payload_digest: "digest-abc".to_owned(),
        };
        let t1 = t0.saturating_add(dt1);
        let obs_exp_1 = coord.observe_export(&export, t1);
        prop_assert!(obs_exp_1.is_ok());
        if let Ok(out) = obs_exp_1 {
            prop_assert!(out.is_appended());
        }
        // Duplicate export receipt is idempotent
        let obs_exp_2 = coord.observe_export(&export, t1.saturating_add(1));
        prop_assert!(obs_exp_2.is_ok());
        if let Ok(out) = obs_exp_2 {
            prop_assert!(!out.is_appended());
        }

        // Entity is now in transit and cannot be cancelled
        prop_assert!(coord.in_transit_status(&entity_ref, t1).is_some());
        if let Some(active) = coord.active_handoff(&entity_ref) {
            prop_assert_eq!(active.stage, HandoffStage::ExportObserved);
            prop_assert!(!active.is_at_source());
            prop_assert!(!active.can_cancel());
            prop_assert!(!active.is_stuck(t1));
            prop_assert!(!active.is_stuck(t1.saturating_add(STUCK_THRESHOLD_MS)));
            prop_assert!(active.is_stuck(t1.saturating_add(STUCK_THRESHOLD_MS).saturating_add(1)));
        }

        let import = ImportReceipt {
            handoff_id: handoff_id.clone(),
            entity_ref: entity_ref.clone(),
            source_region: "region-a".to_owned(),
            target_region: "region-b".to_owned(),
            destination_jurisdiction: None,
            prior_owner_epoch: owner_epoch,
            new_owner_epoch: owner_epoch + 1,
            program_module_hash: "mod-hash-1".to_owned(),
            payload_schema: "entity-payload/v1".to_owned(),
            payload_digest: "digest-abc".to_owned(),
        };
        let t2 = t1.saturating_add(dt2);
        let obs_imp_1 = coord.observe_import(&import, t2);
        prop_assert!(obs_imp_1.is_ok());
        if let Ok(out) = obs_imp_1 {
            prop_assert!(out.is_appended());
        }
        let obs_imp_2 = coord.observe_import(&import, t2.saturating_add(1));
        prop_assert!(obs_imp_2.is_ok());
        if let Ok(out) = obs_imp_2 {
            prop_assert!(!out.is_appended());
        }

        let completed = coord.complete(&handoff_id);
        prop_assert!(completed.is_ok());
        prop_assert!(coord.active_handoff(&entity_ref).is_none());
        prop_assert!(coord.in_transit_status(&entity_ref, t2).is_none());
        if let Some(new_owner) = coord.owner_of(&entity_ref) {
            prop_assert_eq!(new_owner.region.as_str(), "region-b");
            prop_assert_eq!(new_owner.owner_epoch, owner_epoch + 1);
        }

        // Replaying the coordinator journal from initial owners recovers the exact final state
        if let Some(init) = initial_owner {
            let recovered = Coordinator::recover(
                coord.journal().to_vec(),
                region_map_epoch,
                vec![(entity_ref.clone(), init)],
            );
            prop_assert!(recovered.is_ok());
            if let Ok(rec) = recovered {
                prop_assert_eq!(rec.owner_of(&entity_ref), coord.owner_of(&entity_ref));
                prop_assert!(rec.active_handoff(&entity_ref).is_none());
            }
        }
    }

    #[test]
    fn cancel_rules_respect_source_export_fence(
        entity_ref in "entity-[a-z0-9]{1,10}",
        handoff_id in "h-[a-z0-9]{1,10}",
        region_map_epoch in 1u64..1_000u64,
        owner_epoch in 1u64..10_000u64,
        requested_at in 100u64..100_000u64,
    ) {
        let mut coord = Coordinator::new(region_map_epoch);
        prop_assert!(coord.register_owner(&entity_ref, "region-a", owner_epoch).is_ok());
        prop_assert!(coord
            .start_handoff(
                &handoff_id,
                &entity_ref,
                "region-b",
                "mod-hash-1",
                "entity-payload/v1",
                requested_at,
            )
            .is_ok());

        // Refuses cancellation when source export already exists
        prop_assert!(coord.cancel(&handoff_id, "too-late", true).is_err());
        prop_assert!(coord.active_handoff(&entity_ref).is_some());

        // Succeeds before source export exists and restores source ownership
        prop_assert!(coord.cancel(&handoff_id, "operator-abort", false).is_ok());
        prop_assert!(coord.active_handoff(&entity_ref).is_none());
        if let Some(owner) = coord.owner_of(&entity_ref) {
            prop_assert_eq!(owner.region.as_str(), "region-a");
            prop_assert_eq!(owner.owner_epoch, owner_epoch);
        }
    }

    #[test]
    fn same_region_handoff_and_unknown_entity_are_refused(
        entity_ref in "entity-[a-z0-9]{1,10}",
        unknown_ref in "unknown-[a-z0-9]{1,10}",
        handoff_id in "h-[a-z0-9]{1,10}",
        region_map_epoch in 1u64..1_000u64,
        owner_epoch in 1u64..10_000u64,
        requested_at in 0u64..100_000u64,
    ) {
        let mut coord = Coordinator::new(region_map_epoch);
        prop_assert!(coord.register_owner(&entity_ref, "region-a", owner_epoch).is_ok());
        let journal_before = coord.journal().len();

        prop_assert!(coord
            .start_handoff(
                &handoff_id,
                &entity_ref,
                "region-a",
                "mod-hash-1",
                "entity-payload/v1",
                requested_at,
            )
            .is_err());
        prop_assert!(coord
            .start_handoff(
                &handoff_id,
                &unknown_ref,
                "region-b",
                "mod-hash-1",
                "entity-payload/v1",
                requested_at,
            )
            .is_err());
        prop_assert_eq!(coord.journal().len(), journal_before);
    }
}
