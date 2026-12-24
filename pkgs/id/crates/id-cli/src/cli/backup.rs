//! CLI argument definitions for whole-node `IDBUNDLE/2` backup/restore
//! (`#22035`) and game/utility instance persistence, auto-save, and replay
//! operations (`#22304`, `#18437`).

use std::path::PathBuf;

use clap::{Args, Subcommand};

/// Subcommands for `id backup` (`#22035`).
#[derive(Subcommand, Debug, Clone)]
pub enum BackupCommand {
    /// Create a consistent online whole-node `IDBUNDLE/2` backup archive.
    Create {
        /// Output archive path (e.g. `./node-backup.idb2`).
        #[arg(short = 'o', long)]
        output: PathBuf,
        /// Node data root directory to back up (defaults to `.`).
        #[arg(long, default_value = ".")]
        data_dir: PathBuf,
        /// Logical node identifier recorded in `manifest.json`.
        #[arg(long, default_value = "local-node")]
        node_id: String,
        /// Optional explicit backup identifier.
        #[arg(long)]
        backup_id: Option<String>,
        /// Optional directory in which to emit a `BagIt` v1.0 companion.
        #[arg(long)]
        bagit_dir: Option<PathBuf>,
        /// Emit machine-readable JSON output.
        #[arg(long)]
        json: bool,
    },
    /// Stream-verify an `IDBUNDLE/2` backup archive (and optional `BagIt` companion).
    Verify {
        /// Path to the `.idb2` archive to verify.
        archive: PathBuf,
        /// Optional `BagIt` v1.0 companion directory to verify alongside the archive.
        #[arg(long)]
        bagit_dir: Option<PathBuf>,
        /// Emit machine-readable JSON output.
        #[arg(long)]
        json: bool,
    },
    /// Atomically verify and restore an `IDBUNDLE/2` archive into a target directory.
    Restore(RestoreArgs),
    /// Push a verified local `IDBUNDLE/2` archive to a central hosted backup service.
    Push {
        /// Path to the local `.idb2` archive to push.
        archive: PathBuf,
        /// Hosted backup service URL (`https://...`, or loopback `http://...`).
        #[arg(long)]
        url: String,
        /// Optional bearer token for authenticated hosted backup endpoints.
        #[arg(long)]
        token: Option<String>,
        /// Emit machine-readable JSON output.
        #[arg(long)]
        json: bool,
    },
    /// Pull and verify an `IDBUNDLE/2` archive from a central hosted backup service.
    Pull {
        /// Remote backup identifier to download.
        backup_id: String,
        /// Output archive path.
        #[arg(short = 'o', long)]
        output: PathBuf,
        /// Hosted backup service URL (`https://...`, or loopback `http://...`).
        #[arg(long)]
        url: String,
        /// Optional expected lowercase 64-hex BLAKE3 digest of the archive.
        #[arg(long)]
        expected_blake3: Option<String>,
        /// Optional bearer token for authenticated hosted backup endpoints.
        #[arg(long)]
        token: Option<String>,
        /// Emit machine-readable JSON output.
        #[arg(long)]
        json: bool,
    },
}

/// Arguments for `id restore` and `id backup restore` (`#22035`).
#[derive(Args, Debug, Clone)]
pub struct RestoreArgs {
    /// Path to the `IDBUNDLE/2` archive to restore.
    pub archive: PathBuf,
    /// Target directory to receive the verified restored node data.
    #[arg(long)]
    pub target: PathBuf,
    /// Allow atomically replacing an existing non-empty target directory.
    #[arg(long)]
    pub allow_overwrite: bool,
    /// Receiving host sovereignty: convert imported `PinnedPermanent` instances
    /// to `AutoSaved` with an audited transition record instead of auto-pinning.
    #[arg(long)]
    pub no_auto_pin: bool,
    /// Optional `BagIt` v1.0 companion directory to verify alongside the archive.
    #[arg(long)]
    pub bagit_dir: Option<PathBuf>,
    /// Verify archive integrity and target preflight checks without creating or modifying `--target`.
    #[arg(long)]
    pub dry_run: bool,
    /// Emit machine-readable JSON output.
    #[arg(long)]
    pub json: bool,
}

/// Subcommands for `id instance` (persistence policies, auto-saves, replays).
#[derive(Subcommand, Debug, Clone)]
pub enum InstanceCommand {
    /// List registered game and utility instances in `.game-persistence.redb`.
    List {
        /// Node data directory containing `.game-persistence.redb`.
        #[arg(long, default_value = ".")]
        data_dir: PathBuf,
        /// Emit machine-readable JSON output.
        #[arg(long)]
        json: bool,
    },
    /// Show or transition the persistence policy of an instance.
    Policy {
        /// Target instance identifier.
        instance_id: String,
        /// Node data directory containing `.game-persistence.redb`.
        #[arg(long, default_value = ".")]
        data_dir: PathBuf,
        /// Transition policy to `ephemeral`, `autosaved`, or `pinned_permanent`.
        #[arg(long)]
        set: Option<String>,
        /// Mandatory non-empty audit reason when transitioning policy.
        #[arg(long)]
        reason: Option<String>,
        /// Explicitly authorize a durability demotion (requires `--reason`).
        #[arg(long)]
        allow_demotion: bool,
        /// Emit machine-readable JSON output.
        #[arg(long)]
        json: bool,
    },
    /// Inspect retained auto-save checkpoints for an instance.
    Autosave {
        /// Target instance identifier.
        instance_id: String,
        /// Node data directory containing `.game-persistence.redb`.
        #[arg(long, default_value = ".")]
        data_dir: PathBuf,
        /// Show only the latest checkpoint and its verified payload size.
        #[arg(long)]
        latest: bool,
        /// Emit machine-readable JSON output.
        #[arg(long)]
        json: bool,
    },
    /// Verify or plan a deterministic seek on an instance's replay tape.
    Replay {
        /// Target instance identifier.
        instance_id: String,
        /// Node data directory containing `.game-persistence.redb`.
        #[arg(long, default_value = ".")]
        data_dir: PathBuf,
        /// Verify the full replay tape (header, frames, keyframes, segment roots).
        #[arg(long)]
        verify: bool,
        /// Plan a deterministic seek to exact frame sequence number `N`.
        #[arg(long)]
        seek_seq: Option<u64>,
        /// Plan a deterministic seek to simulation tick `T`.
        #[arg(long)]
        seek_tick: Option<u64>,
        /// Emit machine-readable JSON output.
        #[arg(long)]
        json: bool,
    },
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use crate::cli::{Command, try_parse_on_big_stack};

    use super::*;

    #[test]
    fn parses_backup_restore_instance_and_compact_redb_subcommands() {
        let cli = try_parse_on_big_stack([
            "id",
            "backup",
            "create",
            "-o",
            "out.idb2",
            "--data-dir",
            "/tmp/node",
            "--json",
        ])
        .unwrap();
        assert!(matches!(
            cli.command,
            Some(Command::Backup {
                command: BackupCommand::Create { json: true, .. }
            })
        ));

        let cli = try_parse_on_big_stack([
            "id",
            "restore",
            "out.idb2",
            "--target",
            "/tmp/restored",
            "--no-auto-pin",
            "--dry-run",
        ])
        .unwrap();
        assert!(matches!(
            cli.command,
            Some(Command::Restore(RestoreArgs {
                no_auto_pin: true,
                allow_overwrite: false,
                dry_run: true,
                ..
            }))
        ));

        let cli = try_parse_on_big_stack([
            "id",
            "backup",
            "restore",
            "out.idb2",
            "--target",
            "/tmp/restored",
            "--dry-run",
            "--bagit-dir",
            "/tmp/bag",
        ])
        .unwrap();
        assert!(matches!(
            cli.command,
            Some(Command::Backup {
                command: BackupCommand::Restore(RestoreArgs {
                    dry_run: true,
                    bagit_dir: Some(_),
                    ..
                })
            })
        ));

        let cli = try_parse_on_big_stack([
            "id",
            "instance",
            "replay",
            "chess-1",
            "--verify",
            "--seek-seq",
            "5",
        ])
        .unwrap();
        assert!(matches!(
            cli.command,
            Some(Command::Instance {
                command: InstanceCommand::Replay {
                    verify: true,
                    seek_seq: Some(5),
                    ..
                }
            })
        ));

        let cli =
            try_parse_on_big_stack(["id", "compact", "--redb", "--data-dir", "/tmp/node"]).unwrap();
        assert!(matches!(
            cli.command,
            Some(Command::Compact { redb: true, .. })
        ));
    }
}
