//! Cross-module property-based tests for `world::upgrade`,
//! `world::release_change`, and `world::handoff_operations` (`Refs #20785`).
//!
//! Producer: Gemini (generic runtime name) | Run: 2026-12-24T23:47:45-06:00 / 2026-12-25T05:47:45Z
//! Seed: Gemini|2026-12-24T23:47:45-06:00|2026-12-25T05:47:45Z

use id_worlds::world::{
    ActivationRecord, ClientRoute, Coordinator, CoordinatorError, DowngradePlan,
    DowngradeRefusal, HandoffOperations, HandoffStage, OperationKind, OpsError, ProgramSnapshot,
    ReleaseChange, ReleaseId, RouteDecision, RunningProgram, SNAPSHOT_FORMAT_CURRENT,
    SNAPSHOT_FORMAT_V1, SNAPSHOT_MAGIC, UpgradeOutcome, classify_release_change, plan_downgrade,
    upgrade_program,
};
use proptest::prelude::*;

fn arb_id() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,20}"
}

fn arb_release_id() -> impl Strategy<Value = ReleaseId> {
    (arb_id(), arb_id(), arb_id()).prop_map(|(publisher, content_hash, display_version)| {
        ReleaseId {
            publisher,
            content_hash,
            display_version,
        }
    })
}

proptest! {
    #[test]
    fn program_snapshot_v1_and_current_roundtrip_and_tamper_detection(
        state in prop::collection::vec(any::<u8>(), 0..512),
        flip_idx in any::<usize>(),
    ) {
        let v1 = ProgramSnapshot {
            format_version: SNAPSHOT_FORMAT_V1,
            state: state.clone(),
        };
        let encoded_v1 = match v1.encode() {
            Ok(bytes) => bytes,
            Err(err) => return Err(TestCaseError::fail(format!("v1 encode failed: {err}"))),
        };
        prop_assert!(encoded_v1.starts_with(&SNAPSHOT_MAGIC));
        let decoded_v1 = match ProgramSnapshot::decode(&encoded_v1) {
            Ok(snap) => snap,
            Err(err) => return Err(TestCaseError::fail(format!("v1 decode failed: {err}"))),
        };
        prop_assert_eq!(decoded_v1, v1);

        let cur = ProgramSnapshot::new(state);
        let encoded_cur = match cur.encode() {
            Ok(bytes) => bytes,
            Err(err) => return Err(TestCaseError::fail(format!("current encode failed: {err}"))),
        };
        prop_assert!(encoded_cur.starts_with(&SNAPSHOT_MAGIC));
        let decoded_cur = match ProgramSnapshot::decode(&encoded_cur) {
            Ok(snap) => snap,
            Err(err) => return Err(TestCaseError::fail(format!("current decode failed: {err}"))),
        };
        prop_assert_eq!(decoded_cur, cur);

        // Flipping any byte in the payload or trailing checksum must fail decode.
        let mut tampered = encoded_cur;
        let payload_and_crc = tampered.len().saturating_sub(10);
        if payload_and_crc > 0 {
            let idx = 10 + (flip_idx % payload_and_crc);
            if let Some(byte) = tampered.get_mut(idx) {
                *byte ^= 0x01;
            }
            prop_assert!(ProgramSnapshot::decode(&tampered).is_err());
        }
    }

    #[test]
    fn upgrade_program_probe_commit_and_rollback_atomicity(
        initial_state in prop::collection::vec(any::<u8>(), 0..128),
        migrated_state in prop::collection::vec(any::<u8>(), 0..128),
        from_ver in 1u32..100,
        delta in 1u32..50,
    ) {
        let to_ver = from_ver.saturating_add(delta);
        let snap = match ProgramSnapshot::new(initial_state.clone()).encode() {
            Ok(bytes) => bytes,
            Err(err) => return Err(TestCaseError::fail(format!("encode failed: {err}"))),
        };

        // 1. Failing migration must roll back bit-for-bit.
        let mut failing_prog = RunningProgram {
            version: from_ver,
            snapshot: snap.clone(),
        };
        let before = failing_prog.clone();
        let fail_migrate = |_s: &[u8], _from: u32, _to: u32| -> anyhow::Result<Vec<u8>> {
            anyhow::bail!("simulated migration refusal")
        };
        prop_assert!(upgrade_program(&mut failing_prog, to_ver, Some(&fail_migrate)).is_err());
        prop_assert_eq!(failing_prog, before);

        // 2. None migration carries state unchanged and updates version.
        let mut carry_prog = RunningProgram {
            version: from_ver,
            snapshot: snap.clone(),
        };
        let outcome = match upgrade_program(&mut carry_prog, to_ver, None) {
            Ok(out) => out,
            Err(err) => return Err(TestCaseError::fail(format!("carry upgrade failed: {err}"))),
        };
        prop_assert_eq!(outcome, UpgradeOutcome::CarriedUnchanged);
        prop_assert_eq!(carry_prog.version, to_ver);
        let decoded_carry = match ProgramSnapshot::decode(&carry_prog.snapshot) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("decode failed: {err}"))),
        };
        prop_assert_eq!(decoded_carry.format_version, SNAPSHOT_FORMAT_CURRENT);
        prop_assert_eq!(decoded_carry.state, initial_state);

        // 3. Succeeding migration commits migrated_state atomically.
        let mut ok_prog = RunningProgram {
            version: from_ver,
            snapshot: snap,
        };
        let migrated_copy = migrated_state.clone();
        let ok_migrate = move |_s: &[u8], f: u32, t: u32| -> anyhow::Result<Vec<u8>> {
            anyhow::ensure!(f == from_ver && t == to_ver, "unexpected version arguments");
            Ok(migrated_copy.clone())
        };
        let outcome = match upgrade_program(&mut ok_prog, to_ver, Some(&ok_migrate)) {
            Ok(out) => out,
            Err(err) => return Err(TestCaseError::fail(format!("migrate upgrade failed: {err}"))),
        };
        prop_assert_eq!(outcome, UpgradeOutcome::Migrated);
        prop_assert_eq!(ok_prog.version, to_ver);
        let decoded_ok = match ProgramSnapshot::decode(&ok_prog.snapshot) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("decode failed: {err}"))),
        };
        prop_assert_eq!(decoded_ok.state, migrated_state);
    }

    #[test]
    fn release_change_classification_and_downgrade_plan_precedence(
        active in arb_release_id(),
        prior in arb_release_id(),
        activated_at_seq in 0u64..10_000,
        delta_seq in 0u64..1_000,
        retained in any::<bool>(),
        reverse_migration in any::<bool>(),
    ) {
        let change = classify_release_change(&active, &prior);
        if active.publisher != prior.publisher {
            prop_assert_eq!(change, ReleaseChange::PublisherChanged);
        } else if active.content_hash == prior.content_hash {
            prop_assert_eq!(change, ReleaseChange::SameArtifact);
        } else if active.display_version == prior.display_version {
            prop_assert_eq!(change, ReleaseChange::NewArtifactSameVersion);
        } else {
            prop_assert_eq!(change, ReleaseChange::NewVersion);
        }

        // No prior release always refuses with NoPrior.
        let no_prior = ActivationRecord {
            active: active.clone(),
            prior: None,
            activated_at_seq,
            prior_checkpoint_retained: retained,
        };
        prop_assert_eq!(
            plan_downgrade(&no_prior, &prior, activated_at_seq, reverse_migration),
            Err(DowngradeRefusal::NoPrior)
        );

        let record = ActivationRecord {
            active,
            prior: Some(prior.clone()),
            activated_at_seq,
            prior_checkpoint_retained: retained,
        };

        // Journal behind activation always refuses with JournalBehindActivation.
        if activated_at_seq > 0 {
            let behind = activated_at_seq - 1;
            prop_assert_eq!(
                plan_downgrade(&record, &prior, behind, reverse_migration),
                Err(DowngradeRefusal::JournalBehindActivation {
                    current: behind,
                    activated: activated_at_seq,
                })
            );
        }

        // Valid target at current_seq >= activated_at_seq follows exact precedence.
        let current_seq = activated_at_seq.saturating_add(delta_seq);
        let plan = plan_downgrade(&record, &prior, current_seq, reverse_migration);
        if delta_seq == 0 && retained {
            prop_assert_eq!(
                plan,
                Ok(DowngradePlan::RestoreCheckpoint {
                    checkpoint_seq: activated_at_seq,
                })
            );
        } else if reverse_migration {
            prop_assert_eq!(
                plan,
                Ok(DowngradePlan::ReverseMigrate {
                    carried_entries: delta_seq,
                })
            );
        } else if retained {
            prop_assert_eq!(
                plan,
                Ok(DowngradePlan::RestoreCheckpointAndBranch {
                    checkpoint_seq: activated_at_seq,
                    branch_first_seq: activated_at_seq.saturating_add(1),
                    branch_last_seq: current_seq,
                })
            );
        } else {
            prop_assert_eq!(
                plan,
                Err(DowngradeRefusal::NoSafePath {
                    stranded: delta_seq,
                })
            );
        }
    }

    #[test]
    fn handoff_operations_gate_routing_and_snapshot_invariants(
        entity_ref in "[a-z][a-z0-9_-]{1,12}",
        handoff_id in "[0-9a-f]{8,16}",
        region_map_epoch in 1u64..100,
        owner_epoch in 1u64..100,
        requested_at in 1u64..10_000,
        elapsed_ms in 0u64..100_000,
        is_write in any::<bool>(),
    ) {
        let mut coord = Coordinator::new(region_map_epoch);
        if let Err(err) = coord.register_owner(&entity_ref, "region-a", owner_epoch) {
            return Err(TestCaseError::fail(format!("register_owner failed: {err}")));
        }

        let mut ops = HandoffOperations::new(coord);
        prop_assert!(!ops.handoffs_enabled());

        // Disabled gate refuses new handoffs without mutating coordinator.
        let denied = ops.begin_handoff(
            &handoff_id,
            &entity_ref,
            "region-b",
            "mod-hash-1",
            "schema/v1",
            requested_at,
        );
        prop_assert_eq!(denied, Err(OpsError::HandoffsDisabled));
        prop_assert!(ops.coordinator().active_handoff(&entity_ref).is_none());

        // Matching route serves; stale route returns StaleRoute with retryable = true.
        let kind = if is_write {
            OperationKind::Write
        } else {
            OperationKind::Read
        };
        let fresh = ClientRoute {
            region: String::from("region-a"),
            owner_epoch,
        };
        let decision = ops.route_operation(&entity_ref, Some(&fresh), kind, requested_at);
        prop_assert_eq!(
            decision,
            Ok(RouteDecision::Serve {
                region: String::from("region-a"),
                owner_epoch,
            })
        );

        let stale = ClientRoute {
            region: String::from("region-a"),
            owner_epoch: owner_epoch.saturating_add(1),
        };
        let stale_decision = ops.route_operation(&entity_ref, Some(&stale), kind, requested_at);
        match stale_decision {
            Ok(RouteDecision::StaleRoute(sr)) => {
                prop_assert_eq!(sr.entity_ref, entity_ref.clone());
                prop_assert_eq!(sr.current_region, "region-a");
                prop_assert_eq!(sr.new_owner_epoch, owner_epoch);
                prop_assert_eq!(sr.region_map_epoch, region_map_epoch);
                prop_assert!(sr.retryable);
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected StaleRoute, got {other:?}"
                )));
            }
        }

        // Unknown entity fails closed.
        let unknown = ops.route_operation("missing-entity-xyz", None, kind, requested_at);
        prop_assert_eq!(
            unknown,
            Err(OpsError::Coordinator(CoordinatorError::UnknownEntity(
                String::from("missing-entity-xyz")
            )))
        );

        // Enabling gate allows starting handoff and exposes deterministic ops_snapshot.
        ops.set_enabled(true);
        if let Err(err) = ops.begin_handoff(
            &handoff_id,
            &entity_ref,
            "region-b",
            "mod-hash-1",
            "schema/v1",
            requested_at,
        ) {
            return Err(TestCaseError::fail(format!("begin_handoff failed: {err}")));
        }

        let now_ms = requested_at.saturating_add(elapsed_ms);
        let snap = ops.ops_snapshot(now_ms);
        prop_assert!(snap.handoffs_enabled);
        prop_assert_eq!(snap.region_map_epoch, region_map_epoch);
        prop_assert_eq!(snap.in_transit_count, 0);
        prop_assert_eq!(snap.stuck_count, 0);
        prop_assert_eq!(snap.entries.len(), 1);
        if let Some(entry) = snap.entries.first() {
            prop_assert_eq!(&entry.entity_ref, &entity_ref);
            prop_assert_eq!(&entry.handoff_id, &handoff_id);
            prop_assert_eq!(entry.stage, HandoffStage::Started);
            prop_assert_eq!(entry.age_ms, now_ms.saturating_sub(requested_at));
            prop_assert_eq!(entry.reason, "awaiting_source_export");
            prop_assert!(!entry.stuck);
        }
    }
}
