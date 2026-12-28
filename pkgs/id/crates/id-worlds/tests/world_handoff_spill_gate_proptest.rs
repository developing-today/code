//! Property-based tests for `world::handoff_operations` and `world::spill_gate` (Refs #20785).

use std::cell::Cell;

use id_core::residency::{
    Evidence, EvidenceVerifier, Hop, Jurisdiction, Plane, Policy, ResourceId, Scope,
};
use id_worlds::world::spill_gate::{SpillDecision, dispatch_spill, evaluate_spill};
use id_worlds::world::{
    ClientRoute, Coordinator, DO_WRITE_LEASE_HOLDER, ExportReceipt, HandoffOperations,
    HandoffStage, ImportReceipt, OperationKind, OpsError, RouteDecision, STUCK_THRESHOLD_MS,
    WriteLease,
};
use proptest::prelude::*;

struct StaticVerifier {
    valid_sig: bool,
    revoked_serial: Option<String>,
}

impl EvidenceVerifier for StaticVerifier {
    fn signature_valid(&self, _evidence: &Evidence) -> bool {
        self.valid_sig
    }

    fn revoked(&self, evidence: &Evidence) -> bool {
        self.revoked_serial.as_deref() == Some(evidence.serial.as_str())
    }
}

fn make_evidence(resource: &str, plane: Plane, jurisdiction: &str, expires_at: u64) -> Evidence {
    Evidence {
        issuer: "operator-ca".to_owned(),
        resource: ResourceId(resource.to_owned()),
        plane,
        jurisdiction: Jurisdiction(jurisdiction.to_owned()),
        source: "provider-control-plane".to_owned(),
        expires_at,
        serial: format!("{resource}-serial-1"),
        signature: vec![1, 2, 3],
    }
}

fn scoped_eu_policy() -> Scope {
    let policy = Policy::new(["operator-ca".to_owned()])
        .allow(Plane::Processing, &["eu"], &["spill-eu"])
        .allow(Plane::Storage, &["eu"], &["journal-eu"])
        .trust_evidence_source(Plane::Processing, "provider-control-plane")
        .trust_evidence_source(Plane::Storage, "provider-control-plane");
    Scope::Scoped(policy)
}

proptest! {
    #[test]
    fn handoff_operations_gate_routing_and_snapshot_invariants(
        region_map_epoch in 1u64..=1_000,
        owner_epoch in 1u64..=500,
        requested_at in 0u64..=1_000_000,
        export_delta in 0u64..=10_000,
        probe_delta in 0u64..=120_000,
    ) {
        let mut coordinator = Coordinator::new(region_map_epoch);
        coordinator
            .register_owner("entity-1", "region-a", owner_epoch)
            .map_err(|error| TestCaseError::fail(error.to_string()))?;
        let mut ops = HandoffOperations::new(coordinator);

        // Gate defaults to disabled and refuses new handoffs without mutating coordinator state.
        prop_assert!(!ops.handoffs_enabled());
        let before = ops.coordinator().clone();
        prop_assert_eq!(
            ops.begin_handoff(
                "h-0001",
                "entity-1",
                "region-b",
                "mod-hash-1",
                "entity-payload/v1",
                requested_at,
            ),
            Err(OpsError::HandoffsDisabled)
        );
        prop_assert_eq!(ops.coordinator(), &before);

        // Enabling allows starting a handoff; before export observation, current owner serves.
        ops.set_enabled(true);
        prop_assert!(ops.handoffs_enabled());
        ops.begin_handoff(
            "h-0001",
            "entity-1",
            "region-b",
            "mod-hash-1",
            "entity-payload/v1",
            requested_at,
        )
        .map_err(|error| TestCaseError::fail(error.to_string()))?;

        let source_route = ClientRoute {
            region: "region-a".to_owned(),
            owner_epoch,
        };
        prop_assert_eq!(
            ops.route_operation("entity-1", Some(&source_route), OperationKind::Write, requested_at)
                .map_err(|error| TestCaseError::fail(error.to_string()))?,
            RouteDecision::Serve {
                region: "region-a".to_owned(),
                owner_epoch,
            }
        );

        let stale_epoch_route = ClientRoute {
            region: "region-a".to_owned(),
            owner_epoch: owner_epoch.saturating_sub(1),
        };
        match ops
            .route_operation(
                "entity-1",
                Some(&stale_epoch_route),
                OperationKind::Read,
                requested_at,
            )
            .map_err(|error| TestCaseError::fail(error.to_string()))?
        {
            RouteDecision::StaleRoute(stale) => {
                prop_assert!(stale.retryable);
                prop_assert_eq!(stale.current_region, "region-a");
                prop_assert_eq!(stale.new_owner_epoch, owner_epoch);
                prop_assert_eq!(stale.region_map_epoch, region_map_epoch);
            }
            other => prop_assert!(false, "expected StaleRoute, got {other:?}"),
        }

        // Dispatch and observe export -> entity enters in-transit and fails closed for reads & writes.
        let _permit = ops
            .mark_export_dispatched("h-0001")
            .map_err(|error| TestCaseError::fail(error.to_string()))?;
        let export_at = requested_at.saturating_add(export_delta);
        let export_receipt = ExportReceipt {
            destination_jurisdiction: None,
            handoff_id: "h-0001".to_owned(),
            entity_ref: "entity-1".to_owned(),
            source_region: "region-a".to_owned(),
            target_region: "region-b".to_owned(),
            prior_owner_epoch: owner_epoch,
            program_module_hash: "mod-hash-1".to_owned(),
            payload_schema: "entity-payload/v1".to_owned(),
            payload_digest: "digest-1".to_owned(),
        };
        ops.coordinator_mut()
            .observe_export(&export_receipt, export_at)
            .map_err(|error| TestCaseError::fail(error.to_string()))?;

        // Disabling the gate mid-flight must never strand routing/status observability.
        ops.set_enabled(false);
        let now_ms = export_at.saturating_add(probe_delta);
        for kind in [OperationKind::Read, OperationKind::Write] {
            let decision = ops
                .route_operation("entity-1", Some(&source_route), kind, now_ms)
                .map_err(|error| TestCaseError::fail(error.to_string()))?;
            prop_assert!(matches!(decision, RouteDecision::InTransit(_)));
        }

        let snap = ops.ops_snapshot(now_ms);
        prop_assert!(!snap.handoffs_enabled);
        prop_assert_eq!(snap.region_map_epoch, region_map_epoch);
        prop_assert_eq!(snap.in_transit_count, 1);
        prop_assert_eq!(snap.entries.len(), 1);
        let entry = &snap.entries[0];
        prop_assert_eq!(entry.stage, HandoffStage::ExportObserved);
        prop_assert_eq!(entry.age_ms, now_ms.saturating_sub(requested_at));
        prop_assert_eq!(entry.since_last_progress_ms, now_ms.saturating_sub(export_at));
        let expected_stuck = entry.since_last_progress_ms >= STUCK_THRESHOLD_MS;
        prop_assert_eq!(entry.stuck, expected_stuck);
        prop_assert_eq!(snap.stuck_count, usize::from(expected_stuck));
        if expected_stuck {
            prop_assert_eq!(entry.reason, "stuck_no_progress_over_threshold");
        } else {
            prop_assert_eq!(entry.reason, "awaiting_destination_import");
        }

        // Observe import & complete -> old source route is now StaleRoute with bumped epoch.
        let new_epoch = owner_epoch.saturating_add(1);
        let import_receipt = ImportReceipt {
            destination_jurisdiction: None,
            handoff_id: "h-0001".to_owned(),
            entity_ref: "entity-1".to_owned(),
            source_region: "region-a".to_owned(),
            target_region: "region-b".to_owned(),
            prior_owner_epoch: owner_epoch,
            new_owner_epoch: new_epoch,
            program_module_hash: "mod-hash-1".to_owned(),
            payload_schema: "entity-payload/v1".to_owned(),
            payload_digest: "digest-1".to_owned(),
        };
        ops.coordinator_mut()
            .observe_import(&import_receipt, now_ms)
            .map_err(|error| TestCaseError::fail(error.to_string()))?;
        ops.coordinator_mut()
            .complete("h-0001")
            .map_err(|error| TestCaseError::fail(error.to_string()))?;

        match ops
            .route_operation("entity-1", Some(&source_route), OperationKind::Write, now_ms)
            .map_err(|error| TestCaseError::fail(error.to_string()))?
        {
            RouteDecision::StaleRoute(stale) => {
                prop_assert!(stale.retryable);
                prop_assert_eq!(stale.current_region, "region-b");
                prop_assert_eq!(stale.new_owner_epoch, new_epoch);
            }
            other => prop_assert!(false, "expected StaleRoute after completion, got {other:?}"),
        }

        let target_route = ClientRoute {
            region: "region-b".to_owned(),
            owner_epoch: new_epoch,
        };
        prop_assert_eq!(
            ops.route_operation("entity-1", Some(&target_route), OperationKind::Write, now_ms)
                .map_err(|error| TestCaseError::fail(error.to_string()))?,
            RouteDecision::Serve {
                region: "region-b".to_owned(),
                owner_epoch: new_epoch,
            }
        );
    }

    #[test]
    fn spill_gate_single_writer_and_replay_boundary_invariants(
        grant_pos in 1u64..=10_000,
        renew_delta in 1u64..=10_000,
        replayed_pos in 0u64..=25_000,
        lease_ttl_ms in 1_000u64..=60_000,
        payload in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let now_s = 1_000_000u64;
        let now_ms = now_s * 1_000;
        let mut lease = WriteLease::bootstrap();
        // The bootstrap lease is held by the DO at epoch 0, so the spill
        // host takes the lease by handoff (a grant is legal only while
        // no holder stands).
        lease
            .apply_handoff(
                DO_WRITE_LEASE_HOLDER,
                "spill-a",
                1,
                Some(now_ms + lease_ttl_ms),
                grant_pos,
            )
            .map_err(|error| TestCaseError::fail(error.to_string()))?;
        lease
            .apply_renew(
                "spill-a",
                1,
                now_ms + lease_ttl_ms + 5_000,
                grant_pos + renew_delta,
            )
            .map_err(|error| TestCaseError::fail(error.to_string()))?;

        let verifier = StaticVerifier {
            valid_sig: true,
            revoked_serial: None,
        };

        // Holder spill-a: renewal must not raise required replay boundary above grant_pos.
        let decision = evaluate_spill(
            &Scope::Unscoped,
            &[],
            &lease,
            "spill-a",
            1,
            replayed_pos,
            now_s,
            now_ms,
            &verifier,
        );

        let sent = Cell::new(false);
        let mut captured = Vec::new();
        let dispatch_res = dispatch_spill(&decision, &payload, |bytes| {
            sent.set(true);
            captured.extend_from_slice(bytes);
        });

        if replayed_pos < grant_pos {
            prop_assert!(decision.is_deny());
            prop_assert!(!decision.is_allow());
            prop_assert!(decision.has_replay_pending());
            prop_assert!(!decision.has_residency_denial());
            prop_assert!(!decision.has_lease_denial());
            let lags: Vec<Option<u64>> = decision
                .denial_reasons()
                .iter()
                .map(|d| d.replay_lag())
                .collect();
            prop_assert_eq!(lags, vec![Some(grant_pos - replayed_pos)]);
            prop_assert!(!sent.get());
            prop_assert!(dispatch_res.is_err());
        } else {
            prop_assert_eq!(decision.clone(), SpillDecision::Allow);
            prop_assert!(decision.denial_reasons().is_empty());
            prop_assert!(dispatch_res.is_ok());
            prop_assert!(sent.get());
            prop_assert_eq!(captured, payload);
        }

        // Competing host spill-b is always denied by the single-writer lease gate.
        let rival_decision = evaluate_spill(
            &Scope::Unscoped,
            &[],
            &lease,
            "spill-b",
            1,
            grant_pos + renew_delta,
            now_s,
            now_ms,
            &verifier,
        );
        prop_assert!(rival_decision.is_deny());
        prop_assert!(rival_decision.has_lease_denial());
        let rival_sent = Cell::new(false);
        let rival_dispatch = dispatch_spill(&rival_decision, b"journal", |_| {
            rival_sent.set(true);
        });
        prop_assert!(!rival_sent.get());
        prop_assert!(rival_dispatch.is_err());
    }

    #[test]
    fn spill_gate_accumulates_residency_and_lease_denials_without_sending(
        now_s in 1_000u64..=1_000_000,
        expired_by_s in 1u64..=500,
        stale_epoch in 0u64..=1,
    ) {
        let now_ms = now_s * 1_000;
        let mut lease = WriteLease::bootstrap();
        // The bootstrap lease is held by the DO at epoch 0; the spill
        // host takes it by handoff, as in the single-writer test above.
        lease
            .apply_handoff(DO_WRITE_LEASE_HOLDER, "spill-eu", 1, Some(now_ms + 30_000), 10)
            .map_err(|error| TestCaseError::fail(error.to_string()))?;
        lease
            .apply_handoff("spill-eu", "spill-eu-2", 2, Some(now_ms + 60_000), 20)
            .map_err(|error| TestCaseError::fail(error.to_string()))?;

        let expired_ev = make_evidence(
            "spill-eu",
            Plane::Processing,
            "eu",
            now_s.saturating_sub(expired_by_s),
        );
        let storage_ev = make_evidence("journal-eu", Plane::Storage, "eu", now_s + 600);
        let hops = [
            Hop {
                plane: Plane::Processing,
                resource: ResourceId("spill-eu".to_string()),
                evidence: Some(&expired_ev),
            },
            Hop {
                plane: Plane::Storage,
                resource: ResourceId("journal-eu".to_string()),
                evidence: Some(&storage_ev),
            },
        ];
        let verifier = StaticVerifier {
            valid_sig: true,
            revoked_serial: None,
        };

        let decision = evaluate_spill(
            &scoped_eu_policy(),
            &hops,
            &lease,
            "spill-eu",
            stale_epoch,
            20,
            now_s,
            now_ms,
            &verifier,
        );

        prop_assert!(decision.is_deny());
        prop_assert!(decision.has_residency_denial());
        prop_assert!(decision.has_lease_denial());
        prop_assert!(!decision.has_replay_pending());
        prop_assert_eq!(decision.denial_reasons().len(), 2);

        let sent = Cell::new(false);
        let res = dispatch_spill(&decision, b"never-crosses", |_| sent.set(true));
        prop_assert!(!sent.get());
        prop_assert_eq!(res, Err(decision.denial_reasons().to_vec()));
    }
}
