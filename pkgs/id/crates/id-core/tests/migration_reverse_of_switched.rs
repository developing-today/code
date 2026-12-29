//! ABI.md drift audit (2026-12-26T22:30:44Z, base `4bfb00b67fa4`, Refs #20792, Refs #20785):
//! Audited line-by-line against `pkgs/id/examples/roc-world/ABI.md` and
//! `pkgs/id/examples/roc-web-wasm/ABI.md`; pure safe Rust `MigrationRecord::reverse_of`
//! integration test with zero FFI exports, `unsafe` blocks, or Roc host ABI drift.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::migration_control::{
    MigrationError, MigrationId, MigrationPhase, MigrationRecord, Transition, TransitionId,
};
use id_core::residency::Jurisdiction;

#[test]
fn reverse_of_requires_switched_and_swaps_source_and_target() {
    let mut rec = MigrationRecord::begin(
        MigrationId("mig-fwd".into()),
        "acct-9",
        Jurisdiction("eu".into()),
        Jurisdiction("us".into()),
        "op-1",
        100,
        10_000,
    )
    .unwrap();
    let tok = rec.lease().unwrap().fencing_token;

    assert_eq!(
        rec.reverse_of(MigrationId("mig-rev".into()), "op-2", 200, 5_000),
        Err(MigrationError::NotSwitched)
    );

    for (tr, id) in [
        (Transition::RequestFreeze, "t1"),
        (Transition::AcknowledgeFreeze, "t2"),
        (Transition::BeginExport, "t3"),
        (Transition::CompleteExport, "t4"),
        (Transition::CompleteSwitch, "t5"),
    ] {
        let v = rec.version();
        rec.apply(tr, &TransitionId(id.into()), v, tok, 300)
            .unwrap();
    }

    let rev = rec
        .reverse_of(MigrationId("mig-rev".into()), "op-2", 400, 5_000)
        .unwrap();
    assert_eq!(rev.id(), &MigrationId("mig-rev".into()));
    assert_eq!(rev.account(), "acct-9");
    assert_eq!(rev.source(), &Jurisdiction("us".into()));
    assert_eq!(rev.target(), &Jurisdiction("eu".into()));
    assert_eq!(rev.phase(), MigrationPhase::Pending);
    assert_eq!(rev.version(), 0);
    assert_eq!(rev.routing_epoch(), 0);
    assert_eq!(rev.lease().unwrap().holder, "op-2");
}
