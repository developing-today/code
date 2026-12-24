#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::migration_control::{
    MigrationError, MigrationId, MigrationPhase, MigrationRecord, Transition, TransitionId,
    WriteDecision, WriteDeny, WriteSide,
};
use id_core::residency::Jurisdiction;

fn step(rec: &mut MigrationRecord, tr: Transition, id: &str) {
    let v = rec.version();
    let t = rec.lease().unwrap().fencing_token;
    rec.apply(tr, &TransitionId(id.to_owned()), v, t, 2_000)
        .unwrap();
}

#[test]
fn abort_succeeds_before_switch_and_fails_after_switch() {
    let mut rec = MigrationRecord::begin(
        MigrationId(String::from("mig-abort")),
        "acct-1",
        Jurisdiction(String::from("eu")),
        Jurisdiction(String::from("us")),
        "op-a",
        1_000,
        60_000,
    )
    .unwrap();
    step(&mut rec, Transition::RequestFreeze, "f1");
    step(&mut rec, Transition::EnterMaintenance, "m1");
    step(&mut rec, Transition::Abort, "a1");

    assert_eq!(rec.phase(), MigrationPhase::Aborted);
    assert!(rec.phase().is_terminal());
    assert_eq!(rec.serving_side(), Some(WriteSide::Source));
    assert_eq!(
        rec.admit_write(WriteSide::Source, 1),
        WriteDecision::Allowed
    );
    assert_eq!(
        rec.admit_write(WriteSide::Target, 1),
        WriteDecision::Denied(WriteDeny::NotServing)
    );

    // Post-switch Abort is illegal
    let mut switched = MigrationRecord::begin(
        MigrationId(String::from("mig-sw")),
        "acct-2",
        Jurisdiction(String::from("eu")),
        Jurisdiction(String::from("us")),
        "op-a",
        1_000,
        60_000,
    )
    .unwrap();
    for (tr, tid) in [
        (Transition::RequestFreeze, "t1"),
        (Transition::AcknowledgeFreeze, "t2"),
        (Transition::BeginExport, "t3"),
        (Transition::CompleteExport, "t4"),
        (Transition::CompleteSwitch, "t5"),
    ] {
        step(&mut switched, tr, tid);
    }
    let v = switched.version();
    let tok = switched.lease().unwrap().fencing_token;
    assert_eq!(
        switched.apply(
            Transition::Abort,
            &TransitionId(String::from("a2")),
            v,
            tok,
            2_100
        ),
        Err(MigrationError::IllegalTransition {
            phase: MigrationPhase::Switched,
            transition: Transition::Abort,
        })
    );
}
