//! Edge-case property-based tests for `id_worlds::node_control` (Refs #20785).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use ed25519_dalek::SigningKey;
use id_worlds::host::{HostLifecycle, LifecycleState, WakeMode};
use id_worlds::host_control::ControlRequest;
use id_worlds::host_opener::{HostedOpener, RootOpener};
use id_worlds::node_control::NodeControl;
use id_worlds::world_hub::{HubLimits, WorldHub};
use id_worlds::world_session::encode_hex;
use proptest::prelude::*;
use proptest::test_runner::TestCaseError;
use tempfile::TempDir;

fn world_name_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,12}"
}

fn actor_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,12}"
}

fn make_root_with(worlds: &[&str]) -> Result<TempDir, TestCaseError> {
    let root = TempDir::new().map_err(|e| TestCaseError::fail(e.to_string()))?;
    for name in worlds {
        let dir = root.path().join(name);
        std::fs::create_dir_all(dir.join("modules"))
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        std::fs::write(dir.join("journal.jsonl"), "")
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
    }
    Ok(root)
}

fn make_node(
    root: &Path,
    default_world: &str,
    signing_key: Option<SigningKey>,
) -> Result<(NodeControl, Arc<HostLifecycle>), TestCaseError> {
    let host = Arc::new(
        HostLifecycle::open(root).map_err(|e| TestCaseError::fail(e.to_string()))?,
    );
    let opener = Arc::new(HostedOpener::new(
        RootOpener {
            root: root.to_path_buf(),
        },
        Arc::clone(&host),
    ));
    let hub = WorldHub::new(opener, None, default_world, HubLimits::default());
    let control = NodeControl::new(hub, Arc::clone(&host), signing_key);
    Ok((control, host))
}

proptest! {
    #[test]
    fn node_control_debug_redacts_signing_key_and_exposes_root(
        seed in any::<[u8; 32]>(),
        with_key in any::<bool>(),
    ) {
        let root = make_root_with(&["alpha"])?;
        let key_hex = encode_hex(&seed);
        let key = if with_key {
            Some(SigningKey::from_bytes(&seed))
        } else {
            None
        };
        let (control, _host) = make_node(root.path(), "alpha", key)?;
        prop_assert_eq!(control.root(), root.path());
        let dbg = format!("{control:?}");
        prop_assert!(dbg.contains("NodeControl"));
        prop_assert!(dbg.contains(&format!("exports: {with_key}")));
        prop_assert!(!dbg.contains(&key_hex));
    }

    #[test]
    fn node_control_refuses_legacy_migrate_out_and_abort_migration(
        world in world_name_strategy(),
        actor in actor_strategy(),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        rt.block_on(async move {
            let root = make_root_with(&[&world])?;
            let (control, _host) = make_node(root.path(), &world, None)?;

            let out_resp = control
                .handle(ControlRequest::MigrateOut {
                    world: world.clone(),
                    path: PathBuf::from("/tmp/unused.export"),
                    actor: actor.clone(),
                })
                .await;
            prop_assert!(!out_resp.ok);
            prop_assert!(out_resp.body.is_none());
            prop_assert!(out_resp.error.as_deref().is_some_and(|e| e.contains("id host run")));

            let abort_resp = control
                .handle(ControlRequest::AbortMigration { world, actor })
                .await;
            prop_assert!(!abort_resp.ok);
            prop_assert!(abort_resp.body.is_none());
            prop_assert!(abort_resp.error.as_deref().is_some_and(|e| e.contains("id host run")));
            Ok(())
        })?;
    }

    #[test]
    fn node_control_without_signing_key_skips_snapshots_and_refuses_export(
        world in world_name_strategy(),
        now_secs in any::<u64>(),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        rt.block_on(async move {
            let root = make_root_with(&[&world])?;
            let (control, _host) = make_node(root.path(), &world, None)?;

            let snap_run = control.run_due_snapshots(now_secs).await;
            prop_assert!(snap_run.taken.is_empty());
            prop_assert!(snap_run.removed.is_empty());
            prop_assert!(snap_run.failed.is_empty());

            let exp = control
                .handle(ControlRequest::Export {
                    world,
                    path: root.path().join("out.export"),
                })
                .await;
            prop_assert!(!exp.ok);
            prop_assert!(exp.body.is_none());
            prop_assert!(exp.error.is_some());
            Ok(())
        })?;
    }

    #[test]
    fn node_control_lifecycle_transitions_and_settings_invariants(
        world in world_name_strategy(),
        actor in actor_strategy(),
        pinned in any::<bool>(),
        disk_limit in prop::option::of(1_u64..=10_000_000),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        rt.block_on(async move {
            let root = make_root_with(&[&world])?;
            let (control, host) = make_node(root.path(), &world, None)?;

            // Initial state is Asleep; Restore from Asleep must be refused.
            prop_assert_eq!(host.state(&world), Some(LifecycleState::Asleep));
            let bad_restore = control
                .handle(ControlRequest::Restore {
                    world: world.clone(),
                    actor: actor.clone(),
                })
                .await;
            prop_assert!(!bad_restore.ok);

            // SetPinned, SetWake, SetDiskLimit succeed on asleep world.
            let pin_resp = control
                .handle(ControlRequest::SetPinned {
                    world: world.clone(),
                    pinned,
                })
                .await;
            prop_assert!(pin_resp.ok);

            let wake_resp = control
                .handle(ControlRequest::SetWake {
                    world: world.clone(),
                    wake: WakeMode::Operator,
                })
                .await;
            prop_assert!(wake_resp.ok);

            let lim_resp = control
                .handle(ControlRequest::SetDiskLimit {
                    world: world.clone(),
                    bytes: disk_limit,
                })
                .await;
            prop_assert!(lim_resp.ok);

            // Archive -> Archived; second Archive refused; Restore -> Asleep.
            let arch = control
                .handle(ControlRequest::Archive {
                    world: world.clone(),
                    actor: actor.clone(),
                })
                .await;
            prop_assert!(arch.ok);
            prop_assert_eq!(host.state(&world), Some(LifecycleState::Archived));

            let arch_again = control
                .handle(ControlRequest::Archive {
                    world: world.clone(),
                    actor: actor.clone(),
                })
                .await;
            prop_assert!(!arch_again.ok);

            let restored = control
                .handle(ControlRequest::Restore {
                    world: world.clone(),
                    actor,
                })
                .await;
            prop_assert!(restored.ok);
            prop_assert_eq!(host.state(&world), Some(LifecycleState::Asleep));

            let listed = control.handle(ControlRequest::List).await;
            prop_assert!(listed.ok);
            let inspected = control.handle(ControlRequest::Inspect { world }).await;
            prop_assert!(inspected.ok);
            Ok(())
        })?;
    }

    #[test]
    fn node_control_refuses_malformed_source_hex_on_import_and_replica_place(
        bad_source in "[g-z]{1,20}",
        actor in actor_strategy(),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        rt.block_on(async move {
            let root = make_root_with(&["alpha"])?;
            let (control, _host) = make_node(root.path(), "alpha", None)?;

            let imp = control
                .handle(ControlRequest::Import {
                    path: root.path().join("missing.export"),
                    source: bad_source.clone(),
                    actor,
                })
                .await;
            prop_assert!(!imp.ok);
            prop_assert!(imp.body.is_none());
            prop_assert!(imp.error.is_some());

            let rep = control
                .handle(ControlRequest::ReplicaPlace {
                    name: Some("r1".to_owned()),
                    path: root.path().join("missing.export"),
                    source: bad_source,
                    refresh: false,
                })
                .await;
            prop_assert!(!rep.ok);
            prop_assert!(rep.body.is_none());
            prop_assert!(rep.error.is_some());
            Ok(())
        })?;
    }
}
