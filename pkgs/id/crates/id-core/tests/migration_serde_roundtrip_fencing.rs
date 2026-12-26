//! ABI boundary note: pure Rust unit test for `id_core::migration_control`
//! `MigrationRecord` serde round-trip, fencing tokens, and idempotency.
//! Exports no FFI symbols or Roc host shims; host ABI contracts live in
//! `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! and `pkgs/id/examples/roc-stdio/platform.roc`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::migration_control::{
    ApplyOutcome, MigrationId, MigrationRecord, Transition, TransitionId,
};
use id_core::residency::Jurisdiction;

#[test]
fn serde_roundtrip_preserves_fencing_counter_and_idempotency_history() {
    let mut rec = MigrationRecord::begin(
        MigrationId("mig-ser".into()),
        "acct",
        Jurisdiction("eu".into()),
        Jurisdiction("us".into()),
        "op-a",
        100,
        1_000,
    )
    .unwrap();
    let l2 = rec.acquire_lease(0, "op-a", 200, 1_000).unwrap();
    assert_eq!(l2.fencing_token, 2);
    rec.apply(
        Transition::RequestFreeze,
        &TransitionId("t-frz".into()),
        1,
        l2.fencing_token,
        300,
    )
    .unwrap();

    let json = serde_json::to_string(&rec).unwrap();
    let mut restored: MigrationRecord = serde_json::from_str(&json).unwrap();
    assert_eq!(restored, rec);

    // Retrying last transition on restored record still reports AlreadyApplied.
    assert_eq!(
        restored
            .apply(
                Transition::RequestFreeze,
                &TransitionId("t-frz".into()),
                1,
                l2.fencing_token,
                350,
            )
            .unwrap(),
        ApplyOutcome::AlreadyApplied
    );

    // Renewing lease after restore issues token 3 (never reissuing 1 or 2).
    let l3 = restored.acquire_lease(2, "op-a", 400, 1_000).unwrap();
    assert_eq!(l3.fencing_token, 3);
}
