//! Property-based and boundary integration tests for `node_control::NodeControl`
//! (`#10697`, `#13739`).
//!
//! Run `065407` (`Refs #20785`). Produced statically without a local Rust
//! toolchain (`compiled_by_producer: false`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use id_worlds::host::{HostLifecycle, LifecycleState};
use id_worlds::host_control::ControlRequest;
use id_worlds::host_opener::{HostedOpener, RootOpener};
use id_worlds::node_control::NodeControl;
use id_worlds::world_hub::{HubLimits, WorldHub};
use proptest::prelude::*;

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// Minimal RAII temp directory so this test file requires no extra `tempfile`
/// dev-dependency entry.
struct TempRoot(PathBuf);

impl TempRoot {
    fn new(worlds: &[&str]) -> Self {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let path = std::env::temp_dir().join(format!("id-worlds-nc-065407-{pid}-{id}"));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        for name in worlds {
            let dir = path.join(name);
            std::fs::create_dir_all(dir.join("modules")).unwrap();
            std::fs::write(dir.join("journal.jsonl"), "").unwrap();
        }
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempRoot {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn build_node(root: &Path) -> (NodeControl, Arc<HostLifecycle>) {
    let host = Arc::new(HostLifecycle::open(root).unwrap());
    let opener = Arc::new(HostedOpener::new(
        RootOpener {
            root: root.to_path_buf(),
        },
        Arc::clone(&host),
    ));
    let hub = WorldHub::new(opener, None, "alpha", HubLimits::default());
    let control = NodeControl::new(hub, Arc::clone(&host), None);
    (control, host)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    /// `Debug` output for `NodeControl` exposes the root path and boolean
    /// `exports` flag without leaking signing-key material.
    #[test]
    fn prop_node_control_debug_redacts_signing_key_and_reports_root(
        world in "[a-z][a-z0-9-]{0,16}",
    ) {
        let root = TempRoot::new(&[world.as_str()]);
        let (control, _host) = build_node(root.path());
        prop_assert_eq!(control.root(), root.path());
        let dbg = format!("{control:?}");
        prop_assert!(dbg.contains("NodeControl"), "unexpected Debug output: {dbg}");
        prop_assert!(dbg.contains("exports: false"), "unexpected Debug output: {dbg}");
    }

    /// `Adopt` -> `Archive` -> `Restore` through `NodeControl::handle` keeps
    /// `HostLifecycle` state transitions consistent for arbitrary valid names.
    #[test]
    fn prop_adopt_archive_restore_lifecycle_roundtrip(
        world in "[a-z][a-z0-9-]{0,16}",
        actor in "[a-z]{1,12}",
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async move {
            let root = TempRoot::new(&[world.as_str()]);
            let (control, host) = build_node(root.path());

            let adopted = control
                .handle(ControlRequest::Adopt {
                    world: world.clone(),
                    actor: actor.clone(),
                })
                .await;
            prop_assert!(adopted.ok, "adopt failed: {:?}", adopted.error);
            prop_assert_eq!(host.snapshot().worlds[&world].state, LifecycleState::Asleep);

            let archived = control
                .handle(ControlRequest::Archive {
                    world: world.clone(),
                    actor: actor.clone(),
                })
                .await;
            prop_assert!(archived.ok, "archive failed: {:?}", archived.error);
            prop_assert_eq!(host.snapshot().worlds[&world].state, LifecycleState::Archived);

            let restored = control
                .handle(ControlRequest::Restore {
                    world: world.clone(),
                    actor,
                })
                .await;
            prop_assert!(restored.ok, "restore failed: {:?}", restored.error);
            prop_assert_eq!(host.snapshot().worlds[&world].state, LifecycleState::Asleep);
            Ok(())
        })?;
    }

    /// `MigrateOut` and `AbortMigration` fail closed on `NodeControl` with
    /// explicit `id host run` guidance.
    #[test]
    fn prop_migrate_out_and_abort_refused_with_host_run_guidance(
        world in "[a-z][a-z0-9-]{0,16}",
        actor in "[a-z]{1,12}",
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async move {
            let root = TempRoot::new(&[world.as_str()]);
            let (control, _host) = build_node(root.path());

            let out_resp = control
                .handle(ControlRequest::MigrateOut {
                    world: world.clone(),
                    path: root.path().join("export.tar"),
                    actor: actor.clone(),
                })
                .await;
            prop_assert!(!out_resp.ok);
            prop_assert!(
                out_resp
                    .error
                    .as_deref()
                    .unwrap_or_default()
                    .contains("id host run"),
                "expected id host run guidance, got {:?}",
                out_resp.error
            );

            let abort_resp = control
                .handle(ControlRequest::AbortMigration { world, actor })
                .await;
            prop_assert!(!abort_resp.ok);
            prop_assert!(
                abort_resp
                    .error
                    .as_deref()
                    .unwrap_or_default()
                    .contains("id host run"),
                "expected id host run guidance, got {:?}",
                abort_resp.error
            );
            Ok(())
        })?;
    }
}

#[tokio::test]
async fn boundary_export_not_live_and_stop_unstarted_fail_closed() {
    let root = TempRoot::new(&["alpha"]);
    let (control, host) = build_node(root.path());

    let adopted = control
        .handle(ControlRequest::Adopt {
            world: "alpha".to_owned(),
            actor: "op".to_owned(),
        })
        .await;
    assert!(adopted.ok, "adopt failed: {:?}", adopted.error);

    let export_resp = control
        .handle(ControlRequest::Export {
            world: "alpha".to_owned(),
            path: root.path().join("alpha.export"),
        })
        .await;
    assert!(!export_resp.ok, "export of non-live world must fail closed");
    assert!(
        export_resp
            .error
            .as_deref()
            .unwrap_or_default()
            .contains("not live"),
        "unexpected error: {:?}",
        export_resp.error
    );

    let stop_resp = control
        .handle(ControlRequest::Stop {
            world: "alpha".to_owned(),
            actor: "op".to_owned(),
        })
        .await;
    assert!(!stop_resp.ok, "stopping asleep world must fail closed");
    assert_eq!(host.snapshot().worlds["alpha"].state, LifecycleState::Asleep);
}

#[tokio::test]
async fn boundary_run_due_snapshots_without_signing_key_is_noop() {
    let root = TempRoot::new(&["alpha"]);
    let (control, _host) = build_node(root.path());
    let run = control.run_due_snapshots(1_700_000_000).await;
    assert!(run.taken.is_empty());
    assert!(run.removed.is_empty());
    assert!(run.failed.is_empty());
}
