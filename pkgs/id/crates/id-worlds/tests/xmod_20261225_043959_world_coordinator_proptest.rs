// ABI scope: host-side Rust property-based integration test for
// `id_worlds::world::coordinator`; defines no C/WASM FFI exports or Roc
// platform shims.

use id_worlds::world::{
    Coordinator, CoordinatorError, EntityOwner, ExportReceipt, HandoffStage, ImportReceipt,
    ObserveOutcome, ReconcileOutcome, STUCK_THRESHOLD_MS, TransitStage,
};
use proptest::prelude::*;

fn ident_strategy(prefix: &'static str) -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,12}".prop_map(move |s| format!("{prefix}-{s}"))
}

fn make_export_receipt(
    handoff_id: &str,
    entity_ref: &str,
    source_region: &str,
    target_region: &str,
    prior_owner_epoch: u64,
    module_hash: &str,
    schema: &str,
    digest: &str,
) -> ExportReceipt {
    ExportReceipt {
        handoff_id: handoff_id.to_owned(),
        entity_ref: entity_ref.to_owned(),
        source_region: source_region.to_owned(),
        target_region: target_region.to_owned(),
        destination_jurisdiction: None,
        prior_owner_epoch,
        program_module_hash: module_hash.to_owned(),
        payload_schema: schema.to_owned(),
        payload_digest: digest.to_owned(),
    }
}

fn make_import_receipt(
    handoff_id: &str,
    entity_ref: &str,
    source_region: &str,
    target_region: &str,
    prior_owner_epoch: u64,
    new_owner_epoch: u64,
    module_hash: &str,
    schema: &str,
    digest: &str,
) -> ImportReceipt {
    ImportReceipt {
        handoff_id: handoff_id.to_owned(),
        entity_ref: entity_ref.to_owned(),
        source_region: source_region.to_owned(),
        target_region: target_region.to_owned(),
        destination_jurisdiction: None,
        prior_owner_epoch,
        new_owner_epoch,
        program_module_hash: module_hash.to_owned(),
        payload_schema: schema.to_owned(),
        payload_digest: digest.to_owned(),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn coordinator_full_lifecycle_and_journal_recovery_equivalence(
        region_map_epoch in 0_u64..10_000,
        owner_epoch in 0_u64..10_000,
        requested_at in 0_u64..1_000_000,
        export_delta in 0_u64..50_000,
        import_delta in 0_u64..50_000,
        entity_ref in ident_strategy("ent"),
        handoff_id in ident_strategy("ho"),
        src_suffix in "[a-z0-9]{1,8}",
        dst_suffix in "[a-z0-9]{1,8}",
        module_hash in ident_strategy("mod"),
        schema in ident_strategy("schema"),
        digest in ident_strategy("dig"),
    ) {
        let source_region = format!("src-{src_suffix}");
        let target_region = format!("dst-{dst_suffix}");
        let export_at = requested_at.saturating_add(export_delta);
        let import_at = export_at.saturating_add(import_delta);

        let mut coord = Coordinator::new(region_map_epoch);
        prop_assert!(coord.world_jurisdiction().is_none());
        prop_assert_eq!(coord.region_map_epoch(), region_map_epoch);
        prop_assert!(coord.register_owner(&entity_ref, &source_region, owner_epoch).is_ok());
        prop_assert_eq!(
            coord.owner_of(&entity_ref),
            Some(EntityOwner {
                region: source_region.clone(),
                owner_epoch,
            })
        );
        prop_assert_eq!(coord.tracked_entities(), vec![entity_ref.clone()]);

        prop_assert!(
            coord
                .start_handoff(
                    &handoff_id,
                    &entity_ref,
                    &target_region,
                    &module_hash,
                    &schema,
                    requested_at,
                )
                .is_ok()
        );

        let Some(active) = coord.active_handoff(&entity_ref) else {
            return Err(TestCaseError::fail("expected active handoff after start"));
        };
        prop_assert_eq!(active.stage, HandoffStage::Started);
        prop_assert!(active.is_at_source());
        prop_assert!(active.can_cancel());
        prop_assert!(!active.is_stuck(requested_at.saturating_add(STUCK_THRESHOLD_MS).saturating_add(1)));
        prop_assert!(coord.in_transit_status(&entity_ref, requested_at).is_none());

        // Dispatch is idempotent and fences cancellation.
        let journal_before_dispatch = coord.journal().len();
        let permit1 = coord.mark_export_dispatched(&handoff_id);
        prop_assert!(permit1.is_ok());
        prop_assert_eq!(coord.journal().len(), journal_before_dispatch + 1);
        let permit2 = coord.mark_export_dispatched(&handoff_id);
        prop_assert!(permit2.is_ok());
        prop_assert_eq!(coord.journal().len(), journal_before_dispatch + 1);
        prop_assert_eq!(
            coord.cancel(&handoff_id, "late-cancel", false),
            Err(CoordinatorError::ExportAlreadyCommitted)
        );

        // Export observation is idempotent; conflicting digest is refused.
        let export_rcpt = make_export_receipt(
            &handoff_id,
            &entity_ref,
            &source_region,
            &target_region,
            owner_epoch,
            &module_hash,
            &schema,
            &digest,
        );
        let obs1 = coord.observe_export(&export_rcpt, export_at);
        prop_assert_eq!(obs1, Ok(ObserveOutcome::Appended));
        let obs2 = coord.observe_export(&export_rcpt, export_at.saturating_add(1));
        prop_assert_eq!(obs2, Ok(ObserveOutcome::AlreadyRecorded));

        let mut bad_digest_rcpt = export_rcpt.clone();
        bad_digest_rcpt.payload_digest = format!("{digest}-tampered");
        prop_assert_eq!(
            coord.observe_export(&bad_digest_rcpt, export_at),
            Err(CoordinatorError::DigestConflict {
                handoff_id: handoff_id.clone(),
            })
        );

        let Some(transit_exported) = coord.in_transit_status(&entity_ref, export_at) else {
            return Err(TestCaseError::fail("expected Exported in-transit status"));
        };
        prop_assert_eq!(transit_exported.stage, TransitStage::Exported);
        prop_assert!(transit_exported.retryable);

        let Some(transit_stuck) = coord.in_transit_status(
            &entity_ref,
            export_at.saturating_add(STUCK_THRESHOLD_MS).saturating_add(1),
        ) else {
            return Err(TestCaseError::fail("expected Stuck in-transit status"));
        };
        prop_assert_eq!(transit_stuck.stage, TransitStage::Stuck);

        // Import observation enforces new_owner_epoch == prior + 1 and matching digest.
        let import_rcpt = make_import_receipt(
            &handoff_id,
            &entity_ref,
            &source_region,
            &target_region,
            owner_epoch,
            owner_epoch + 1,
            &module_hash,
            &schema,
            &digest,
        );
        let mut wrong_epoch_import = import_rcpt.clone();
        wrong_epoch_import.new_owner_epoch = owner_epoch;
        prop_assert_eq!(
            coord.observe_import(&wrong_epoch_import, import_at),
            Err(CoordinatorError::ReceiptMismatch("new_owner_epoch"))
        );

        let imp1 = coord.observe_import(&import_rcpt, import_at);
        prop_assert_eq!(imp1, Ok(ObserveOutcome::Appended));
        let imp2 = coord.observe_import(&import_rcpt, import_at.saturating_add(1));
        prop_assert_eq!(imp2, Ok(ObserveOutcome::AlreadyRecorded));

        let Some(transit_imported) = coord.in_transit_status(&entity_ref, import_at) else {
            return Err(TestCaseError::fail("expected ImportedAwaitingCoordinator status"));
        };
        prop_assert_eq!(transit_imported.stage, TransitStage::ImportedAwaitingCoordinator);

        // Completion updates owner map and bumps both epochs.
        let Ok(completion) = coord.complete(&handoff_id) else {
            return Err(TestCaseError::fail("expected completion to succeed"));
        };
        prop_assert_eq!(completion.entity_ref, entity_ref.clone());
        prop_assert_eq!(completion.source_region, source_region.clone());
        prop_assert_eq!(completion.target_region, target_region.clone());
        prop_assert_eq!(completion.new_owner_epoch, owner_epoch + 1);
        prop_assert_eq!(completion.new_region_map_epoch, region_map_epoch + 1);
        prop_assert_eq!(completion.payload_digest, digest);
        prop_assert!(coord.active_handoff(&entity_ref).is_none());
        prop_assert!(coord.in_transit_status(&entity_ref, import_at).is_none());
        prop_assert_eq!(
            coord.owner_of(&entity_ref),
            Some(EntityOwner {
                region: target_region,
                owner_epoch: owner_epoch + 1,
            })
        );
        prop_assert_eq!(coord.region_map_epoch(), region_map_epoch + 1);

        // Journal recovery must reproduce identical coordinator state.
        let initial_owners = vec![(
            entity_ref,
            EntityOwner {
                region: source_region,
                owner_epoch,
            },
        )];
        let recovered = Coordinator::recover(
            coord.journal().to_vec(),
            region_map_epoch,
            initial_owners,
        );
        prop_assert_eq!(recovered, Ok(coord));
    }

    #[test]
    fn coordinator_cancel_before_dispatch_forbids_handoff_id_reuse(
        region_map_epoch in 0_u64..1_000,
        owner_epoch in 0_u64..1_000,
        requested_at in 0_u64..100_000,
        entity_ref in ident_strategy("ent"),
        handoff_id in ident_strategy("ho"),
        reason in ident_strategy("reason"),
    ) {
        let mut coord = Coordinator::new(region_map_epoch);
        prop_assert!(coord.register_owner(&entity_ref, "reg-a", owner_epoch).is_ok());
        prop_assert!(
            coord
                .start_handoff(&handoff_id, &entity_ref, "reg-b", "mod-1", "v1", requested_at)
                .is_ok()
        );

        // Proof of existing source export refuses cancellation without mutating state.
        prop_assert_eq!(
            coord.cancel(&handoff_id, &reason, true),
            Err(CoordinatorError::ExportAlreadyCommitted)
        );
        prop_assert!(coord.active_handoff(&entity_ref).is_some());

        // Pre-dispatch cancellation with source_export_exists == false succeeds.
        prop_assert_eq!(coord.cancel(&handoff_id, &reason, false), Ok(()));
        prop_assert!(coord.active_handoff(&entity_ref).is_none());
        prop_assert_eq!(
            coord.owner_of(&entity_ref),
            Some(EntityOwner {
                region: "reg-a".to_owned(),
                owner_epoch,
            })
        );

        // Cancelled handoff ID can never be reused.
        let reuse = coord.start_handoff(
            &handoff_id,
            &entity_ref,
            "reg-b",
            "mod-1",
            "v1",
            requested_at.saturating_add(1),
        );
        prop_assert!(matches!(reuse, Err(CoordinatorError::InvalidTransition(_))));

        let recovered = Coordinator::recover(
            coord.journal().to_vec(),
            region_map_epoch,
            vec![(
                entity_ref,
                EntityOwner {
                    region: "reg-a".to_owned(),
                    owner_epoch,
                },
            )],
        );
        prop_assert_eq!(recovered, Ok(coord));
    }

    #[test]
    fn coordinator_reconcile_never_completes_from_single_side(
        region_map_epoch in 0_u64..1_000,
        owner_epoch in 0_u64..1_000,
        requested_at in 0_u64..100_000,
        entity_ref in ident_strategy("ent"),
        handoff_id in ident_strategy("ho"),
        digest in ident_strategy("dig"),
    ) {
        let mut coord = Coordinator::new(region_map_epoch);
        prop_assert!(coord.register_owner(&entity_ref, "reg-src", owner_epoch).is_ok());
        prop_assert!(
            coord
                .start_handoff(&handoff_id, &entity_ref, "reg-dst", "mod-a", "sch-1", requested_at)
                .is_ok()
        );

        let exp = make_export_receipt(
            &handoff_id,
            &entity_ref,
            "reg-src",
            "reg-dst",
            owner_epoch,
            "mod-a",
            "sch-1",
            &digest,
        );
        let imp = make_import_receipt(
            &handoff_id,
            &entity_ref,
            "reg-src",
            "reg-dst",
            owner_epoch,
            owner_epoch + 1,
            "mod-a",
            "sch-1",
            &digest,
        );

        prop_assert_eq!(
            coord.reconcile(&handoff_id, None, None, requested_at.saturating_add(1)),
            Ok(ReconcileOutcome::AwaitingExport)
        );
        prop_assert_eq!(
            coord.reconcile(&handoff_id, None, Some(&imp), requested_at.saturating_add(2)),
            Ok(ReconcileOutcome::AwaitingSourceReceipt)
        );
        prop_assert_eq!(
            coord.reconcile(&handoff_id, Some(&exp), None, requested_at.saturating_add(3)),
            Ok(ReconcileOutcome::AwaitingImport)
        );
        let final_out = coord.reconcile(
            &handoff_id,
            Some(&exp),
            Some(&imp),
            requested_at.saturating_add(4),
        );
        prop_assert!(matches!(final_out, Ok(ReconcileOutcome::Completed(_))));
        prop_assert_eq!(coord.region_map_epoch(), region_map_epoch + 1);
    }

    #[test]
    fn coordinator_refusals_leave_journal_and_owner_map_untouched(
        region_map_epoch in 0_u64..1_000,
        owner_epoch in 0_u64..1_000,
        entity_ref in ident_strategy("ent"),
        handoff_id in ident_strategy("ho"),
    ) {
        let mut coord = Coordinator::new(region_map_epoch);
        prop_assert_eq!(
            coord.start_handoff(&handoff_id, &entity_ref, "reg-b", "m", "s", 10),
            Err(CoordinatorError::UnknownEntity(entity_ref.clone()))
        );
        prop_assert!(coord.journal().is_empty());

        prop_assert!(coord.register_owner(&entity_ref, "reg-a", owner_epoch).is_ok());
        prop_assert_eq!(
            coord.start_handoff(&handoff_id, &entity_ref, "reg-a", "m", "s", 10),
            Err(CoordinatorError::SameRegion)
        );
        prop_assert!(coord.journal().is_empty());

        prop_assert!(coord.start_handoff(&handoff_id, &entity_ref, "reg-b", "m", "s", 10).is_ok());
        let len_after_start = coord.journal().len();
        prop_assert_eq!(
            coord.start_handoff("ho-second", &entity_ref, "reg-c", "m", "s", 11),
            Err(CoordinatorError::HandoffAlreadyActive(entity_ref.clone()))
        );
        prop_assert_eq!(coord.journal().len(), len_after_start);

        let bad_target = make_export_receipt(
            &handoff_id,
            &entity_ref,
            "reg-a",
            "reg-wrong",
            owner_epoch,
            "m",
            "s",
            "d1",
        );
        prop_assert_eq!(
            coord.observe_export(&bad_target, 12),
            Err(CoordinatorError::ReceiptMismatch("target_region"))
        );
        prop_assert_eq!(coord.journal().len(), len_after_start);
    }

    #[test]
    fn coordinator_stuck_idle_and_age_saturate_cleanly(
        requested_at in 0_u64..1_000_000,
        export_at in 0_u64..1_000_000,
        now_ms in 0_u64..2_000_000,
    ) {
        let mut coord = Coordinator::new(1);
        prop_assert!(coord.register_owner("e1", "r1", 0).is_ok());
        prop_assert!(coord.start_handoff("h1", "e1", "r2", "m", "s", requested_at).is_ok());
        let exp = make_export_receipt("h1", "e1", "r1", "r2", 0, "m", "s", "d");
        prop_assert_eq!(coord.observe_export(&exp, export_at), Ok(ObserveOutcome::Appended));

        let Some(active) = coord.active_handoff("e1") else {
            return Err(TestCaseError::fail("expected active handoff"));
        };
        prop_assert_eq!(active.age_ms(now_ms), now_ms.saturating_sub(requested_at));
        prop_assert_eq!(active.idle_ms(now_ms), now_ms.saturating_sub(export_at));
        prop_assert_eq!(
            active.is_stuck(now_ms),
            now_ms.saturating_sub(export_at) > STUCK_THRESHOLD_MS
        );
    }
}
