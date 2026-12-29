//! ABI.md drift-audit note (2026-12-27, Refs #20792, Refs #20785):
//! Pure safe Rust integration test covering `MigrationRecord::admit_write`
//! epoch/phase fencing (`WriteSide`, `WriteDecision`, `WriteDeny`) with zero
//! `unsafe`, FFI exports, or Roc host ABI shims. Verified zero drift against
//! `pkgs/id/examples/roc-world/ABI.md` and `pkgs/id/examples/roc-web-wasm/ABI.md`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::migration_control::{
    MigrationId, MigrationRecord, Transition, TransitionId, WriteDecision, WriteDeny, WriteSide,
};
use id_core::residency::Jurisdiction;

#[test]
fn admit_write_enforces_epoch_and_phase_fencing_across_lifecycle() {
    let mut rec = MigrationRecord::begin(
        MigrationId("mig-fence".to_owned()),
        "acct",
        Jurisdiction("eu".to_owned()),
        Jurisdiction("us".to_owned()),
        "op",
        0,
        10_000,
    )
    .unwrap();

    // Pending (epoch 0): Source allowed, Target denied NotServing, stale epoch denied first.
    assert!(rec.admit_write(WriteSide::Source, 0).is_allowed());
    assert_eq!(
        rec.admit_write(WriteSide::Target, 0),
        WriteDecision::Denied(WriteDeny::NotServing)
    );
    assert_eq!(
        rec.admit_write(WriteSide::Source, 1),
        WriteDecision::Denied(WriteDeny::StaleEpoch {
            presented: 1,
            current: 0
        })
    );

    // Freezing (epoch 1): old epoch 0 is StaleEpoch; current epoch 1 is Frozen on both sides.
    rec.apply(
        Transition::RequestFreeze,
        &TransitionId("t0".to_owned()),
        0,
        1,
        10,
    )
    .unwrap();
    assert_eq!(
        rec.admit_write(WriteSide::Source, 0),
        WriteDecision::Denied(WriteDeny::StaleEpoch {
            presented: 0,
            current: 1
        })
    );
    assert_eq!(
        rec.admit_write(WriteSide::Source, 1),
        WriteDecision::Denied(WriteDeny::Frozen)
    );
    assert_eq!(
        rec.admit_write(WriteSide::Target, 1),
        WriteDecision::Denied(WriteDeny::Frozen)
    );

    // Frozen -> Maintenance: both sides denied Maintenance.
    rec.apply(
        Transition::AcknowledgeFreeze,
        &TransitionId("t1".to_owned()),
        1,
        1,
        20,
    )
    .unwrap();
    assert_eq!(
        rec.admit_write(WriteSide::Source, 1),
        WriteDecision::Denied(WriteDeny::Frozen)
    );
    assert_eq!(
        rec.admit_write(WriteSide::Target, 1),
        WriteDecision::Denied(WriteDeny::NotServing)
    );
    rec.apply(
        Transition::EnterMaintenance,
        &TransitionId("t2".to_owned()),
        2,
        1,
        30,
    )
    .unwrap();
    assert_eq!(
        rec.admit_write(WriteSide::Source, 1),
        WriteDecision::Denied(WriteDeny::Maintenance)
    );
    assert_eq!(
        rec.admit_write(WriteSide::Target, 1),
        WriteDecision::Denied(WriteDeny::Maintenance)
    );

    // ExitMaintenance -> Exporting -> Activating -> Switched (epoch 2).
    rec.apply(
        Transition::ExitMaintenance,
        &TransitionId("t3".to_owned()),
        3,
        1,
        40,
    )
    .unwrap();
    rec.apply(
        Transition::BeginExport,
        &TransitionId("t4".to_owned()),
        4,
        1,
        50,
    )
    .unwrap();
    rec.apply(
        Transition::CompleteExport,
        &TransitionId("t5".to_owned()),
        5,
        1,
        60,
    )
    .unwrap();
    rec.apply(
        Transition::CompleteSwitch,
        &TransitionId("t6".to_owned()),
        6,
        1,
        70,
    )
    .unwrap();

    assert_eq!(
        rec.admit_write(WriteSide::Target, 1),
        WriteDecision::Denied(WriteDeny::StaleEpoch {
            presented: 1,
            current: 2
        })
    );
    assert!(rec.admit_write(WriteSide::Target, 2).is_allowed());
    assert_eq!(
        rec.admit_write(WriteSide::Source, 2),
        WriteDecision::Denied(WriteDeny::NoLongerServing)
    );
}
