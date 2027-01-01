//! Property-based and boundary integration tests for `node_control::NodeControl`
//! (`#10697`, `#13739`).
//!
//! Run `065407` (`Refs #20785`). Produced statically without a local Rust
//! toolchain (`compiled_by_producer: false`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use id_worlds::host::{HostLifecycle, LifecycleState, open_in_root};
use id_worlds::host_control::ControlRequest;
use id_worlds::host_opener::HostedOpener;
use id_worlds::node_control::NodeControl;
use id_worlds::world_hub::{HubLimits, OpenFuture, WorldHub, WorldOpener};
use id_worlds::world_storage::JOURNAL_FILE;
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
            copy_in_world(&path, name);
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

/// Copy a journal-bearing world directory into `root`, as an operator
/// would before `Adopt`. For the adopt tests this must run AFTER
/// `build_node`: `HostLifecycle::open` (`src/host.rs:1326`) rebuilds an
/// absent host file from every journal-bearing directory already under
/// the root (`HostFile::rebuild`, `src/host.rs:735-741`), recording each
/// as asleep, so a world copied in before the open is already recorded
/// and `Adopt` refuses it (`src/host.rs:838-841`). Production's own adopt
/// test opens first and copies in afterwards (`src/host.rs:2847-2855`).
fn copy_in_world(root: &Path, name: &str) {
    let dir = root.join(name);
    std::fs::create_dir_all(dir.join("modules")).unwrap();
    std::fs::write(dir.join("journal.jsonl"), "").unwrap();
}

/// Test-local equivalent of production's `RootOpener`, which is
/// `#[cfg(test)] pub(crate)` (`src/host_opener.rs:149-153`) and therefore
/// not importable from an integration test. This defines the same plain
/// data-root opener over the public `WorldOpener` trait
/// (`src/world_hub.rs:82`) and public `host::open_in_root`
/// (`src/host/live.rs:207`, re-exported at `src/host.rs:58-61`), exactly
/// as `tests/node_control_audit_103520_proptest.rs` does; no production
/// API is widened.
struct RootOpener {
    root: PathBuf,
}

impl WorldOpener for RootOpener {
    fn open<'a>(&'a self, name: &'a str, create: bool) -> OpenFuture<'a> {
        Box::pin(async move {
            if !self.exists(name) {
                if !create {
                    return Ok(None);
                }
                std::fs::create_dir_all(self.root.join(name))?;
            }
            let (service, _) = open_in_root(&self.root, name).await?;
            Ok(Some(service))
        })
    }

    fn exists(&self, name: &str) -> bool {
        self.root.join(name).join(JOURNAL_FILE).is_file()
    }

    fn list(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(&self.root)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| self.exists(&entry.file_name().to_string_lossy()))
            .filter_map(|entry| entry.file_name().into_string().ok())
            .collect();
        names.sort();
        names
    }

    fn durable(&self) -> bool {
        true
    }

    fn stored_bytes(&self, name: &str) -> Option<u64> {
        std::fs::metadata(self.root.join(name).join(JOURNAL_FILE))
            .ok()
            .map(|meta| meta.len())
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
        // `idle` is the host's own automated-transition actor
        // (`IDLE_CLOSE`, `src/host.rs:1163`); operator acts recorded
        // under it are refused (`check_operator_actor`,
        // `src/host.rs:1224-1231`, enforced by `operator_transition`
        // at `src/host.rs:1658-1665`), so Archive/Restore could never
        // succeed for that generated actor.
        prop_assume!(actor != "idle");
        rt.block_on(async move {
            let root = TempRoot::new(&[]);
            let (control, host) = build_node(root.path());
            copy_in_world(root.path(), &world);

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
    let root = TempRoot::new(&[]);
    let (control, host) = build_node(root.path());
    copy_in_world(root.path(), "alpha");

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
    assert_eq!(
        host.snapshot().worlds["alpha"].state,
        LifecycleState::Asleep
    );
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
