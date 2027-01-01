//! Property-based tests for `id_worlds::node_control` (`NodeControl`).
//!
//! Audited source: `pkgs/id/crates/id-worlds/src/node_control.rs`.
//! Covers root/Debug invariants, unknown-world refusals, migration refusal on
//! serving nodes, adopt/inspect/settings/archive/restore lifecycle round-trips,
//! and no-key `run_due_snapshots` no-op guarantees.

#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::path::PathBuf;
use std::sync::Arc;

use id_worlds::host::{HostLifecycle, WakeMode};
use id_worlds::host_control::ControlRequest;
use id_worlds::node_control::NodeControl;
use id_worlds::world::{WorldCore, WorldHandle, WorldLimits};
use id_worlds::world_hub::WorldHub;
use id_worlds::world_session::WorldService;
use id_worlds::world_storage::JOURNAL_FILE;
use id_worlds::world_store::FileJournal;
use proptest::prelude::*;

fn arb_world_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,14}"
}

fn arb_actor() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{1,10}"
}

fn arb_wake_mode() -> impl Strategy<Value = WakeMode> {
    prop_oneof![Just(WakeMode::Connect), Just(WakeMode::Operator)]
}

fn build_control(root: &std::path::Path) -> (NodeControl, Arc<HostLifecycle>) {
    let host = Arc::new(HostLifecycle::open(root).unwrap());
    let core = WorldCore::new("main", WorldLimits::default()).unwrap();
    let handle = WorldHandle::spawn(core);
    let hub = WorldHub::single(WorldService::new(handle, None));
    let ctrl = NodeControl::new(hub, Arc::clone(&host), None);
    (ctrl, host)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    #[test]
    fn node_control_debug_root_and_refusals_for_unknown_worlds(
        world in arb_world_name(),
        actor in arb_actor(),
        pinned in any::<bool>(),
        wake in arb_wake_mode(),
        disk_limit in proptest::option::of(1024u64..10_000_000u64),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let dir = tempfile::tempdir().unwrap();
            let (ctrl, _host) = build_control(dir.path());

            assert_eq!(ctrl.root(), dir.path());
            let dbg = format!("{ctrl:?}");
            assert!(dbg.contains("NodeControl"));
            assert!(dbg.contains("exports: false"));

            let list_resp = ctrl.handle(ControlRequest::List).await;
            assert!(list_resp.ok);
            assert!(list_resp.body.is_some());
            assert!(list_resp.error.is_none());

            let refusals = [
                ControlRequest::Inspect { world: world.clone() },
                ControlRequest::Archive { world: world.clone(), actor: actor.clone() },
                ControlRequest::Restore { world: world.clone(), actor: actor.clone() },
                ControlRequest::SetPinned { world: world.clone(), pinned },
                ControlRequest::SetWake { world: world.clone(), wake },
                ControlRequest::SetDiskLimit { world: world.clone(), bytes: disk_limit },
                ControlRequest::Export {
                    world: world.clone(),
                    path: dir.path().join("export.idexport"),
                },
                ControlRequest::MigrateOut {
                    world: world.clone(),
                    path: PathBuf::from("/tmp/unused.idexport"),
                    actor: actor.clone(),
                },
                ControlRequest::AbortMigration {
                    world: world.clone(),
                    actor: actor.clone(),
                },
            ];

            for req in refusals {
                let resp = ctrl.handle(req).await;
                assert!(!resp.ok);
                assert!(resp.error.is_some());
            }
        });
    }

    #[test]
    fn node_control_adopt_settings_archive_and_restore_roundtrip(
        world in arb_world_name(),
        actor in arb_actor(),
        pinned in any::<bool>(),
        wake in arb_wake_mode(),
        disk_limit in proptest::option::of(4096u64..10_000_000u64),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let dir = tempfile::tempdir().unwrap();
            // Open the host lifecycle BEFORE the world directory exists:
            // HostLifecycle::open rebuilds the host file from journal
            // directories already under the root (src/host.rs:1326,
            // HostFile::rebuild), so a pre-created journal world is
            // already recorded and Adopt would fail as a duplicate
            // (src/host.rs:841). Production's own adopt test opens the
            // lifecycle first and copies the directory in afterwards
            // (src/host.rs:2847).
            let (ctrl, host) = build_control(dir.path());

            let world_dir = dir.path().join(&world);
            let journal_path = world_dir.join(JOURNAL_FILE);
            let (_journal, _) = FileJournal::open(&journal_path, &world).unwrap();

            let adopt = ctrl
                .handle(ControlRequest::Adopt {
                    world: world.clone(),
                    actor: actor.clone(),
                })
                .await;
            assert!(adopt.ok, "adopt should succeed: {:?}", adopt.error);

            let inspect = ctrl
                .handle(ControlRequest::Inspect {
                    world: world.clone(),
                })
                .await;
            assert!(inspect.ok);
            assert!(inspect.body.is_some());

            let set_pin = ctrl
                .handle(ControlRequest::SetPinned {
                    world: world.clone(),
                    pinned,
                })
                .await;
            assert!(set_pin.ok);
            assert_eq!(host.pinned(&world), pinned);

            let set_wake = ctrl
                .handle(ControlRequest::SetWake {
                    world: world.clone(),
                    wake,
                })
                .await;
            assert!(set_wake.ok);

            let set_limit = ctrl
                .handle(ControlRequest::SetDiskLimit {
                    world: world.clone(),
                    bytes: disk_limit,
                })
                .await;
            assert!(set_limit.ok);

            let archived = ctrl
                .handle(ControlRequest::Archive {
                    world: world.clone(),
                    actor: actor.clone(),
                })
                .await;
            assert!(archived.ok);

            let double_archive = ctrl
                .handle(ControlRequest::Archive {
                    world: world.clone(),
                    actor: actor.clone(),
                })
                .await;
            assert!(!double_archive.ok);

            let restored = ctrl
                .handle(ControlRequest::Restore {
                    world: world.clone(),
                    actor: actor.clone(),
                })
                .await;
            assert!(restored.ok);

            let double_restore = ctrl
                .handle(ControlRequest::Restore {
                    world: world.clone(),
                    actor: actor.clone(),
                })
                .await;
            assert!(!double_restore.ok);
        });
    }

    #[test]
    fn node_control_run_due_snapshots_without_signing_key_is_noop(now_secs in any::<u64>()) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let dir = tempfile::tempdir().unwrap();
            let (ctrl, _host) = build_control(dir.path());
            let run = ctrl.run_due_snapshots(now_secs).await;
            assert!(run.is_empty());
            assert!(!run.has_failures());
        });
    }
}
