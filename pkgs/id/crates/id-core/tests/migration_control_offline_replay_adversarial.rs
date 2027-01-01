//! Defensive offline-replay verification tests for `id_core::migration_control` (Refs #3404).
//!
//! Exercises routing-epoch precedence across all 8 migration phases, ambiguous
//! CAS retry idempotency across serialize/restore and lease handoff, terminal
//! phase immutability and reverse-migration derivation, maintenance pause and
//! resume fidelity, lease fencing/expiry/release boundaries, `WireLease`
//! length-prefixed scope separation and clock-skew saturation, fail-closed
//! `#[serde(deny_unknown_fields)]` decoding on nested structures, and
//! export-gate / phase-skip rejection.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::lease::LeaseDomain;
use id_core::migration_control::{
    ApplyOutcome, Lease, MigrationError, MigrationId, MigrationPhase, MigrationRecord, Transition,
    TransitionId, WriteDecision, WriteDeny, WriteSide,
};
use id_core::residency::Jurisdiction;

const TTL_MS: u64 = 10_000;

fn jurisdiction(label: &str) -> Jurisdiction {
    Jurisdiction(label.to_owned())
}

fn fresh_record() -> MigrationRecord {
    MigrationRecord::begin(
        MigrationId("mig-r173-001".to_owned()),
        "acct-r173",
        jurisdiction("eu"),
        jurisdiction("us"),
        "op-alpha",
        1_000,
        TTL_MS,
    )
    .expect("valid initial migration record")
}

fn current_token(rec: &MigrationRecord) -> u64 {
    rec.lease().expect("record must hold a lease").fencing_token
}

fn step(rec: &mut MigrationRecord, transition: Transition, id: &str, now_ms: u64) -> ApplyOutcome {
    let ver = rec.version();
    let tok = current_token(rec);
    rec.apply(transition, &TransitionId(id.to_owned()), ver, tok, now_ms)
        .expect("expected legal transition to succeed")
}

fn drive_to_switched() -> MigrationRecord {
    let mut rec = fresh_record();
    step(&mut rec, Transition::RequestFreeze, "t-freeze", 1_100);
    step(&mut rec, Transition::AcknowledgeFreeze, "t-ack", 1_200);
    step(&mut rec, Transition::BeginExport, "t-export", 1_300);
    step(&mut rec, Transition::CompleteExport, "t-copied", 1_400);
    step(&mut rec, Transition::CompleteSwitch, "t-switch", 1_500);
    rec
}

#[test]
fn offline_replay_admit_write_checks_epoch_before_phase_across_all_phases() {
    let mut rec = fresh_record();
    let mut snapshots = Vec::new();
    snapshots.push((
        rec.clone(),
        WriteDecision::Allowed,
        WriteDecision::Denied(WriteDeny::NotServing),
    ));

    step(&mut rec, Transition::RequestFreeze, "t-freeze", 1_100);
    snapshots.push((
        rec.clone(),
        WriteDecision::Denied(WriteDeny::Frozen),
        WriteDecision::Denied(WriteDeny::Frozen),
    ));

    let mut maint = rec.clone();
    step(&mut maint, Transition::EnterMaintenance, "t-maint", 1_150);
    snapshots.push((
        maint,
        WriteDecision::Denied(WriteDeny::Maintenance),
        WriteDecision::Denied(WriteDeny::Maintenance),
    ));

    let mut aborted = rec.clone();
    step(&mut aborted, Transition::Abort, "t-abort", 1_160);
    snapshots.push((
        aborted,
        WriteDecision::Allowed,
        WriteDecision::Denied(WriteDeny::NotServing),
    ));

    step(&mut rec, Transition::AcknowledgeFreeze, "t-ack", 1_200);
    snapshots.push((
        rec.clone(),
        WriteDecision::Denied(WriteDeny::Frozen),
        WriteDecision::Denied(WriteDeny::NotServing),
    ));

    step(&mut rec, Transition::BeginExport, "t-export", 1_300);
    snapshots.push((
        rec.clone(),
        WriteDecision::Denied(WriteDeny::Frozen),
        WriteDecision::Denied(WriteDeny::NotServing),
    ));

    step(&mut rec, Transition::CompleteExport, "t-copied", 1_400);
    snapshots.push((
        rec.clone(),
        WriteDecision::Denied(WriteDeny::Frozen),
        WriteDecision::Denied(WriteDeny::NotServing),
    ));

    step(&mut rec, Transition::CompleteSwitch, "t-switch", 1_500);
    snapshots.push((
        rec,
        WriteDecision::Denied(WriteDeny::NoLongerServing),
        WriteDecision::Allowed,
    ));

    for (state, expected_src, expected_dst) in snapshots {
        let cur = state.routing_epoch();
        assert_eq!(state.admit_write(WriteSide::Source, cur), expected_src);
        assert_eq!(state.admit_write(WriteSide::Target, cur), expected_dst);

        let wrong_epochs = [cur.saturating_add(1), u64::MAX];
        for bad_epoch in wrong_epochs {
            if bad_epoch == cur {
                continue;
            }
            for side in [WriteSide::Source, WriteSide::Target] {
                assert_eq!(
                    state.admit_write(side, bad_epoch),
                    WriteDecision::Denied(WriteDeny::StaleEpoch {
                        presented: bad_epoch,
                        current: cur,
                    })
                );
            }
        }
        if cur > 0 {
            let older = cur - 1;
            for side in [WriteSide::Source, WriteSide::Target] {
                assert_eq!(
                    state.admit_write(side, older),
                    WriteDecision::Denied(WriteDeny::StaleEpoch {
                        presented: older,
                        current: cur,
                    })
                );
            }
        }
    }
}

#[test]
fn offline_replay_ambiguous_cas_retry_survives_serialize_restore_and_lease_handoff() {
    let mut rec = fresh_record();
    let v0 = rec.version();
    let tok0 = current_token(&rec);
    assert_eq!(
        rec.apply(
            Transition::RequestFreeze,
            &TransitionId("tx-freeze-1".to_owned()),
            v0,
            tok0,
            1_100,
        ),
        Ok(ApplyOutcome::Applied)
    );

    let wire = serde_json::to_vec(&rec).expect("serialize record");
    let mut restored: MigrationRecord = serde_json::from_slice(&wire).expect("deserialize record");

    // Lease expires and a new operator takes over; version advances to 2.
    let lease_b = restored
        .acquire_lease(restored.version(), "op-beta", 1_000 + TTL_MS, TTL_MS)
        .expect("takeover after expiry");
    assert!(lease_b.fencing_token > tok0);
    let snapshot_after_takeover = restored.clone();

    // Ambiguous CAS retry of the exact landed transition still reports
    // AlreadyApplied even with the stale token and after lease handoff.
    assert_eq!(
        restored.apply(
            Transition::RequestFreeze,
            &TransitionId("tx-freeze-1".to_owned()),
            v0,
            tok0,
            1_000 + TTL_MS + 500,
        ),
        Ok(ApplyOutcome::AlreadyApplied)
    );
    assert_eq!(restored, snapshot_after_takeover);

    // Reusing the same transition id with a different transition or different
    // expected_version must fail closed with TransitionIdReuse.
    assert_eq!(
        restored.apply(
            Transition::AcknowledgeFreeze,
            &TransitionId("tx-freeze-1".to_owned()),
            v0,
            lease_b.fencing_token,
            1_000 + TTL_MS + 500,
        ),
        Err(MigrationError::TransitionIdReuse("tx-freeze-1".to_owned()))
    );
    assert_eq!(
        restored.apply(
            Transition::RequestFreeze,
            &TransitionId("tx-freeze-1".to_owned()),
            restored.version(),
            lease_b.fencing_token,
            1_000 + TTL_MS + 500,
        ),
        Err(MigrationError::TransitionIdReuse("tx-freeze-1".to_owned()))
    );
    assert_eq!(restored, snapshot_after_takeover);

    // Even after lease release, the ambiguous CAS retry still reports AlreadyApplied.
    restored
        .release_lease(restored.version(), lease_b.fencing_token)
        .expect("release lease");
    let snapshot_after_release = restored.clone();
    assert_eq!(
        restored.apply(
            Transition::RequestFreeze,
            &TransitionId("tx-freeze-1".to_owned()),
            v0,
            tok0,
            1_000 + TTL_MS + 600,
        ),
        Ok(ApplyOutcome::AlreadyApplied)
    );
    assert_eq!(restored, snapshot_after_release);
}

#[test]
fn offline_replay_terminal_phases_reject_every_transition_and_preserve_state() {
    let switched_wire = serde_json::to_vec(&drive_to_switched()).expect("serialize switched");
    let mut switched: MigrationRecord =
        serde_json::from_slice(&switched_wire).expect("deserialize switched");
    assert!(switched.phase().is_terminal());

    let mut aborted = fresh_record();
    step(&mut aborted, Transition::Abort, "t-abort", 1_100);
    let aborted_wire = serde_json::to_vec(&aborted).expect("serialize aborted");
    let mut aborted: MigrationRecord =
        serde_json::from_slice(&aborted_wire).expect("deserialize aborted");
    assert!(aborted.phase().is_terminal());

    let all_transitions = [
        Transition::RequestFreeze,
        Transition::AcknowledgeFreeze,
        Transition::BeginExport,
        Transition::CompleteExport,
        Transition::CompleteSwitch,
        Transition::Abort,
        Transition::EnterMaintenance,
        Transition::ExitMaintenance,
    ];

    for (rec, expected_phase) in [
        (&mut switched, MigrationPhase::Switched),
        (&mut aborted, MigrationPhase::Aborted),
    ] {
        let before = rec.clone();
        for (idx, tr) in all_transitions.iter().copied().enumerate() {
            let tid = TransitionId(format!("term-{idx}"));
            let err = rec
                .apply(tr, &tid, rec.version(), current_token(rec), 2_000)
                .expect_err("terminal phase must reject every transition");
            assert_eq!(
                err,
                MigrationError::IllegalTransition {
                    phase: expected_phase,
                    transition: tr,
                }
            );
            assert_eq!(*rec, before);
        }
    }

    assert_eq!(
        aborted.reverse_of(
            MigrationId("mig-rev-bad".to_owned()),
            "op-alpha",
            3_000,
            TTL_MS
        ),
        Err(MigrationError::NotSwitched)
    );

    let rev = switched
        .reverse_of(
            MigrationId("mig-rev-ok".to_owned()),
            "op-beta",
            3_000,
            TTL_MS,
        )
        .expect("switched record derives fresh reverse migration");
    assert_eq!(rev.id(), &MigrationId("mig-rev-ok".to_owned()));
    assert_eq!(rev.account(), switched.account());
    assert_eq!(rev.source(), switched.target());
    assert_eq!(rev.target(), switched.source());
    assert_eq!(rev.phase(), MigrationPhase::Pending);
    assert_eq!(rev.version(), 0);
    assert_eq!(rev.routing_epoch(), 0);
    assert!(!rev.freeze_acknowledged());
    assert_eq!(current_token(&rev), 1);

    assert_eq!(
        switched.reverse_of(MigrationId(String::new()), "op-beta", 3_000, TTL_MS),
        Err(MigrationError::EmptyMigrationId)
    );
    assert_eq!(
        switched.reverse_of(MigrationId("mig-rev-zero".to_owned()), "op-beta", 3_000, 0),
        Err(MigrationError::ZeroLeaseTtl)
    );
}

#[test]
fn offline_replay_maintenance_round_trip_restores_exact_pre_pause_phase_and_rejects_nested_pause() {
    let mut base = fresh_record();
    let mut active_states = vec![base.clone()];
    for (tr, id, now) in [
        (Transition::RequestFreeze, "t-1", 1_100),
        (Transition::AcknowledgeFreeze, "t-2", 1_200),
        (Transition::BeginExport, "t-3", 1_300),
        (Transition::CompleteExport, "t-4", 1_400),
    ] {
        step(&mut base, tr, id, now);
        active_states.push(base.clone());
    }

    for state in active_states {
        let orig_phase = state.phase();
        let orig_epoch = state.routing_epoch();
        let orig_ack = state.freeze_acknowledged();

        let mut paused = state.clone();
        step(
            &mut paused,
            Transition::EnterMaintenance,
            "t-enter-maint",
            1_500,
        );
        assert_eq!(paused.phase(), MigrationPhase::Maintenance);
        assert_eq!(paused.routing_epoch(), orig_epoch);
        assert_eq!(paused.freeze_acknowledged(), orig_ack);

        // Round-trip through JSON to verify phase_before_maintenance survives offline replay.
        let wire = serde_json::to_vec(&paused).expect("serialize paused record");
        let mut restored: MigrationRecord =
            serde_json::from_slice(&wire).expect("deserialize paused record");

        // Nested EnterMaintenance must be rejected without mutation.
        let before_nested = restored.clone();
        assert_eq!(
            restored.apply(
                Transition::EnterMaintenance,
                &TransitionId("t-enter-again".to_owned()),
                restored.version(),
                current_token(&restored),
                1_550,
            ),
            Err(MigrationError::IllegalTransition {
                phase: MigrationPhase::Maintenance,
                transition: Transition::EnterMaintenance,
            })
        );
        assert_eq!(restored, before_nested);

        // Abort from Maintenance is allowed and restores source serving.
        let mut aborted_from_maint = restored.clone();
        step(
            &mut aborted_from_maint,
            Transition::Abort,
            "t-abort-maint",
            1_560,
        );
        assert_eq!(aborted_from_maint.phase(), MigrationPhase::Aborted);
        assert_eq!(aborted_from_maint.serving_side(), Some(WriteSide::Source));

        // ExitMaintenance restores the exact pre-pause phase and clears the saved slot.
        step(
            &mut restored,
            Transition::ExitMaintenance,
            "t-exit-maint",
            1_600,
        );
        assert_eq!(restored.phase(), orig_phase);
        assert_eq!(restored.routing_epoch(), orig_epoch);
        assert_eq!(restored.freeze_acknowledged(), orig_ack);

        // A second ExitMaintenance is illegal once resumed.
        assert_eq!(
            restored.apply(
                Transition::ExitMaintenance,
                &TransitionId("t-exit-twice".to_owned()),
                restored.version(),
                current_token(&restored),
                1_650,
            ),
            Err(MigrationError::IllegalTransition {
                phase: orig_phase,
                transition: Transition::ExitMaintenance,
            })
        );
    }
}

#[test]
fn offline_replay_lease_fencing_and_release_boundaries_are_fail_closed() {
    let mut rec = fresh_record();
    let expiry = 1_000 + TTL_MS;
    let tok1 = current_token(&rec);

    // At expiry - 1, the lease is still live: other operator is blocked.
    assert!(rec.lease().expect("lease").is_live(expiry - 1));
    assert!(!rec.lease().expect("lease").is_live(expiry));
    assert_eq!(
        rec.acquire_lease(rec.version(), "op-beta", expiry - 1, TTL_MS),
        Err(MigrationError::LeaseHeld {
            holder: "op-alpha".to_owned(),
            expires_at_ms: expiry,
        })
    );

    // Stale version and zero TTL on acquire_lease fail without mutating state.
    let snap = rec.clone();
    assert_eq!(
        rec.acquire_lease(rec.version() + 1, "op-alpha", expiry - 1, TTL_MS),
        Err(MigrationError::StaleVersion {
            expected: 1,
            actual: 0,
        })
    );
    assert_eq!(
        rec.acquire_lease(rec.version(), "op-alpha", expiry - 1, 0),
        Err(MigrationError::ZeroLeaseTtl)
    );
    assert_eq!(rec, snap);

    // release_lease rejects stale version and wrong fencing token.
    assert_eq!(
        rec.release_lease(rec.version() + 1, tok1),
        Err(MigrationError::StaleVersion {
            expected: 1,
            actual: 0,
        })
    );
    assert_eq!(
        rec.release_lease(rec.version(), tok1 + 99),
        Err(MigrationError::StaleFencingToken)
    );
    assert_eq!(rec, snap);

    // Releasing an already-expired lease with the matching token succeeds, and
    // a second release fails with NoLiveLease.
    assert_eq!(rec.release_lease(rec.version(), tok1), Ok(()));
    assert!(rec.lease().is_none());
    assert_eq!(
        rec.release_lease(rec.version(), tok1),
        Err(MigrationError::NoLiveLease)
    );

    // Saturating expiry at u64::MAX does not wrap around to small timestamps.
    let sat_lease = rec
        .acquire_lease(rec.version(), "op-gamma", u64::MAX - 5, 100)
        .expect("acquire lease near u64::MAX");
    assert_eq!(sat_lease.fencing_token, tok1 + 1);
    assert_eq!(sat_lease.expires_at_ms, u64::MAX);
    assert!(sat_lease.is_live(u64::MAX - 1));
    assert!(!sat_lease.is_live(u64::MAX));
}

#[test]
fn offline_replay_wire_lease_domain_separation_and_clock_skew_saturation() {
    let lease_v1 = Lease {
        holder: "op-alpha".to_owned(),
        fencing_token: 3,
        expires_at_ms: 5_000,
    };
    let lease_v2 = Lease {
        holder: "op-alpha".to_owned(),
        fencing_token: 4,
        expires_at_ms: 5_000,
    };

    let w_ab_c = lease_v1.wire_form(&MigrationId("c".to_owned()), "ab", 2_000);
    let w_a_bc = lease_v1.wire_form(&MigrationId("bc".to_owned()), "a", 2_000);
    assert_eq!(w_ab_c.domain, LeaseDomain::Capability);
    assert!(!w_ab_c.renewable);
    assert_eq!(w_ab_c.max_renew_ttl_ms, 0);
    assert_eq!(w_ab_c.epoch, 3);
    assert_eq!(w_ab_c.granted_ttl_ms, 3_000);

    // Length-prefixed BLAKE3 hashing prevents concatenation collisions.
    assert_ne!(w_ab_c.scope, w_a_bc.scope);
    assert_ne!(w_ab_c.id, w_a_bc.id);

    // Same scope with a newer fencing token keeps scope identical but rotates wire LeaseId.
    let w_next = lease_v2.wire_form(&MigrationId("c".to_owned()), "ab", 2_000);
    assert_eq!(w_ab_c.scope, w_next.scope);
    assert_ne!(w_ab_c.id, w_next.id);
    assert_eq!(w_next.epoch, 4);

    // Clock skew past expiry saturates granted_ttl_ms to 0.
    let w_expired = lease_v1.wire_form(&MigrationId("c".to_owned()), "ab", 9_999);
    assert_eq!(w_expired.granted_ttl_ms, 0);
}

#[test]
fn offline_replay_begin_validates_all_empty_and_identical_inputs() {
    assert_eq!(
        MigrationRecord::begin(
            MigrationId(String::new()),
            "acct-1",
            jurisdiction("eu"),
            jurisdiction("us"),
            "op-a",
            0,
            TTL_MS,
        ),
        Err(MigrationError::EmptyMigrationId)
    );
    assert_eq!(
        MigrationRecord::begin(
            MigrationId("mig-1".to_owned()),
            "",
            jurisdiction("eu"),
            jurisdiction("us"),
            "op-a",
            0,
            TTL_MS,
        ),
        Err(MigrationError::EmptyAccount)
    );
    assert_eq!(
        MigrationRecord::begin(
            MigrationId("mig-1".to_owned()),
            "acct-1",
            jurisdiction(""),
            jurisdiction("us"),
            "op-a",
            0,
            TTL_MS,
        ),
        Err(MigrationError::EmptyJurisdiction)
    );
    assert_eq!(
        MigrationRecord::begin(
            MigrationId("mig-1".to_owned()),
            "acct-1",
            jurisdiction("eu"),
            jurisdiction(""),
            "op-a",
            0,
            TTL_MS,
        ),
        Err(MigrationError::EmptyJurisdiction)
    );
    assert_eq!(
        MigrationRecord::begin(
            MigrationId("mig-1".to_owned()),
            "acct-1",
            jurisdiction("jp"),
            jurisdiction("jp"),
            "op-a",
            0,
            TTL_MS,
        ),
        Err(MigrationError::SameJurisdiction("jp".to_owned()))
    );
    assert_eq!(
        MigrationRecord::begin(
            MigrationId("mig-1".to_owned()),
            "acct-1",
            jurisdiction("eu"),
            jurisdiction("us"),
            "op-a",
            0,
            0,
        ),
        Err(MigrationError::ZeroLeaseTtl)
    );

    // Every non-switched phase rejects reverse_of with NotSwitched.
    let mut rec = fresh_record();
    for (tr, id, now) in [
        (Transition::RequestFreeze, "r-1", 1_100),
        (Transition::AcknowledgeFreeze, "r-2", 1_200),
        (Transition::BeginExport, "r-3", 1_300),
        (Transition::CompleteExport, "r-4", 1_400),
        (Transition::EnterMaintenance, "r-5", 1_500),
        (Transition::Abort, "r-6", 1_600),
    ] {
        assert_eq!(
            rec.reverse_of(MigrationId("rev-x".to_owned()), "op-a", now, TTL_MS),
            Err(MigrationError::NotSwitched)
        );
        step(&mut rec, tr, id, now);
    }
    assert_eq!(
        rec.reverse_of(MigrationId("rev-aborted".to_owned()), "op-a", 1_700, TTL_MS),
        Err(MigrationError::NotSwitched)
    );
}

#[test]
fn offline_replay_serde_rejects_unknown_fields_and_crafted_maintenance_without_saved_phase() {
    let mut rec = fresh_record();
    step(&mut rec, Transition::RequestFreeze, "t-freeze", 1_100);
    let base_val = serde_json::to_value(&rec).expect("serialize MigrationRecord");

    // 1. Unknown top-level field.
    let mut top = base_val.clone();
    top.as_object_mut()
        .expect("top object")
        .insert("smuggled".to_owned(), serde_json::json!(1));
    assert!(serde_json::from_value::<MigrationRecord>(top).is_err());

    // 2. Unknown nested field inside `lease`.
    let mut bad_lease = base_val.clone();
    bad_lease
        .as_object_mut()
        .expect("top object")
        .get_mut("lease")
        .expect("lease field")
        .as_object_mut()
        .expect("lease object")
        .insert("extra_token".to_owned(), serde_json::json!(99));
    assert!(serde_json::from_value::<MigrationRecord>(bad_lease).is_err());

    // 3. Unknown nested field inside `last_transition`.
    let mut bad_last = base_val.clone();
    bad_last
        .as_object_mut()
        .expect("top object")
        .get_mut("last_transition")
        .expect("last_transition field")
        .as_object_mut()
        .expect("last_transition object")
        .insert("bypass".to_owned(), serde_json::json!(true));
    assert!(serde_json::from_value::<MigrationRecord>(bad_last).is_err());

    // 4. Crafted Maintenance record with null `phase_before_maintenance` must
    //    fail closed on ExitMaintenance instead of panicking.
    let mut crafted_maint = base_val;
    let obj = crafted_maint.as_object_mut().expect("top object");
    obj.insert("phase".to_owned(), serde_json::json!("Maintenance"));
    obj.insert(
        "phase_before_maintenance".to_owned(),
        serde_json::Value::Null,
    );
    let mut broken: MigrationRecord =
        serde_json::from_value(crafted_maint).expect("deserialize crafted maintenance");
    let before = broken.clone();
    assert_eq!(
        broken.apply(
            Transition::ExitMaintenance,
            &TransitionId("t-exit-broken".to_owned()),
            broken.version(),
            current_token(&broken),
            1_200,
        ),
        Err(MigrationError::IllegalTransition {
            phase: MigrationPhase::Maintenance,
            transition: Transition::ExitMaintenance,
        })
    );
    assert_eq!(broken, before);
}

#[test]
fn offline_replay_export_gate_and_phase_skip_rejection() {
    let mut rec = fresh_record();

    let illegal_by_step: [(Option<(Transition, &str, u64)>, &[Transition]); 5] = [
        (
            None,
            &[
                Transition::AcknowledgeFreeze,
                Transition::BeginExport,
                Transition::CompleteExport,
                Transition::CompleteSwitch,
                Transition::ExitMaintenance,
            ],
        ),
        (
            Some((Transition::RequestFreeze, "s-freeze", 1_100)),
            &[
                Transition::RequestFreeze,
                Transition::BeginExport,
                Transition::CompleteExport,
                Transition::CompleteSwitch,
                Transition::ExitMaintenance,
            ],
        ),
        (
            Some((Transition::AcknowledgeFreeze, "s-ack", 1_200)),
            &[
                Transition::RequestFreeze,
                Transition::AcknowledgeFreeze,
                Transition::CompleteExport,
                Transition::CompleteSwitch,
                Transition::ExitMaintenance,
            ],
        ),
        (
            Some((Transition::BeginExport, "s-export", 1_300)),
            &[
                Transition::RequestFreeze,
                Transition::AcknowledgeFreeze,
                Transition::BeginExport,
                Transition::CompleteSwitch,
                Transition::ExitMaintenance,
            ],
        ),
        (
            Some((Transition::CompleteExport, "s-copied", 1_400)),
            &[
                Transition::RequestFreeze,
                Transition::AcknowledgeFreeze,
                Transition::BeginExport,
                Transition::CompleteExport,
                Transition::ExitMaintenance,
            ],
        ),
    ];

    for (step_idx, (advance, forbidden)) in illegal_by_step.iter().enumerate() {
        if let Some((tr, id, now)) = *advance {
            step(&mut rec, tr, id, now);
        }
        let phase_now = rec.phase();
        let snap = rec.clone();
        for (f_idx, &bad_tr) in forbidden.iter().enumerate() {
            let err = rec
                .apply(
                    bad_tr,
                    &TransitionId(format!("skip-{step_idx}-{f_idx}")),
                    rec.version(),
                    current_token(&rec),
                    1_450,
                )
                .expect_err("skipped or out-of-order transition must fail");
            assert_eq!(
                err,
                MigrationError::IllegalTransition {
                    phase: phase_now,
                    transition: bad_tr,
                }
            );
            assert_eq!(rec, snap);
        }
    }
}
