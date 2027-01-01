//! Property-based and boundary audit tests for `id_worlds::world::coordinator`.
//!
//! Exercises federation handoff state-machine invariants:
//! - Jurisdiction-bound coordinator creation (`new_for_world`), owner registration,
//!   and destination-jurisdiction gating
//! - Multi-hop handoff lifecycle (`start_handoff_in_jurisdiction` ->
//!   `mark_export_dispatched` -> `observe_export` -> `observe_import` -> `complete`)
//!   and deterministic `recover_for_world` journal replay
//! - Cancellation dispatch fence (`ExportAlreadyCommitted`) and permanent
//!   `handoff_id` non-reuse
//! - `reconcile` receipt-correlation matrix (never completing from destination alone)
//! - `STUCK_THRESHOLD_MS` and `in_transit_status` stage boundaries.

use std::path::Path;

use id_worlds::host::{HostFile, WorldRecord};
use id_worlds::world::{
    Coordinator, CoordinatorError, EntityOwner, ExportReceipt, HandoffStage, ImportReceipt,
    OwnerAssignment, ReconcileOutcome, STUCK_THRESHOLD_MS, TransitStage,
};
use proptest::prelude::*;

fn world_with_jurisdiction(jurisdiction: &str) -> Option<WorldRecord> {
    let mut host = HostFile::empty(Path::new("/srv/id-worlds"));
    host.worlds
        .insert("arena".to_owned(), WorldRecord::default());
    host.bind_jurisdiction("arena", jurisdiction).ok()?;
    host.worlds.remove("arena")
}

fn jurisdiction_strategy() -> impl Strategy<Value = String> {
    "[a-z]{2}-[a-z]{3,6}-[0-9]"
}

fn region_strategy() -> impl Strategy<Value = String> {
    "[a-z]{2}-[a-z]{3,6}"
}

fn entity_strategy() -> impl Strategy<Value = String> {
    "entity-[a-z0-9]{1,8}"
}

fn make_export_receipt(
    handoff_id: &str,
    entity_ref: &str,
    source_region: &str,
    target_region: &str,
    destination_jurisdiction: Option<&str>,
    prior_owner_epoch: u64,
) -> ExportReceipt {
    ExportReceipt {
        handoff_id: handoff_id.to_owned(),
        entity_ref: entity_ref.to_owned(),
        source_region: source_region.to_owned(),
        target_region: target_region.to_owned(),
        destination_jurisdiction: destination_jurisdiction.map(str::to_owned),
        prior_owner_epoch,
        program_module_hash: "blake3:mod-v1".to_owned(),
        payload_schema: "schema/v1".to_owned(),
        payload_digest: "blake3:payload-v1".to_owned(),
    }
}

fn make_import_receipt(
    handoff_id: &str,
    entity_ref: &str,
    source_region: &str,
    target_region: &str,
    destination_jurisdiction: Option<&str>,
    prior_owner_epoch: u64,
) -> ImportReceipt {
    ImportReceipt {
        handoff_id: handoff_id.to_owned(),
        entity_ref: entity_ref.to_owned(),
        source_region: source_region.to_owned(),
        target_region: target_region.to_owned(),
        destination_jurisdiction: destination_jurisdiction.map(str::to_owned),
        prior_owner_epoch,
        new_owner_epoch: prior_owner_epoch + 1,
        program_module_hash: "blake3:mod-v1".to_owned(),
        payload_schema: "schema/v1".to_owned(),
        payload_digest: "blake3:payload-v1".to_owned(),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn jurisdiction_bound_coordinator_enforces_catalog_and_destination_isolation(
        j1 in jurisdiction_strategy(),
        j2 in jurisdiction_strategy(),
        entity in entity_strategy(),
        base_epoch in 1_u64..1_000,
    ) {
        prop_assume!(j1 != j2);

        // Unassigned WorldRecord is refused.
        let unassigned = WorldRecord::default();
        prop_assert!(matches!(
            Coordinator::new_for_world(&unassigned, &j1, base_epoch),
            Err(CoordinatorError::WorldJurisdictionUnassigned)
        ));

        let world_opt = world_with_jurisdiction(&j1);
        prop_assert!(world_opt.is_some());
        if let Some(world) = world_opt {
            // Foreign coordinator jurisdiction is refused.
            prop_assert!(matches!(
                Coordinator::new_for_world(&world, &j2, base_epoch),
                Err(CoordinatorError::PartitionMismatch)
            ));

            let coord_res = Coordinator::new_for_world(&world, &j1, base_epoch);
            prop_assert!(coord_res.is_ok());
            if let Ok(mut coord) = coord_res {
                prop_assert_eq!(coord.world_jurisdiction(), Some(j1.as_str()));
                prop_assert_eq!(coord.region_map_epoch(), base_epoch);

                // Foreign owner jurisdiction is refused.
                prop_assert!(matches!(
                    coord.register_owner_in_jurisdiction(&entity, "us-west", 1, Some(&j2)),
                    Err(CoordinatorError::PartitionMismatch)
                ));

                // Matching owner jurisdiction succeeds.
                prop_assert!(
                    coord
                        .register_owner_in_jurisdiction(&entity, "us-west", 1, Some(&j1))
                        .is_ok()
                );

                // Foreign or missing destination jurisdiction is refused on handoff start.
                prop_assert!(matches!(
                    coord.start_handoff_in_jurisdiction(
                        "h-foreign",
                        &entity,
                        "us-east",
                        Some(&j2),
                        "blake3:mod-v1",
                        "schema/v1",
                        10_000,
                    ),
                    Err(CoordinatorError::PartitionMismatch)
                ));
                prop_assert!(matches!(
                    coord.start_handoff_in_jurisdiction(
                        "h-none",
                        &entity,
                        "us-east",
                        None,
                        "blake3:mod-v1",
                        "schema/v1",
                        10_000,
                    ),
                    Err(CoordinatorError::WorldJurisdictionUnassigned)
                ));
                // Same-region handoff is refused even with valid jurisdiction.
                prop_assert!(matches!(
                    coord.start_handoff_in_jurisdiction(
                        "h-same",
                        &entity,
                        "us-west",
                        Some(&j1),
                        "blake3:mod-v1",
                        "schema/v1",
                        10_000,
                    ),
                    Err(CoordinatorError::SameRegion)
                ));
            }
        }
    }

    #[test]
    fn multi_hop_bound_handoff_and_deterministic_recover_for_world(
        jurisdiction in jurisdiction_strategy(),
        entity in entity_strategy(),
        base_map_epoch in 1_u64..10_000,
        init_owner_epoch in 1_u64..10_000,
        hops in 1_usize..=4,
    ) {
        let regions = ["us-west", "us-east", "eu-west", "ap-east", "sa-east"];
        let world_opt = world_with_jurisdiction(&jurisdiction);
        prop_assert!(world_opt.is_some());
        if let Some(world) = world_opt {
            let coord_res = Coordinator::new_for_world(&world, &jurisdiction, base_map_epoch);
            prop_assert!(coord_res.is_ok());
            if let Ok(mut coord) = coord_res {
                prop_assert!(
                    coord
                        .register_owner_in_jurisdiction(
                            &entity,
                            regions[0],
                            init_owner_epoch,
                            Some(&jurisdiction),
                        )
                        .is_ok()
                );

                for hop in 0..hops {
                    let src = regions[hop];
                    let dst = regions[hop + 1];
                    let hid = format!("hop-{hop}");
                    let prior_epoch = init_owner_epoch + u64::try_from(hop).unwrap_or(0);
                    let t0 = 1_000 + u64::try_from(hop).unwrap_or(0) * 10_000;

                    prop_assert!(
                        coord
                            .start_handoff_in_jurisdiction(
                                &hid,
                                &entity,
                                dst,
                                Some(&jurisdiction),
                                "blake3:mod-v1",
                                "schema/v1",
                                t0,
                            )
                            .is_ok()
                    );
                    // At Started stage, entity is still routed at source (in_transit_status is None).
                    prop_assert!(coord.in_transit_status(&entity, t0).is_none());

                    prop_assert!(coord.mark_export_dispatched(&hid).is_ok());
                    prop_assert!(coord.in_transit_status(&entity, t0 + 10).is_none());

                    let exp = make_export_receipt(
                        &hid,
                        &entity,
                        src,
                        dst,
                        Some(&jurisdiction),
                        prior_epoch,
                    );
                    prop_assert!(coord.observe_export(&exp, t0 + 20).is_ok());
                    prop_assert_eq!(
                        coord.in_transit_status(&entity, t0 + 20).map(|s| s.stage),
                        Some(TransitStage::Exported)
                    );

                    let imp = make_import_receipt(
                        &hid,
                        &entity,
                        src,
                        dst,
                        Some(&jurisdiction),
                        prior_epoch,
                    );
                    prop_assert!(coord.observe_import(&imp, t0 + 30).is_ok());
                    prop_assert_eq!(
                        coord.in_transit_status(&entity, t0 + 30).map(|s| s.stage),
                        Some(TransitStage::ImportedAwaitingCoordinator)
                    );

                    let comp_res = coord.complete(&hid);
                    prop_assert!(comp_res.is_ok());
                    if let Ok(comp) = comp_res {
                        prop_assert_eq!(comp.new_owner_epoch, prior_epoch + 1);
                        prop_assert_eq!(
                            comp.new_region_map_epoch,
                            base_map_epoch + u64::try_from(hop + 1).unwrap_or(0)
                        );
                    }
                    prop_assert!(coord.active_handoff(&entity).is_none());
                    prop_assert!(coord.in_transit_status(&entity, t0 + 40).is_none());
                }

                // Deterministic recovery via recover_for_world produces identical state.
                let initial_owners = vec![OwnerAssignment {
                    entity_ref: entity.clone(),
                    owner: EntityOwner {
                        region: regions[0].to_owned(),
                        owner_epoch: init_owner_epoch,
                    },
                    jurisdiction: Some(jurisdiction.clone()),
                }];
                let rec_res = Coordinator::recover_for_world(
                    &world,
                    &jurisdiction,
                    coord.journal().to_vec(),
                    base_map_epoch,
                    initial_owners,
                );
                prop_assert!(rec_res.is_ok());
                if let Ok(rec) = rec_res {
                    prop_assert_eq!(rec.world_jurisdiction(), coord.world_jurisdiction());
                    prop_assert_eq!(rec.region_map_epoch(), coord.region_map_epoch());
                    prop_assert_eq!(rec.owner_of(&entity), coord.owner_of(&entity));
                    prop_assert_eq!(rec.tracked_entities(), coord.tracked_entities());
                    prop_assert_eq!(rec.journal().len(), coord.journal().len());
                }

                // Missing owner jurisdiction fails closed during recover_for_world.
                let bad_owners = vec![OwnerAssignment {
                    entity_ref: entity,
                    owner: EntityOwner {
                        region: regions[0].to_owned(),
                        owner_epoch: init_owner_epoch,
                    },
                    jurisdiction: None,
                }];
                prop_assert!(matches!(
                    Coordinator::recover_for_world(
                        &world,
                        &jurisdiction,
                        coord.journal().to_vec(),
                        base_map_epoch,
                        bad_owners,
                    ),
                    Err(CoordinatorError::OwnerJurisdictionUnassigned)
                ));
            }
        }
    }

    #[test]
    fn cancel_dispatch_fence_and_handoff_id_non_reuse(
        entity in entity_strategy(),
        r1 in region_strategy(),
        r2 in region_strategy(),
        dispatched in any::<bool>(),
    ) {
        prop_assume!(r1 != r2);

        let mut coord = Coordinator::new(1);
        prop_assert!(coord.register_owner(&entity, &r1, 1).is_ok());
        prop_assert!(
            coord
                .start_handoff("hid-1", &entity, &r2, "blake3:mod-v1", "schema/v1", 100)
                .is_ok()
        );

        // If source_export_exists == true, cancel is always refused.
        prop_assert!(matches!(
            coord.cancel("hid-1", "probe", true),
            Err(CoordinatorError::ExportAlreadyCommitted)
        ));

        if dispatched {
            prop_assert!(coord.mark_export_dispatched("hid-1").is_ok());
            prop_assert!(matches!(
                coord.cancel("hid-1", "late-cancel", false),
                Err(CoordinatorError::ExportAlreadyCommitted)
            ));
        } else {
            prop_assert!(coord.cancel("hid-1", "clean-cancel", false).is_ok());
            prop_assert!(coord.active_handoff(&entity).is_none());
            // Reusing a cancelled handoff_id is permanently refused.
            prop_assert!(matches!(
                coord.start_handoff("hid-1", &entity, &r2, "blake3:mod-v1", "schema/v1", 200),
                Err(CoordinatorError::InvalidTransition(_))
            ));
        }
    }

    #[test]
    fn reconcile_stage_matrix_never_completes_from_destination_alone(
        entity in entity_strategy(),
        base_epoch in 1_u64..1_000,
    ) {
        let mut coord = Coordinator::new(base_epoch);
        prop_assert!(coord.register_owner(&entity, "us-west", 5).is_ok());
        prop_assert!(
            coord
                .start_handoff("rec-1", &entity, "us-east", "blake3:mod-v1", "schema/v1", 500)
                .is_ok()
        );

        let exp = make_export_receipt("rec-1", &entity, "us-west", "us-east", None, 5);
        let imp = make_import_receipt("rec-1", &entity, "us-west", "us-east", None, 5);
        let wrong_exp = make_export_receipt("other-id", &entity, "us-west", "us-east", None, 5);

        // Mismatched handoff_id is refused.
        prop_assert!(matches!(
            coord.reconcile("rec-1", Some(&wrong_exp), None, 510),
            Err(CoordinatorError::ReceiptMismatch("handoff_id"))
        ));

        // Neither receipt -> AwaitingExport.
        prop_assert!(matches!(
            coord.reconcile("rec-1", None, None, 520),
            Ok(ReconcileOutcome::AwaitingExport)
        ));

        // Destination receipt alone at Started -> AwaitingSourceReceipt (never completes).
        prop_assert!(matches!(
            coord.reconcile("rec-1", None, Some(&imp), 530),
            Ok(ReconcileOutcome::AwaitingSourceReceipt)
        ));
        prop_assert_eq!(
            coord.active_handoff(&entity).map(|h| h.stage),
            Some(HandoffStage::Started)
        );

        // Source receipt only -> AwaitingImport.
        prop_assert!(matches!(
            coord.reconcile("rec-1", Some(&exp), None, 540),
            Ok(ReconcileOutcome::AwaitingImport)
        ));

        // Both receipts -> Completed, advancing owner_epoch and region_map_epoch.
        let done = coord.reconcile("rec-1", Some(&exp), Some(&imp), 550);
        prop_assert!(matches!(
            done,
            Ok(ReconcileOutcome::Completed(ref c))
                if c.new_owner_epoch == 6 && c.new_region_map_epoch == base_epoch + 1
        ));
    }

    #[test]
    fn stuck_threshold_and_in_transit_stage_boundaries(
        entity in entity_strategy(),
        t0 in 1_000_u64..100_000,
        delta in 0_u64..=(STUCK_THRESHOLD_MS * 2),
    ) {
        let mut coord = Coordinator::new(1);
        prop_assert!(coord.register_owner(&entity, "us-west", 1).is_ok());
        prop_assert!(
            coord
                .start_handoff("stuck-1", &entity, "us-east", "blake3:mod-v1", "schema/v1", t0)
                .is_ok()
        );
        let exp = make_export_receipt("stuck-1", &entity, "us-west", "us-east", None, 1);
        prop_assert!(coord.observe_export(&exp, t0).is_ok());

        let now = t0.saturating_add(delta);
        let status = coord.in_transit_status(&entity, now);
        prop_assert!(status.is_some());
        if let Some(st) = status {
            let expected_stage = if delta >= STUCK_THRESHOLD_MS {
                TransitStage::Stuck
            } else {
                TransitStage::Exported
            };
            prop_assert_eq!(st.stage, expected_stage);
            prop_assert!(st.retryable);
        }
    }
}

#[test]
fn register_owner_in_jurisdiction_none_error_variant_audit_pin() {
    let world_opt = world_with_jurisdiction("eu-west-1");
    assert!(world_opt.is_some());
    if let Some(world) = world_opt {
        let coord_res = Coordinator::new_for_world(&world, "eu-west-1", 1);
        assert!(coord_res.is_ok());
        if let Ok(mut coord) = coord_res {
            // Audit pin: register_owner_in_jurisdiction delegates to
            // validate_destination_jurisdiction and returns WorldJurisdictionUnassigned
            // rather than OwnerJurisdictionUnassigned (unlike recover_for_world).
            let err = coord.register_owner_in_jurisdiction("e-1", "eu-west", 1, None);
            assert!(matches!(
                err,
                Err(CoordinatorError::WorldJurisdictionUnassigned)
            ));
        }
    }
}
