//! CLI command handlers for `id backup`, `id restore`, and `id instance`
//! (`#22035`, `#22304`, `#18437`).
//!
//! Uses [`id_store::node_backup`] and [`id_store::instance_persistence`]
//! exclusively — zero direct `redb` dependency in `id-cli`, preserving the
//! `--no-default-features` (`plain`) build profile.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use id_core::game_persistence::InstancePersistencePolicy;
use id_store::instance_persistence::{DEFAULT_GAME_PERSISTENCE_FILE_NAME, GamePersistenceStore};
use id_store::node_backup::{
    NodeBackupOptions, NodeRestoreOptions, create_node_backup, restore_node_backup,
    verify_node_backup, verify_node_backup_with_bagit,
};
use id_worlds::instance_persistence::HostedBackupSyncClient;
use serde_json::json;

use crate::cli::backup::{BackupCommand, InstanceCommand, RestoreArgs};

fn now_unix_ms() -> u64 {
    let dur = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    u64::try_from(dur.as_millis()).unwrap_or(u64::MAX)
}

fn parse_policy_name(raw: &str, reason: &str) -> Result<InstancePersistencePolicy> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "ephemeral" => Ok(InstancePersistencePolicy::default_ephemeral()),
        "autosaved" | "auto_saved" | "auto-saved" => {
            Ok(InstancePersistencePolicy::default_autosaved())
        }
        "pinned" | "pinned_permanent" | "pinned-permanent" | "permanent" => {
            Ok(InstancePersistencePolicy::PinnedPermanent {
                pin_reason: reason.to_owned(),
                pinned_by: [0x01_u8; 32],
                preserve_full_replay: true,
                preserve_all_checkpoints: true,
                replicate_to_hosted: true,
            })
        }
        other => bail!(
            "unknown persistence policy `{other}`; expected ephemeral|autosaved|pinned_permanent"
        ),
    }
}

fn open_gp_store(data_dir: &Path) -> Result<GamePersistenceStore> {
    let db_path = data_dir.join(DEFAULT_GAME_PERSISTENCE_FILE_NAME);
    GamePersistenceStore::open(&db_path).with_context(|| format!("open {}", db_path.display()))
}

/// Dispatch `id backup {create, verify, restore, push, pull}` (`#22035`).
pub async fn cmd_backup(command: BackupCommand) -> Result<()> {
    match command {
        BackupCommand::Create {
            output,
            data_dir,
            node_id,
            backup_id,
            bagit_dir,
            json,
        } => {
            let mut opts = NodeBackupOptions::new(node_id, now_unix_ms());
            opts.backup_id = backup_id;
            opts.write_bagit_dir = bagit_dir;
            let summary = create_node_backup(&data_dir, &output, &opts)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&summary)?);
            } else {
                println!(
                    "backup created id={} entries={} bytes={} blake3={} path={}",
                    summary.backup_id,
                    summary.entry_count,
                    summary.archive_bytes,
                    summary.archive_blake3,
                    summary.archive_path.display()
                );
            }
            Ok(())
        }
        BackupCommand::Verify {
            archive,
            bagit_dir,
            json,
        } => {
            let verification = match bagit_dir {
                Some(bag_dir) => verify_node_backup_with_bagit(&archive, &bag_dir)?,
                None => verify_node_backup(&archive)?,
            };
            if json {
                println!("{}", serde_json::to_string_pretty(&verification)?);
            } else {
                println!(
                    "backup verified id={} node={} entries={} bytes={} blake3={}",
                    verification.manifest.backup_id,
                    verification.manifest.node_id,
                    verification.manifest.entries.len(),
                    verification.archive_bytes,
                    verification.archive_blake3
                );
            }
            Ok(())
        }
        BackupCommand::Restore(args) => cmd_restore(&args),
        BackupCommand::Push {
            archive,
            url,
            token,
            json,
        } => {
            let client = HostedBackupSyncClient::new(&url, token)?;
            let receipt = client
                .push_backup(&archive, None, None, now_unix_ms())
                .await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&receipt)?);
            } else {
                println!(
                    "backup pushed id={} bytes={} blake3={} url={}",
                    receipt.backup_id,
                    receipt.archive_bytes,
                    receipt.archive_blake3,
                    client.base_url()
                );
            }
            Ok(())
        }
        BackupCommand::Pull {
            backup_id,
            output,
            url,
            expected_blake3,
            token,
            json,
        } => {
            let client = HostedBackupSyncClient::new(&url, token)?;
            let receipt = client
                .pull_backup(&backup_id, &output, expected_blake3.as_deref())
                .await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&receipt)?);
            } else {
                println!(
                    "backup pulled id={} bytes={} blake3={} path={}",
                    receipt.backup_id,
                    receipt.verification.archive_bytes,
                    receipt.verification.archive_blake3,
                    receipt.output_path.display()
                );
            }
            Ok(())
        }
    }
}

/// Dispatch `id restore <archive> --target <dir> [--dry-run]` (`#22035`).
pub fn cmd_restore(args: &RestoreArgs) -> Result<()> {
    if args.dry_run {
        let verification = match &args.bagit_dir {
            Some(bag_dir) => verify_node_backup_with_bagit(&args.archive, bag_dir)?,
            None => verify_node_backup(&args.archive)?,
        };
        let target_exists = match std::fs::symlink_metadata(&args.target) {
            Ok(meta) => {
                if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
                    bail!(
                        "restore target is not a regular directory: {}",
                        args.target.display()
                    );
                }
                let is_non_empty = std::fs::read_dir(&args.target)?.next().is_some();
                if is_non_empty && !args.allow_overwrite {
                    bail!(
                        "restore target directory is not empty (pass --allow-overwrite to replace): {}",
                        args.target.display()
                    );
                }
                true
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => false,
            Err(err) => return Err(err.into()),
        };

        if args.json {
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "dry_run": true,
                    "ok": true,
                    "backup_id": verification.manifest.backup_id,
                    "node_id": verification.manifest.node_id,
                    "manifest_digest": verification.manifest.manifest_digest,
                    "archive_blake3": verification.archive_blake3,
                    "archive_bytes": verification.archive_bytes,
                    "entries_count": verification.manifest.entries.len(),
                    "target_root": args.target,
                    "target_exists": target_exists,
                    "allow_overwrite": args.allow_overwrite,
                    "no_auto_pin": args.no_auto_pin,
                    "bagit_verified": verification.bagit_report.is_some(),
                }))?
            );
        } else {
            println!(
                "backup restore dry-run ok id={} entries={} bytes={} blake3={} target={} (untouched)",
                verification.manifest.backup_id,
                verification.manifest.entries.len(),
                verification.archive_bytes,
                verification.archive_blake3,
                args.target.display()
            );
        }
        return Ok(());
    }

    if let Some(bag_dir) = &args.bagit_dir {
        let _ = verify_node_backup_with_bagit(&args.archive, bag_dir)?;
    }

    let opts = NodeRestoreOptions {
        allow_overwrite: args.allow_overwrite,
        no_auto_pin: args.no_auto_pin,
        restore_mono_ms: now_unix_ms().max(1),
        ..NodeRestoreOptions::default()
    };
    let summary = restore_node_backup(&args.archive, &args.target, &opts)?;
    if args.json {
        println!("{}", serde_json::to_string_pretty(&summary)?);
    } else {
        println!(
            "backup restored id={} entries={} stores_verified={} demoted_pins={} target={}",
            summary.backup_id,
            summary.restored_entries,
            summary.stores_verified,
            summary.pinned_instances_demoted_to_autosaved,
            summary.target_root.display()
        );
    }
    Ok(())
}

/// Dispatch `id instance {list, policy, autosave, replay}`.
pub fn cmd_instance(command: InstanceCommand) -> Result<()> {
    match command {
        InstanceCommand::List { data_dir, json } => {
            let store = open_gp_store(&data_dir)?;
            let instances = store.list_instances()?;
            if json {
                println!("{}", serde_json::to_string_pretty(&instances)?);
            } else {
                println!("instances count={}", instances.len());
                for inst in &instances {
                    println!(
                        "  {} app={} world={} policy={} epoch={} autosave_seq={}",
                        inst.instance_id,
                        inst.app_id,
                        inst.world_id,
                        inst.policy.kind_str(),
                        inst.write_lease_epoch,
                        inst.latest_autosave_seq
                    );
                }
            }
            Ok(())
        }
        InstanceCommand::Policy {
            instance_id,
            data_dir,
            set,
            reason,
            allow_demotion,
            json,
        } => {
            let store = open_gp_store(&data_dir)?;
            if let Some(target_policy) = set {
                let reason_text = reason.unwrap_or_default();
                let policy = parse_policy_name(&target_policy, &reason_text)?;
                let (updated, transition) = store.transition_policy(
                    &instance_id,
                    policy,
                    reason_text,
                    [0x01_u8; 32],
                    allow_demotion,
                    now_unix_ms().max(1),
                )?;
                if json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&json!({
                            "instance": updated,
                            "transition": transition,
                        }))?
                    );
                } else {
                    println!(
                        "instance policy updated id={} policy={} seq={}",
                        updated.instance_id,
                        updated.policy.kind_str(),
                        transition.seq
                    );
                }
            } else {
                let inst = store
                    .get_instance(&instance_id)?
                    .with_context(|| format!("instance `{instance_id}` not found"))?;
                let history = store.policy_history(&instance_id)?;
                if json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&json!({
                            "instance": inst,
                            "history": history,
                        }))?
                    );
                } else {
                    println!(
                        "instance id={} policy={} transitions={}",
                        inst.instance_id,
                        inst.policy.kind_str(),
                        history.len()
                    );
                }
            }
            Ok(())
        }
        InstanceCommand::Autosave {
            instance_id,
            data_dir,
            latest,
            json,
        } => {
            let store = open_gp_store(&data_dir)?;
            if latest {
                let Some((cp, payload)) = store.latest_autosave(&instance_id)? else {
                    bail!("no autosaves recorded for instance `{instance_id}`");
                };
                if json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&json!({
                            "checkpoint": cp,
                            "payload_bytes": payload.len(),
                        }))?
                    );
                } else {
                    println!(
                        "autosave latest id={} seq={} tick={} epoch={} bytes={}",
                        cp.instance_id,
                        cp.seq,
                        cp.tick,
                        cp.write_lease_epoch,
                        payload.len()
                    );
                }
            } else {
                let checkpoints = store.list_autosaves(&instance_id)?;
                if json {
                    println!("{}", serde_json::to_string_pretty(&checkpoints)?);
                } else {
                    println!("autosaves id={} count={}", instance_id, checkpoints.len());
                    for cp in &checkpoints {
                        println!(
                            "  seq={} tick={} epoch={} milestone={}",
                            cp.seq, cp.tick, cp.write_lease_epoch, cp.milestone
                        );
                    }
                }
            }
            Ok(())
        }
        InstanceCommand::Replay {
            instance_id,
            data_dir,
            verify,
            seek_seq,
            seek_tick,
            json,
        } => {
            let store = open_gp_store(&data_dir)?;
            let verification = if verify {
                Some(store.verify_replay(&instance_id)?)
            } else {
                None
            };
            let seek_plan = if let Some(seq) = seek_seq {
                Some(store.seek_replay_by_seq(&instance_id, seq)?)
            } else if let Some(tick) = seek_tick {
                Some(store.seek_replay_by_tick(&instance_id, tick)?)
            } else {
                None
            };
            let frames = store.list_replay_frames(&instance_id)?;
            let segments = store.list_replay_segments(&instance_id)?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "instance_id": instance_id,
                        "frame_count": frames.len(),
                        "segment_count": segments.len(),
                        "verification": verification,
                        "seek_plan": seek_plan,
                    }))?
                );
            } else {
                println!(
                    "replay id={} frames={} segments={} verified={}",
                    instance_id,
                    frames.len(),
                    segments.len(),
                    verification.is_some()
                );
            }
            Ok(())
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use id_core::game_persistence::{ReplayFrame, ReplayHeader};

    use super::*;

    #[tokio::test]
    async fn backup_create_verify_restore_and_instance_commands_succeed_end_to_end() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src");
        std::fs::create_dir_all(&src).unwrap();

        let store = open_gp_store(&src).unwrap();
        store
            .create_instance(
                "cli-game-1",
                "chess",
                "world-cli",
                InstancePersistencePolicy::default_autosaved(),
                1,
                100,
            )
            .unwrap();
        store
            .put_autosave("cli-game-1", 5, 1, 1, b"cli-state-1", true, 200, Some(1))
            .unwrap();
        let init = b"init";
        store
            .init_replay(
                &ReplayHeader {
                    instance_id: "cli-game-1".into(),
                    app_id: "chess".into(),
                    app_version: "1.0.0".into(),
                    world_id: "world-cli".into(),
                    initial_seed: 1,
                    initial_state_blake3: *blake3::hash(init).as_bytes(),
                    players: vec!["alice".into()],
                    started_at_mono_ms: 100,
                    keyframe_interval: 1,
                },
                Some(init),
            )
            .unwrap();
        let st = b"f0";
        let d = *blake3::hash(st).as_bytes();
        store
            .append_replay_frame(
                "cli-game-1",
                ReplayFrame {
                    seq: 0,
                    tick: 1,
                    recorded_at_mono_ms: 150,
                    actor_id: "alice".into(),
                    action_json: "{}".into(),
                    post_state_blake3: d,
                    keyframe_blob_id: Some(d),
                },
                Some(st),
            )
            .unwrap();
        store.seal_replay_segment("cli-game-1", None).unwrap();
        drop(store);

        let archive = dir.path().join("cli-backup.idb2");
        let bag_dir = dir.path().join("bag");
        cmd_backup(BackupCommand::Create {
            output: archive.clone(),
            data_dir: src.clone(),
            node_id: "cli-node".into(),
            backup_id: Some("cli-bkp-1".into()),
            bagit_dir: Some(bag_dir.clone()),
            json: true,
        })
        .await
        .unwrap();

        cmd_backup(BackupCommand::Verify {
            archive: archive.clone(),
            bagit_dir: Some(bag_dir.clone()),
            json: false,
        })
        .await
        .unwrap();

        // Dry-run verifies archive + BagIt without creating or modifying `target`!
        let target = dir.path().join("restored");
        cmd_restore(&RestoreArgs {
            archive: archive.clone(),
            target: target.clone(),
            allow_overwrite: false,
            no_auto_pin: false,
            bagit_dir: Some(bag_dir.clone()),
            dry_run: true,
            json: true,
        })
        .unwrap();
        assert!(!target.exists(), "dry-run must not create target directory");

        // Dry-run on corrupt archive fails closed without touching an existing target!
        let existing_target = dir.path().join("existing-untouched");
        std::fs::create_dir_all(&existing_target).unwrap();
        std::fs::write(existing_target.join("keep.txt"), b"SAFE").unwrap();
        let mut corrupt = std::fs::read(&archive).unwrap();
        let mid = corrupt.len() / 2;
        corrupt[mid] ^= 0xff;
        let corrupt_path = dir.path().join("corrupt.idb2");
        std::fs::write(&corrupt_path, &corrupt).unwrap();
        assert!(
            cmd_restore(&RestoreArgs {
                archive: corrupt_path,
                target: existing_target.clone(),
                allow_overwrite: true,
                no_auto_pin: false,
                bagit_dir: None,
                dry_run: true,
                json: false,
            })
            .is_err()
        );
        assert_eq!(
            std::fs::read(existing_target.join("keep.txt")).unwrap(),
            b"SAFE"
        );

        // Dry-run rejects non-empty target when allow_overwrite == false.
        assert!(
            cmd_restore(&RestoreArgs {
                archive: archive.clone(),
                target: existing_target,
                allow_overwrite: false,
                no_auto_pin: false,
                bagit_dir: None,
                dry_run: true,
                json: false,
            })
            .is_err()
        );

        cmd_restore(&RestoreArgs {
            archive,
            target: target.clone(),
            allow_overwrite: false,
            no_auto_pin: false,
            bagit_dir: Some(bag_dir),
            dry_run: false,
            json: true,
        })
        .unwrap();

        cmd_instance(InstanceCommand::List {
            data_dir: target.clone(),
            json: true,
        })
        .unwrap();
        cmd_instance(InstanceCommand::Policy {
            instance_id: "cli-game-1".into(),
            data_dir: target.clone(),
            set: Some("pinned_permanent".into()),
            reason: Some("archive trophy".into()),
            allow_demotion: false,
            json: true,
        })
        .unwrap();
        cmd_instance(InstanceCommand::Autosave {
            instance_id: "cli-game-1".into(),
            data_dir: target.clone(),
            latest: true,
            json: true,
        })
        .unwrap();
        cmd_instance(InstanceCommand::Replay {
            instance_id: "cli-game-1".into(),
            data_dir: target,
            verify: true,
            seek_seq: Some(0),
            seek_tick: None,
            json: true,
        })
        .unwrap();
    }
}
