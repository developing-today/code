//! Integration contract tests for `id_store::vfs_projector` (Batch 78, Refs #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_store::vfs_manifest::EpochKey;
use id_store::vfs_projector::{
    Fold, MAX_CHUNK, MAX_RETRIES, ProjectOutcome, REFERENCE_FORMAT, ReferenceSignal, SignalKind,
};

#[test]
fn projector_constants_and_signal_canonicalization() {
    assert_eq!(REFERENCE_FORMAT, "atlas.vfs-reference/v1");
    assert_eq!(MAX_CHUNK, 1_000);
    assert_eq!(MAX_RETRIES, 8);

    assert_eq!(SignalKind::Assert.token(), "assert");
    assert_eq!(SignalKind::Release.token(), "release");

    let sig = ReferenceSignal {
        namespace: String::from("atlas"),
        tenant_scope: String::from("tenant:b78"),
        epoch: EpochKey::snapshot(1),
        locator: String::from("r2/acct/bkt/file.txt"),
        content_id: String::from("b3:0000"),
        kind: SignalKind::Assert,
        cause: String::from("snapshot-1"),
    };
    let key = sig.outbox_key();
    assert_eq!(key.0, "atlas");
    assert_eq!(key.1, "tenant:b78");
    assert_eq!(sig.canonical(), sig.canonical());
    assert!(sig.to_json().is_object());

    let outcome = ProjectOutcome::default();
    assert_eq!(outcome.folded, 0);
    assert_eq!(outcome.skipped, 0);
    assert_eq!(outcome.signals, 0);
    assert!(outcome.rejected.is_none());
    assert_ne!(Fold::AlreadyFolded, Fold::Applied { signals: 1 });
}
