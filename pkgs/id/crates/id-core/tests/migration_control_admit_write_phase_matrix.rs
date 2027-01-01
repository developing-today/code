#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! ABI drift-audit scope (Run 226, 2026-12-31T15:33:27Z):
//! Audited against `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`, and
//! `pkgs/id/examples/roc-stdio/platform.roc` at `e6ec26c61d3f`.
//! This file is a pure Rust `id-core` migration-control write-admission phase matrix test suite with no FFI exports,
//! host shims, or Roc platform bindings; zero ABI drift found (Refs #20792, Refs #20785).

use id_core::migration_control::{
    MigrationId, MigrationRecord, Transition, TransitionId, WriteDecision, WriteDeny, WriteSide,
};
use id_core::residency::Jurisdiction;

fn step(rec: &mut MigrationRecord, tr: Transition, id: &str) {
    let v = rec.version();
    let t = rec.lease().unwrap().fencing_token;
    rec.apply(tr, &TransitionId(id.to_owned()), v, t, 2_000)
        .unwrap();
}

#[test]
fn admit_write_and_serving_side_enforce_at_most_one_writer() {
    let mut rec = MigrationRecord::begin(
        MigrationId(String::from("mig-mat")),
        "acct-1",
        Jurisdiction(String::from("eu")),
        Jurisdiction(String::from("us")),
        "op-1",
        1_000,
        60_000,
    )
    .unwrap();

    // Pending
    assert_eq!(rec.serving_side(), Some(WriteSide::Source));
    assert_eq!(
        rec.admit_write(WriteSide::Source, 0),
        WriteDecision::Allowed
    );
    assert_eq!(
        rec.admit_write(WriteSide::Target, 0),
        WriteDecision::Denied(WriteDeny::NotServing)
    );

    // Freezing
    step(&mut rec, Transition::RequestFreeze, "t1");
    assert_eq!(rec.serving_side(), None);
    assert_eq!(
        rec.admit_write(WriteSide::Source, 1),
        WriteDecision::Denied(WriteDeny::Frozen)
    );
    assert_eq!(
        rec.admit_write(WriteSide::Target, 1),
        WriteDecision::Denied(WriteDeny::Frozen)
    );

    // Frozen, Exporting, Activating
    for (tr, tid) in [
        (Transition::AcknowledgeFreeze, "t2"),
        (Transition::BeginExport, "t3"),
        (Transition::CompleteExport, "t4"),
    ] {
        step(&mut rec, tr, tid);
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

    // Switched
    step(&mut rec, Transition::CompleteSwitch, "t5");
    assert_eq!(rec.serving_side(), Some(WriteSide::Target));
    assert_eq!(
        rec.admit_write(WriteSide::Source, 2),
        WriteDecision::Denied(WriteDeny::NoLongerServing)
    );
    assert_eq!(
        rec.admit_write(WriteSide::Target, 2),
        WriteDecision::Allowed
    );
}
