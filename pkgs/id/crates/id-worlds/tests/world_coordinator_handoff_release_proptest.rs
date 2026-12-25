//! Property-based invariant tests for `world::coordinator`,
//! `world::handoff_operations`, and `world::release_change`
//! (Wave 18 audit, Refs #20785).

use id_worlds::world::{
    ActivationRecord, ClientRoute, Coordinator, CoordinatorError, DowngradePlan,
    DowngradeRefusal, ExportReceipt, HandoffOperations, HandoffStage,
    ImportReceipt, ObserveOutcome, OperationKind, OpsError, ReleaseChange,
    ReleaseId, RouteDecision, classify_release_change, plan_downgrade,
};
use proptest::prelude::*;

fn release_id(publisher: String, content_hash: String, display_version: String) -> ReleaseId {
    ReleaseId {
        publisher,
        content_hash,
        display_version,
    }
}

proptest! {
    #[test]
    fn coordinator_full_handoff_lifecycle_is_idempotent_and_bumps_owner_epoch(
        map_epoch in 1u64..10_000,
        initial_epoch in 0u64..10_000,
        entity_suffix in "[a-z0-9]{2,8}",
        handoff_hex in "[0-9a-f]{8,16}",
        digest_hex in "[0-9a-f]{8,16}",
        t0 in 1u64..100_000,
    ) {
        let entity = format!("entity-{entity_suffix}");
        let src = "region-alpha";
        let dst = "region-beta";
        let module_hash = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let schema = "entity.v1";

        let mut coord = Coordinator::new(map_epoch);
        if let Err(err) = coord.register_owner(&entity, src, initial_epoch) {
            return Err(TestCaseError::fail(format!("register_owner failed: {err}")));
        }
        if let Err(err) = coord.start_handoff(&handoff_hex, &entity, dst, module_hash, schema, t0) {
            return Err(TestCaseError::fail(format!("start_handoff failed: {err}")));
        }

        let Some(active) = coord.active_handoff(&entity) else {
            return Err(TestCaseError::fail("expected active handoff after start"));
        };
        prop_assert_eq!(active.stage, HandoffStage::Started);

        let export_receipt = ExportReceipt {
            handoff_id: handoff_hex.clone(),
            entity_ref: entity.clone(),
            source_region: src.to_owned(),
            target_region: dst.to_owned(),
            destination_jurisdiction: None,
            prior_owner_epoch: initial_epoch,
            program_module_hash: module_hash.to_owned(),
            payload_schema: schema.to_owned(),
            payload_digest: digest_hex.clone(),
        };
        prop_assert_eq!(
            coord.observe_export(&export_receipt, t0.saturating_add(1)),
            Ok(ObserveOutcome::Appended)
        );
        prop_assert_eq!(
            coord.observe_export(&export_receipt, t0.saturating_add(2)),
            Ok(ObserveOutcome::AlreadyRecorded)
        );

        let new_epoch = initial_epoch.saturating_add(1);
        let import_receipt = ImportReceipt {
            handoff_id: handoff_hex.clone(),
            entity_ref: entity.clone(),
            source_region: src.to_owned(),
            target_region: dst.to_owned(),
            destination_jurisdiction: None,
            prior_owner_epoch: initial_epoch,
            new_owner_epoch: new_epoch,
            program_module_hash: module_hash.to_owned(),
            payload_schema: schema.to_owned(),
            payload_digest: digest_hex,
        };
        prop_assert_eq!(
            coord.observe_import(&import_receipt, t0.saturating_add(3)),
            Ok(ObserveOutcome::Appended)
        );
        prop_assert_eq!(
            coord.observe_import(&import_receipt, t0.saturating_add(4)),
            Ok(ObserveOutcome::AlreadyRecorded)
        );

        let completion = match coord.complete(&handoff_hex) {
            Ok(c) => c,
            Err(err) => return Err(TestCaseError::fail(format!("complete failed: {err}"))),
        };
        prop_assert_eq!(completion.entity_ref, entity.clone());
        prop_assert_eq!(completion.new_owner_epoch, new_epoch);
        prop_assert!(coord.active_handoff(&entity).is_none());

        let Some(owner) = coord.owner_of(&entity) else {
            return Err(TestCaseError::fail("expected owner after completion"));
        };
        prop_assert_eq!(owner.region, dst);
        prop_assert_eq!(owner.owner_epoch, new_epoch);
    }

    #[test]
    fn coordinator_cancel_allowed_before_export_and_refused_after_export(
        initial_epoch in 0u64..10_000,
        entity_suffix in "[a-z0-9]{2,8}",
        handoff_hex in "[0-9a-f]{8,16}",
        t0 in 1u64..100_000,
    ) {
        let entity = format!("ent-{entity_suffix}");
        let module_hash = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
        let schema = "entity.v1";

        let mut c1 = Coordinator::new(1);
        if let Err(err) = c1.register_owner(&entity, "us-east", initial_epoch) {
            return Err(TestCaseError::fail(format!("register failed: {err}")));
        }
        if let Err(err) = c1.start_handoff(&handoff_hex, &entity, "us-west", module_hash, schema, t0) {
            return Err(TestCaseError::fail(format!("start failed: {err}")));
        }
        prop_assert_eq!(c1.cancel(&handoff_hex, "operator abort", false), Ok(()));
        prop_assert!(c1.active_handoff(&entity).is_none());
        let Some(owner) = c1.owner_of(&entity) else {
            return Err(TestCaseError::fail("owner missing after cancel"));
        };
        prop_assert_eq!(owner.region, "us-east");
        prop_assert_eq!(owner.owner_epoch, initial_epoch);

        let mut c2 = Coordinator::new(1);
        if let Err(err) = c2.register_owner(&entity, "us-east", initial_epoch) {
            return Err(TestCaseError::fail(format!("register c2 failed: {err}")));
        }
        if let Err(err) = c2.start_handoff(&handoff_hex, &entity, "us-west", module_hash, schema, t0) {
            return Err(TestCaseError::fail(format!("start c2 failed: {err}")));
        }
        let receipt = ExportReceipt {
            handoff_id: handoff_hex.clone(),
            entity_ref: entity,
            source_region: "us-east".to_owned(),
            target_region: "us-west".to_owned(),
            destination_jurisdiction: None,
            prior_owner_epoch: initial_epoch,
            program_module_hash: module_hash.to_owned(),
            payload_schema: schema.to_owned(),
            payload_digest: "deadbeef".to_owned(),
        };
        prop_assert_eq!(
            c2.observe_export(&receipt, t0.saturating_add(1)),
            Ok(ObserveOutcome::Appended)
        );
        prop_assert_eq!(
            c2.cancel(&handoff_hex, "too late", false),
            Err(CoordinatorError::ExportAlreadyCommitted)
        );
    }

    #[test]
    fn handoff_operations_gate_blocks_begin_without_mutating_coordinator(
        map_epoch in 1u64..10_000,
        owner_epoch in 0u64..10_000,
        entity_suffix in "[a-z0-9]{2,8}",
        handoff_hex in "[0-9a-f]{8,16}",
    ) {
        let entity = format!("gate-{entity_suffix}");
        let mut ops = HandoffOperations::with_gate(Coordinator::new(map_epoch), false);
        if let Err(err) = ops.coordinator_mut().register_owner(&entity, "eu-1", owner_epoch) {
            return Err(TestCaseError::fail(format!("register failed: {err}")));
        }

        let journal_len_before = ops.coordinator().journal().len();
        prop_assert!(!ops.handoffs_enabled());
        let refused = ops.begin_handoff(&handoff_hex, &entity, "eu-2", "modhash", "v1", 10);
        prop_assert_eq!(refused, Err(OpsError::HandoffsDisabled));
        prop_assert!(ops.coordinator().active_handoff(&entity).is_none());
        prop_assert_eq!(ops.coordinator().journal().len(), journal_len_before);

        ops.set_enabled(true);
        prop_assert!(ops.handoffs_enabled());
        prop_assert_eq!(
            ops.begin_handoff(&handoff_hex, &entity, "eu-2", "modhash", "v1", 11),
            Ok(())
        );
        prop_assert!(ops.coordinator().active_handoff(&entity).is_some());
    }

    #[test]
    fn handoff_operations_route_operation_enforces_stale_serve_and_in_transit(
        map_epoch in 1u64..10_000,
        owner_epoch in 0u64..10_000,
        presented_epoch in 0u64..10_000,
        use_same_region in any::<bool>(),
        is_write in any::<bool>(),
    ) {
        let entity = "routed-entity";
        let mut ops = HandoffOperations::with_gate(Coordinator::new(map_epoch), true);
        if let Err(err) = ops.coordinator_mut().register_owner(entity, "ap-1", owner_epoch) {
            return Err(TestCaseError::fail(format!("register failed: {err}")));
        }

        let kind = if is_write {
            OperationKind::Write
        } else {
            OperationKind::Read
        };
        let presented_region = if use_same_region { "ap-1" } else { "ap-2" };
        let route = ClientRoute {
            region: presented_region.to_owned(),
            owner_epoch: presented_epoch,
        };

        let decision = match ops.route_operation(entity, Some(&route), kind, 100) {
            Ok(d) => d,
            Err(err) => return Err(TestCaseError::fail(format!("route_operation failed: {err}"))),
        };

        if use_same_region && presented_epoch == owner_epoch {
            prop_assert_eq!(
                decision,
                RouteDecision::Serve {
                    region: "ap-1".to_owned(),
                    owner_epoch,
                }
            );
        } else {
            match decision {
                RouteDecision::StaleRoute(stale) => {
                    prop_assert!(stale.retryable);
                    prop_assert_eq!(stale.entity_ref, entity);
                    prop_assert_eq!(stale.current_region, "ap-1");
                    prop_assert_eq!(stale.new_owner_epoch, owner_epoch);
                    prop_assert_eq!(stale.region_map_epoch, map_epoch);
                }
                other => {
                    return Err(TestCaseError::fail(format!(
                        "expected StaleRoute, got {other:?}"
                    )));
                }
            }
        }

        if let Err(err) = ops.begin_handoff("h-route-1", entity, "ap-2", "modhash", "v1", 101) {
            return Err(TestCaseError::fail(format!("begin_handoff failed: {err}")));
        }
        let receipt = ExportReceipt {
            handoff_id: "h-route-1".to_owned(),
            entity_ref: entity.to_owned(),
            source_region: "ap-1".to_owned(),
            target_region: "ap-2".to_owned(),
            destination_jurisdiction: None,
            prior_owner_epoch: owner_epoch,
            program_module_hash: "modhash".to_owned(),
            payload_schema: "v1".to_owned(),
            payload_digest: "cafebabe".to_owned(),
        };
        prop_assert_eq!(
            ops.coordinator_mut().observe_export(&receipt, 102),
            Ok(ObserveOutcome::Appended)
        );
        let transit_decision = ops.route_operation(entity, None, kind, 103);
        prop_assert!(matches!(transit_decision, Ok(RouteDecision::InTransit(_))));
    }

    #[test]
    fn release_change_classification_is_symmetric_and_exhaustive(
        pub_a in "[a-z]{1,6}",
        pub_b in "[a-z]{1,6}",
        hash_a in "[0-9a-f]{4,8}",
        hash_b in "[0-9a-f]{4,8}",
        ver_a in "[0-9]\\.[0-9]",
        ver_b in "[0-9]\\.[0-9]",
    ) {
        let a = release_id(pub_a.clone(), hash_a.clone(), ver_a.clone());
        let b = release_id(pub_b.clone(), hash_b.clone(), ver_b.clone());
        let forward = classify_release_change(&a, &b);
        let reverse = classify_release_change(&b, &a);

        prop_assert_eq!(forward, reverse);
        if pub_a != pub_b {
            prop_assert_eq!(forward, ReleaseChange::PublisherChanged);
        } else if hash_a == hash_b {
            prop_assert_eq!(forward, ReleaseChange::SameArtifact);
        } else if ver_a == ver_b {
            prop_assert_eq!(forward, ReleaseChange::NewArtifactSameVersion);
        } else {
            prop_assert_eq!(forward, ReleaseChange::NewVersion);
        }
    }

    #[test]
    fn plan_downgrade_refuses_no_prior_wrong_target_and_behind_journal(
        activated_at in 1u64..10_000,
        behind_delta in 1u64..10_000,
        retained in any::<bool>(),
        reverse_mig in any::<bool>(),
    ) {
        let active = release_id("pub-a".to_owned(), "hash-2".to_owned(), "2.0".to_owned());
        let prior = release_id("pub-a".to_owned(), "hash-1".to_owned(), "1.0".to_owned());
        let wrong_target = release_id("pub-a".to_owned(), "hash-0".to_owned(), "0.9".to_owned());

        let no_prior = ActivationRecord {
            active: active.clone(),
            prior: None,
            activated_at_seq: activated_at,
            prior_checkpoint_retained: retained,
        };
        prop_assert_eq!(
            plan_downgrade(&no_prior, &prior, activated_at, reverse_mig),
            Err(DowngradeRefusal::NoPrior)
        );

        let with_prior = ActivationRecord {
            active,
            prior: Some(prior.clone()),
            activated_at_seq: activated_at,
            prior_checkpoint_retained: retained,
        };
        prop_assert_eq!(
            plan_downgrade(&with_prior, &wrong_target, activated_at, reverse_mig),
            Err(DowngradeRefusal::NotPriorRelease)
        );

        let behind_seq = activated_at.saturating_sub(behind_delta);
        if behind_seq < activated_at {
            prop_assert_eq!(
                plan_downgrade(&with_prior, &prior, behind_seq, reverse_mig),
                Err(DowngradeRefusal::JournalBehindActivation {
                    current: behind_seq,
                    activated: activated_at,
                })
            );
        }
    }

    #[test]
    fn plan_downgrade_selects_expected_safe_path_or_refuses_stranding(
        activated_at in 0u64..100_000,
        delta in 0u64..10_000,
        prior_checkpoint_retained in any::<bool>(),
        reverse_migration in any::<bool>(),
    ) {
        let active = release_id("pub-a".to_owned(), "hash-2".to_owned(), "2.0".to_owned());
        let prior = release_id("pub-a".to_owned(), "hash-1".to_owned(), "1.0".to_owned());
        let record = ActivationRecord {
            active,
            prior: Some(prior.clone()),
            activated_at_seq: activated_at,
            prior_checkpoint_retained,
        };
        let current_seq = activated_at.saturating_add(delta);
        let result = plan_downgrade(&record, &prior, current_seq, reverse_migration);

        if delta == 0 && prior_checkpoint_retained {
            prop_assert_eq!(
                result,
                Ok(DowngradePlan::RestoreCheckpoint {
                    checkpoint_seq: activated_at,
                })
            );
        } else if reverse_migration {
            prop_assert_eq!(
                result,
                Ok(DowngradePlan::ReverseMigrate {
                    carried_entries: delta,
                })
            );
        } else if prior_checkpoint_retained {
            prop_assert_eq!(
                result,
                Ok(DowngradePlan::RestoreCheckpointAndBranch {
                    checkpoint_seq: activated_at,
                    branch_first_seq: activated_at.saturating_add(1),
                    branch_last_seq: current_seq,
                })
            );
        } else {
            prop_assert_eq!(result, Err(DowngradeRefusal::NoSafePath { stranded: delta }));
        }
    }
}
