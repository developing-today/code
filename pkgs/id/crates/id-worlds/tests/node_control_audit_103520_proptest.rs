#![cfg(unix)]
//! Property-based audit tests for [`id_worlds::node_control::NodeControl`].
//!
//! Exercises `NodeControl` invariants across:
//! - `Debug` signing-key redaction and `root()` accessor fidelity;
//! - Lifecycle state-machine transitions (`Start`, `Stop`, `Archive`,
//!   `Restore`) with `WakeMode::Operator` override, hub open/close alignment,
//!   actor attribution, `Inspect` parity, and `List` census conservation;
//! - `Start` rollback (`undo_start`) when opening a world in the hub fails;
//! - Settings round-trips (`SetPinned`, `SetWake`, `SetDiskLimit`,
//!   `SetSnapshots`, `Snapshots`) and invalid-policy refusal without clobbering;
//! - `Export` and `run_due_snapshots` live-world, signing-key, and cadence
//!   contracts;
//! - Unsupported `MigrateOut` / `AbortMigration` refusals and `ReplicaList` /
//!   `ReplicaStatus` / `ReplicaRemove` contracts on a clean root.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use ed25519_dalek::SigningKey;
use id_worlds::host::{HostLifecycle, LifecycleState, WakeMode, open_in_root};
use id_worlds::host_control::ControlRequest;
use id_worlds::host_opener::HostedOpener;
use id_worlds::host_snapshots::{MIN_SNAPSHOT_INTERVAL_SECS, SnapshotPolicy, list_sets};
use id_worlds::node_control::NodeControl;
use id_worlds::world_hub::{HubLimits, OpenFuture, WorldHub, WorldOpener};
use id_worlds::world_storage::JOURNAL_FILE;
use proptest::prelude::*;
use tempfile::TempDir;

fn to_hex_bytes(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len().saturating_mul(2));
    for &byte in bytes {
        out.push(char::from(DIGITS[usize::from(byte >> 4)]));
        out.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }
    out
}

fn build_rt() -> Result<tokio::runtime::Runtime, TestCaseError> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|err| TestCaseError::fail(format!("tokio runtime build failed: {err}")))
}

fn data_root_with(names: &[&str]) -> Result<TempDir, TestCaseError> {
    let root = TempDir::new()
        .map_err(|err| TestCaseError::fail(format!("tempdir creation failed: {err}")))?;
    for name in names {
        let dir = root.path().join(name);
        std::fs::create_dir_all(dir.join("modules"))
            .map_err(|err| TestCaseError::fail(format!("create_dir_all failed: {err}")))?;
        std::fs::write(dir.join("journal.jsonl"), "")
            .map_err(|err| TestCaseError::fail(format!("journal write failed: {err}")))?;
    }
    Ok(root)
}

/// Local equivalent of production's `#[cfg(test)] pub(crate) RootOpener`
/// (src/host_opener.rs:148-200): production's opener is crate-internal
/// test support, so this stem defines the same opener over the public
/// `WorldOpener` trait and public `host::open_in_root`, exactly as
/// tests/hosted_partition_admission.rs does.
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

fn build_node(
    root: &Path,
    default_world: &str,
    signing_key: Option<SigningKey>,
) -> Result<(NodeControl, WorldHub, Arc<HostLifecycle>), TestCaseError> {
    let host = Arc::new(
        HostLifecycle::open(root)
            .map_err(|err| TestCaseError::fail(format!("HostLifecycle::open failed: {err:#}")))?,
    );
    let opener = Arc::new(HostedOpener::new(
        RootOpener {
            root: root.to_path_buf(),
        },
        Arc::clone(&host),
    ));
    let hub = WorldHub::new(opener, None, default_world, HubLimits::default());
    let control = NodeControl::new(hub.clone(), Arc::clone(&host), signing_key);
    Ok((control, hub, host))
}

#[derive(Clone, Debug)]
enum LifecycleOp {
    Start { world_idx: usize, actor: String },
    Stop { world_idx: usize, actor: String },
    Archive { world_idx: usize, actor: String },
    Restore { world_idx: usize, actor: String },
    SetWake { world_idx: usize, wake: WakeMode },
    SetPinned { world_idx: usize, pinned: bool },
}

fn arb_actor() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,12}"
}

fn arb_slug() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,12}"
}

fn arb_wake_mode() -> impl Strategy<Value = WakeMode> {
    prop_oneof![Just(WakeMode::Connect), Just(WakeMode::Operator)]
}

fn arb_lifecycle_op() -> impl Strategy<Value = LifecycleOp> {
    prop_oneof![
        (0_usize..2_usize, arb_actor())
            .prop_map(|(world_idx, actor)| LifecycleOp::Start { world_idx, actor }),
        (0_usize..2_usize, arb_actor())
            .prop_map(|(world_idx, actor)| LifecycleOp::Stop { world_idx, actor }),
        (0_usize..2_usize, arb_actor())
            .prop_map(|(world_idx, actor)| LifecycleOp::Archive { world_idx, actor }),
        (0_usize..2_usize, arb_actor())
            .prop_map(|(world_idx, actor)| LifecycleOp::Restore { world_idx, actor }),
        (0_usize..2_usize, arb_wake_mode())
            .prop_map(|(world_idx, wake)| LifecycleOp::SetWake { world_idx, wake }),
        (0_usize..2_usize, any::<bool>())
            .prop_map(|(world_idx, pinned)| LifecycleOp::SetPinned { world_idx, pinned }),
    ]
}

fn state_str(state: LifecycleState) -> &'static str {
    match state {
        LifecycleState::Live => "live",
        LifecycleState::Asleep => "asleep",
        LifecycleState::Archived => "archived",
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_debug_redacts_signing_key_and_reports_exports_flag(
        key_bytes in any::<[u8; 32]>(),
    ) {
        let rt = build_rt()?;
        rt.block_on(async move {
            let root = data_root_with(&["alpha"])?;
            let (keyless, _hub_a, _host_a) = build_node(root.path(), "alpha", None)?;
            let signing_key = SigningKey::from_bytes(&key_bytes);
            let (keyed, _hub_b, _host_b) = build_node(root.path(), "alpha", Some(signing_key))?;

            prop_assert_eq!(keyless.root(), root.path());
            prop_assert_eq!(keyed.root(), root.path());

            let dbg_keyless = format!("{keyless:?}");
            let dbg_keyed = format!("{keyed:?}");

            prop_assert!(dbg_keyless.contains("NodeControl"));
            prop_assert!(dbg_keyless.contains("exports: false"));
            prop_assert!(dbg_keyless.contains(".."));

            prop_assert!(dbg_keyed.contains("NodeControl"));
            prop_assert!(dbg_keyed.contains("exports: true"));
            prop_assert!(dbg_keyed.contains(".."));

            let key_hex = to_hex_bytes(&key_bytes);
            prop_assert!(!dbg_keyed.contains(&key_hex));
            Ok(())
        })?;
    }

    #[test]
    fn prop_lifecycle_state_machine_and_census_conservation(
        ops in prop::collection::vec(arb_lifecycle_op(), 1..14),
    ) {
        let rt = build_rt()?;
        rt.block_on(async move {
            let worlds = ["alpha", "beta"];
            let root = data_root_with(&worlds)?;
            let (control, hub, host) = build_node(root.path(), "alpha", None)?;

            let mut model_state = [LifecycleState::Asleep, LifecycleState::Asleep];

            for op in ops {
                match op {
                    LifecycleOp::Start { world_idx, actor } => {
                        let name = worlds[world_idx];
                        let resp = control
                            .handle(ControlRequest::Start {
                                world: name.to_owned(),
                                actor: actor.clone(),
                            })
                            .await;
                        if model_state[world_idx] == LifecycleState::Asleep {
                            prop_assert!(resp.ok, "start from asleep must succeed: {resp:?}");
                            model_state[world_idx] = LifecycleState::Live;
                            prop_assert!(hub.open_service(name).is_some());
                            let body = resp.body.as_ref().ok_or_else(|| {
                                TestCaseError::fail("expected body on successful start")
                            })?;
                            prop_assert_eq!(body["state"].as_str(), Some("live"));
                            let snap = host.snapshot();
                            let last = snap.worlds.get(name).and_then(|r| r.history.last());
                            prop_assert_eq!(last.map(|h| h.actor.as_str()), Some(actor.as_str()));
                        } else {
                            prop_assert!(!resp.ok, "start from non-asleep must refuse: {resp:?}");
                            prop_assert!(resp.error.is_some());
                        }
                    }
                    LifecycleOp::Stop { world_idx, actor } => {
                        let name = worlds[world_idx];
                        let resp = control
                            .handle(ControlRequest::Stop {
                                world: name.to_owned(),
                                actor: actor.clone(),
                            })
                            .await;
                        if model_state[world_idx] == LifecycleState::Live {
                            prop_assert!(resp.ok, "stop from live must succeed: {resp:?}");
                            model_state[world_idx] = LifecycleState::Asleep;
                            prop_assert!(hub.open_service(name).is_none());
                            let body = resp.body.as_ref().ok_or_else(|| {
                                TestCaseError::fail("expected body on successful stop")
                            })?;
                            prop_assert_eq!(body["state"].as_str(), Some("asleep"));
                            let snap = host.snapshot();
                            let last = snap.worlds.get(name).and_then(|r| r.history.last());
                            prop_assert_eq!(last.map(|h| h.actor.as_str()), Some(actor.as_str()));
                        } else {
                            prop_assert!(!resp.ok, "stop from non-live must refuse: {resp:?}");
                            prop_assert!(resp.error.is_some());
                        }
                    }
                    LifecycleOp::Archive { world_idx, actor } => {
                        let name = worlds[world_idx];
                        let resp = control
                            .handle(ControlRequest::Archive {
                                world: name.to_owned(),
                                actor: actor.clone(),
                            })
                            .await;
                        if model_state[world_idx] == LifecycleState::Asleep {
                            prop_assert!(resp.ok, "archive from asleep must succeed: {resp:?}");
                            model_state[world_idx] = LifecycleState::Archived;
                            let body = resp.body.as_ref().ok_or_else(|| {
                                TestCaseError::fail("expected body on successful archive")
                            })?;
                            prop_assert_eq!(body["state"].as_str(), Some("archived"));
                            prop_assert!(hub.lease(Some(name), None).await.is_err());
                        } else {
                            prop_assert!(!resp.ok, "archive from non-asleep must refuse: {resp:?}");
                            prop_assert!(resp.error.is_some());
                        }
                    }
                    LifecycleOp::Restore { world_idx, actor } => {
                        let name = worlds[world_idx];
                        let resp = control
                            .handle(ControlRequest::Restore {
                                world: name.to_owned(),
                                actor: actor.clone(),
                            })
                            .await;
                        if model_state[world_idx] == LifecycleState::Archived {
                            prop_assert!(resp.ok, "restore from archived must succeed: {resp:?}");
                            model_state[world_idx] = LifecycleState::Asleep;
                            let body = resp.body.as_ref().ok_or_else(|| {
                                TestCaseError::fail("expected body on successful restore")
                            })?;
                            prop_assert_eq!(body["state"].as_str(), Some("asleep"));
                        } else {
                            prop_assert!(
                                !resp.ok,
                                "restore from non-archived must refuse: {resp:?}"
                            );
                            prop_assert!(resp.error.is_some());
                        }
                    }
                    LifecycleOp::SetWake { world_idx, wake } => {
                        let name = worlds[world_idx];
                        let resp = control
                            .handle(ControlRequest::SetWake {
                                world: name.to_owned(),
                                wake,
                            })
                            .await;
                        prop_assert!(resp.ok, "set_wake must succeed: {resp:?}");
                    }
                    LifecycleOp::SetPinned { world_idx, pinned } => {
                        let name = worlds[world_idx];
                        let resp = control
                            .handle(ControlRequest::SetPinned {
                                world: name.to_owned(),
                                pinned,
                            })
                            .await;
                        prop_assert!(resp.ok, "set_pinned must succeed: {resp:?}");
                        prop_assert_eq!(host.pinned(name), pinned);
                    }
                }

                // Verify host state and Inspect parity for every world.
                for (idx, name) in worlds.iter().enumerate() {
                    prop_assert_eq!(host.state(name), Some(model_state[idx]));
                    let inspected = control
                        .handle(ControlRequest::Inspect {
                            world: (*name).to_owned(),
                        })
                        .await;
                    prop_assert!(inspected.ok, "inspect must succeed: {inspected:?}");
                    let body = inspected.body.as_ref().ok_or_else(|| {
                        TestCaseError::fail("expected body on inspect")
                    })?;
                    prop_assert_eq!(body["state"].as_str(), Some(state_str(model_state[idx])));
                }

                // Verify List census conservation across states.
                let listed = control.handle(ControlRequest::List).await;
                prop_assert!(listed.ok, "list must succeed: {listed:?}");
                let body = listed
                    .body
                    .as_ref()
                    .ok_or_else(|| TestCaseError::fail("expected body on list"))?;
                let live_n = body["live"]["worlds"].as_u64().unwrap_or(0);
                let asleep_n = body["asleep"]["worlds"].as_u64().unwrap_or(0);
                let archived_n = body["archived"]["worlds"].as_u64().unwrap_or(0);
                let expected_live = u64::try_from(
                    model_state
                        .iter()
                        .filter(|&&s| s == LifecycleState::Live)
                        .count(),
                )
                .map_err(|err| TestCaseError::fail(format!("count conversion failed: {err}")))?;
                let expected_asleep = u64::try_from(
                    model_state
                        .iter()
                        .filter(|&&s| s == LifecycleState::Asleep)
                        .count(),
                )
                .map_err(|err| TestCaseError::fail(format!("count conversion failed: {err}")))?;
                let expected_archived = u64::try_from(
                    model_state
                        .iter()
                        .filter(|&&s| s == LifecycleState::Archived)
                        .count(),
                )
                .map_err(|err| TestCaseError::fail(format!("count conversion failed: {err}")))?;

                prop_assert_eq!(live_n, expected_live);
                prop_assert_eq!(asleep_n, expected_asleep);
                prop_assert_eq!(archived_n, expected_archived);
                prop_assert_eq!(
                    live_n.saturating_add(asleep_n).saturating_add(archived_n),
                    2
                );
            }
            Ok(())
        })?;
    }

    #[test]
    fn prop_start_rolls_back_to_asleep_when_hub_open_fails(
        actor in arb_actor(),
    ) {
        let rt = build_rt()?;
        rt.block_on(async move {
            let root = data_root_with(&["broken"])?;
            let (control, hub, host) = build_node(root.path(), "broken", None)?;
            prop_assert_eq!(host.state("broken"), Some(LifecycleState::Asleep));

            // Remove the world directory after HostLifecycle::open registered it,
            // so operator_transition(Asleep -> Live) succeeds but hub.lease fails.
            std::fs::remove_dir_all(root.path().join("broken"))
                .map_err(|err| TestCaseError::fail(format!("remove_dir_all failed: {err}")))?;

            let resp = control
                .handle(ControlRequest::Start {
                    world: "broken".to_owned(),
                    actor,
                })
                .await;
            prop_assert!(!resp.ok, "start must fail when world dir is missing: {resp:?}");
            let err_msg = resp.error.as_deref().unwrap_or("");
            prop_assert!(err_msg.contains("starting world"));
            prop_assert_eq!(
                host.state("broken"),
                Some(LifecycleState::Asleep),
                "undo_start must roll back recorded state to Asleep"
            );
            prop_assert!(hub.open_service("broken").is_none());
            Ok(())
        })?;
    }

    #[test]
    fn prop_settings_and_snapshot_policy_validation_roundtrip(
        pinned in any::<bool>(),
        wake in arb_wake_mode(),
        disk_limit in proptest::option::of(1_u64..10_000_000_000_u64),
        every_secs in MIN_SNAPSHOT_INTERVAL_SECS..=86_400_u64,
        keep in 1_u32..=12_u32,
        max_age_secs in proptest::option::of(1_u64..=604_800_u64),
        bad_cadence in 1_u64..MIN_SNAPSHOT_INTERVAL_SECS,
    ) {
        let rt = build_rt()?;
        rt.block_on(async move {
            let root = data_root_with(&["alpha"])?;
            let (control, _hub, host) = build_node(root.path(), "alpha", None)?;

            let pin_resp = control
                .handle(ControlRequest::SetPinned {
                    world: "alpha".to_owned(),
                    pinned,
                })
                .await;
            prop_assert!(pin_resp.ok, "{pin_resp:?}");
            let pin_body = pin_resp
                .body
                .as_ref()
                .ok_or_else(|| TestCaseError::fail("missing set_pinned body"))?;
            prop_assert_eq!(pin_body["pinned"].as_bool(), Some(pinned));

            let wake_resp = control
                .handle(ControlRequest::SetWake {
                    world: "alpha".to_owned(),
                    wake,
                })
                .await;
            prop_assert!(wake_resp.ok, "{wake_resp:?}");

            let limit_resp = control
                .handle(ControlRequest::SetDiskLimit {
                    world: "alpha".to_owned(),
                    bytes: disk_limit,
                })
                .await;
            prop_assert!(limit_resp.ok, "{limit_resp:?}");
            let limit_body = limit_resp
                .body
                .as_ref()
                .ok_or_else(|| TestCaseError::fail("missing set_disk_limit body"))?;
            prop_assert_eq!(limit_body["disk_limit_bytes"].as_u64(), disk_limit);

            let valid_policy = SnapshotPolicy {
                every_secs,
                keep,
                max_age_secs,
            };
            let snap_resp = control
                .handle(ControlRequest::SetSnapshots {
                    world: Some("alpha".to_owned()),
                    policy: Some(valid_policy),
                })
                .await;
            prop_assert!(snap_resp.ok, "{snap_resp:?}");
            prop_assert_eq!(host.snapshot().snapshot_policy("alpha"), valid_policy);

            // Invalid policies (keep == 0, cadence below MIN_SNAPSHOT_INTERVAL_SECS, max_age_secs == Some(0))
            // must be refused without clobbering the valid policy.
            let invalid_policies = [
                SnapshotPolicy {
                    keep: 0,
                    ..valid_policy
                },
                SnapshotPolicy {
                    every_secs: bad_cadence,
                    ..valid_policy
                },
                SnapshotPolicy {
                    max_age_secs: Some(0),
                    ..valid_policy
                },
            ];
            for bad in invalid_policies {
                let refused = control
                    .handle(ControlRequest::SetSnapshots {
                        world: Some("alpha".to_owned()),
                        policy: Some(bad),
                    })
                    .await;
                prop_assert!(!refused.ok, "invalid policy must refuse: {bad:?}");
                prop_assert_eq!(host.snapshot().snapshot_policy("alpha"), valid_policy);
            }

            let query_resp = control
                .handle(ControlRequest::Snapshots {
                    world: Some("alpha".to_owned()),
                })
                .await;
            prop_assert!(query_resp.ok, "{query_resp:?}");
            Ok(())
        })?;
    }

    #[test]
    fn prop_export_and_due_snapshots_enforce_live_key_and_cadence_guards(
        key_bytes in any::<[u8; 32]>(),
        now_secs in 10_000_u64..1_000_000_u64,
        cadence_secs in 600_u64..7_200_u64,
        within_offset in 0_u64..599_u64,
    ) {
        let rt = build_rt()?;
        rt.block_on(async move {
            let root = data_root_with(&["alpha", "beta"])?;
            let (keyless, hub, host) = build_node(root.path(), "alpha", None)?;
            let keyed = NodeControl::new(
                hub,
                Arc::clone(&host),
                Some(SigningKey::from_bytes(&key_bytes)),
            );

            let export_path = root.path().join("alpha.idexport");
            // Asleep export is refused even with a key and writes no file.
            let asleep_exp = keyed
                .handle(ControlRequest::Export {
                    world: "alpha".to_owned(),
                    path: export_path.clone(),
                })
                .await;
            prop_assert!(!asleep_exp.ok);
            prop_assert!(asleep_exp.error.as_deref().unwrap_or("").contains("not live"));
            prop_assert!(!export_path.exists());

            // Configure snapshot policy before starting alpha; beta stays asleep.
            let policy = SnapshotPolicy {
                every_secs: cadence_secs,
                keep: 2,
                max_age_secs: None,
            };
            let set_pol = keyed
                .handle(ControlRequest::SetSnapshots {
                    world: None,
                    policy: Some(policy),
                })
                .await;
            prop_assert!(set_pol.ok, "{set_pol:?}");

            // All worlds asleep => run_due_snapshots is empty even when keyed.
            prop_assert!(keyed.run_due_snapshots(now_secs).await.is_empty());

            // Start alpha.
            let started = keyed
                .handle(ControlRequest::Start {
                    world: "alpha".to_owned(),
                    actor: "op".to_owned(),
                })
                .await;
            prop_assert!(started.ok, "{started:?}");

            // Keyless export of a live world is refused without writing a file.
            let keyless_exp = keyless
                .handle(ControlRequest::Export {
                    world: "alpha".to_owned(),
                    path: export_path.clone(),
                })
                .await;
            prop_assert!(!keyless_exp.ok);
            prop_assert!(
                keyless_exp
                    .error
                    .as_deref()
                    .unwrap_or("")
                    .contains("signing key")
            );
            prop_assert!(!export_path.exists());

            // Keyed export of a live world succeeds and writes the archive file.
            let ok_exp = keyed
                .handle(ControlRequest::Export {
                    world: "alpha".to_owned(),
                    path: export_path.clone(),
                })
                .await;
            prop_assert!(ok_exp.ok, "keyed export of live world must succeed: {ok_exp:?}");
            prop_assert!(export_path.exists());

            // Keyless run_due_snapshots takes nothing even with a live world.
            prop_assert!(keyless.run_due_snapshots(now_secs).await.is_empty());

            // Keyed run_due_snapshots takes only live alpha (never asleep beta).
            let run = keyed.run_due_snapshots(now_secs).await;
            prop_assert!(run.failed.is_empty(), "{:?}", run.failed);
            prop_assert_eq!(run.taken.len(), 1);
            prop_assert_eq!(run.taken[0].world.as_str(), "alpha");

            // Inside cadence window, another tick takes nothing.
            let again = keyed
                .run_due_snapshots(now_secs.saturating_add(within_offset))
                .await;
            prop_assert!(again.is_empty());

            let snapshot_root = host.snapshot().snapshot_root(root.path());
            let sets = list_sets(&snapshot_root, "alpha")
                .map_err(|err| TestCaseError::fail(format!("list_sets failed: {err:#}")))?;
            prop_assert_eq!(sets.len(), 1);
            Ok(())
        })?;
    }

    #[test]
    fn prop_unsupported_migration_and_replica_unknown_refusals(
        world in arb_slug(),
        actor in arb_actor(),
        replica in arb_slug(),
    ) {
        let rt = build_rt()?;
        rt.block_on(async move {
            let root = data_root_with(&["alpha"])?;
            let (control, _hub, host) = build_node(root.path(), "alpha", None)?;

            let mig_out = control
                .handle(ControlRequest::MigrateOut {
                    world: world.clone(),
                    path: root.path().join("mig.idexport"),
                    actor: actor.clone(),
                })
                .await;
            prop_assert!(!mig_out.ok);
            prop_assert!(
                mig_out
                    .error
                    .as_deref()
                    .unwrap_or("")
                    .contains("not served by")
            );

            let abort_mig = control
                .handle(ControlRequest::AbortMigration { world, actor })
                .await;
            prop_assert!(!abort_mig.ok);
            prop_assert!(
                abort_mig
                    .error
                    .as_deref()
                    .unwrap_or("")
                    .contains("not served by")
            );

            let rep_list = control.handle(ControlRequest::ReplicaList).await;
            prop_assert!(rep_list.ok, "replica_list on clean root must succeed: {rep_list:?}");

            let rep_status = control
                .handle(ControlRequest::ReplicaStatus {
                    name: replica.clone(),
                    writer_entries: None,
                    writer_sequence: None,
                })
                .await;
            prop_assert!(!rep_status.ok);
            prop_assert!(rep_status.error.is_some());

            let rep_remove = control
                .handle(ControlRequest::ReplicaRemove { name: replica })
                .await;
            prop_assert!(!rep_remove.ok);
            prop_assert!(rep_remove.error.is_some());

            // None of these refusals mutate existing host lifecycle state.
            prop_assert_eq!(host.state("alpha"), Some(LifecycleState::Asleep));
            Ok(())
        })?;
    }
}
