//! ABI.md drift audit (2026-12-28, base 2f2f8f70af26):
//! Audited against pkgs/id/examples/roc-world/ABI.md and
//! pkgs/id/examples/roc-web-wasm/ABI.md.
//! Pure safe Rust integration tests for id_core::migration_control;
//! zero unsafe, FFI exports, or Roc host ABI shims.
//! Status: zero ABI drift (Refs #20792, Refs #20785).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::migration_control::{
    MigrationId, MigrationRecord, Transition, TransitionId, WriteDecision, WriteDeny, WriteSide,
};
use id_core::residency::Jurisdiction;

#[test]
fn admit_write_and_serving_side_enforce_single_writer_across_all_phases() {
    let mut rec = MigrationRecord::begin(
        MigrationId("mig-w".into()),
        "acct",
        Jurisdiction("eu".into()),
        Jurisdiction("us".into()),
        "op",
        100,
        10_000,
    )
    .unwrap();
    let tok = rec.lease().unwrap().fencing_token;

    // Pending: Source allowed, Target NotServing.
    assert_eq!(rec.serving_side(), Some(WriteSide::Source));
    assert!(rec.admit_write(WriteSide::Source, 0).is_allowed());
    assert_eq!(
        rec.admit_write(WriteSide::Target, 0),
        WriteDecision::Denied(WriteDeny::NotServing)
    );

    // Freezing: neither side allowed.
    let v = rec.version();
    rec.apply(
        Transition::RequestFreeze,
        &TransitionId("t1".into()),
        v,
        tok,
        200,
    )
    .unwrap();
    assert_eq!(rec.serving_side(), None);
    assert_eq!(
        rec.admit_write(WriteSide::Source, 1),
        WriteDecision::Denied(WriteDeny::Frozen)
    );
    assert_eq!(
        rec.admit_write(WriteSide::Target, 1),
        WriteDecision::Denied(WriteDeny::Frozen)
    );

    // Frozen -> Exporting -> Activating: Source Frozen, Target NotServing.
    for (tr, id) in [
        (Transition::AcknowledgeFreeze, "t2"),
        (Transition::BeginExport, "t3"),
        (Transition::CompleteExport, "t4"),
    ] {
        let v = rec.version();
        rec.apply(tr, &TransitionId(id.into()), v, tok, 300)
            .unwrap();
        assert_eq!(rec.serving_side(), None);
        assert_eq!(
            rec.admit_write(WriteSide::Source, 1),
            WriteDecision::Denied(WriteDeny::Frozen)
        );
        assert_eq!(
            rec.admit_write(WriteSide::Target, 1),
            WriteDecision::Denied(WriteDeny::NotServing)
        );
    }

    // Switched: Target allowed, Source NoLongerServing.
    let v = rec.version();
    rec.apply(
        Transition::CompleteSwitch,
        &TransitionId("t5".into()),
        v,
        tok,
        400,
    )
    .unwrap();
    assert_eq!(rec.serving_side(), Some(WriteSide::Target));
    assert!(rec.admit_write(WriteSide::Target, 2).is_allowed());
    assert_eq!(
        rec.admit_write(WriteSide::Source, 2),
        WriteDecision::Denied(WriteDeny::NoLongerServing)
    );
}
