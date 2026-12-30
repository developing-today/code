//! The host's local control socket (#10696, packet P4 of the hosted-worlds
//! v1 design `doc/2026-11-16_design_id6283_hosted_worlds_v1.md`).
//!
//! `id host run` binds `host.sock` inside the data root and answers one
//! JSON request per connection, one line each way, so `id host start`,
//! `stop`, `archive`, `restore`, `list` and `inspect` act on the running
//! host. `id serve --world-host` binds the same socket and answers the
//! same requests for the worlds it serves ([`crate::node_control`]).
//! There is no network listener: the socket is a filesystem object
//! readable and writable by its owner alone, so only the operator who
//! runs the host can drive it. Requests are answered one at a time, in
//! the order they arrive, so two operator acts never interleave.

use std::future::Future;
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};

use crate::host::{
    LifecycleState, Supervisor, WakeMode, inspect_world, settings_body, snapshot_settings_body,
};
use crate::host_snapshots::SnapshotPolicy;
use crate::world_export::ExportManifest;

/// Name of the control socket inside a data root.
pub const CONTROL_SOCKET_NAME: &str = "host.sock";

/// Longest request line the host reads.
const MAX_REQUEST_BYTES: u64 = 64 * 1024;

/// Longest response line a client reads.
const MAX_RESPONSE_BYTES: u64 = 16 * 1024 * 1024;

/// How long the host waits for a connected client to send its request.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

/// Path of the control socket for `root`.
#[must_use]
pub fn socket_path(root: &Path) -> PathBuf {
    root.join(CONTROL_SOCKET_NAME)
}

/// One operator act, sent as one JSON line.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "op",
    rename_all = "snake_case",
    deny_unknown_fields,
    remote = "Self"
)]
pub enum ControlRequest {
    /// The per-state census.
    List,
    /// One world's record, as `id host inspect` shows it.
    Inspect {
        /// The world.
        world: String,
    },
    /// Asleep to live, by replay.
    Start {
        /// The world.
        world: String,
        /// Who asked, recorded in the host file.
        actor: String,
    },
    /// Live to asleep, after draining the world.
    Stop {
        /// The world.
        world: String,
        /// Who asked, recorded in the host file.
        actor: String,
    },
    /// Asleep to archived.
    Archive {
        /// The world.
        world: String,
        /// Who asked, recorded in the host file.
        actor: String,
    },
    /// Archived to asleep.
    Restore {
        /// The world.
        world: String,
        /// Who asked, recorded in the host file.
        actor: String,
    },
    /// Adopt a world directory copied into the data root as an asleep
    /// world (#10697).
    Adopt {
        /// The world: the directory's name under the data root.
        world: String,
        /// Who asked, recorded in the host file.
        actor: String,
    },
    /// Pin a world always-live, or unpin it (#10694).
    SetPinned {
        /// The world.
        world: String,
        /// Pinned or not.
        pinned: bool,
    },
    /// Set how a world wakes from asleep (#10694).
    SetWake {
        /// The world.
        world: String,
        /// The wake mode.
        wake: WakeMode,
    },
    /// Set the host-wide snapshot policy (no world) or one world's own;
    /// no policy clears it (#13739).
    SetSnapshots {
        /// The world, or none for the host-wide default.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        world: Option<String>,
        /// The policy, or none to clear it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        policy: Option<SnapshotPolicy>,
    },
    /// Show the snapshot policy and sets, changing nothing (#13739).
    Snapshots {
        /// The world, or none for the host-wide default.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        world: Option<String>,
    },
    /// Set a world's disk limit in bytes, or lift it with no `bytes`
    /// (#13748).
    SetDiskLimit {
        /// The world.
        world: String,
        /// The limit; absent lifts it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        bytes: Option<u64>,
    },
    /// Bind a world to a jurisdiction, once and for good (#3898).
    BindJurisdiction {
        /// The world.
        world: String,
        /// The jurisdiction label.
        jurisdiction: String,
    },
    /// Bind a region of a coordinator world to a shard world in the same
    /// jurisdiction, once and for good (#3898).
    BindRegion {
        /// The coordinator world.
        world: String,
        /// The region name.
        region: String,
        /// The shard world.
        shard: String,
    },
    /// Export a live world to a new file, signed by the host key (#10695).
    Export {
        /// The world.
        world: String,
        /// Absolute path of the file to write.
        path: PathBuf,
    },
    /// Restore an export file as a new asleep world (#10695).
    Import {
        /// Absolute path of the export file.
        path: PathBuf,
        /// Lowercase hex of the key the export must be signed by.
        source: String,
        /// Who asked, recorded in the host file.
        actor: String,
    },
    /// Phase 1 of Q2 live world migration (#20627): quiesce/drain the world
    /// so zero further mutations can land on this host, write a pinned
    /// signed export archive (to `path`, or a collision-free default under
    /// `<root>/.migrations/`), and return a [`crate::host_migration::MigrationReceipt`].
    MigratePrepare {
        /// The world to migrate out of this host.
        world: String,
        /// Optional absolute path of the export archive to write.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        path: Option<PathBuf>,
        /// Who asked, recorded in the host file.
        actor: String,
    },
    /// Phase 2 of Q2 live world migration (#20627): verify, restore, adopt,
    /// and optionally start a migration export atomically on this target host
    /// (rolling target back completely if start fails).
    MigrateApply {
        /// Pinned Phase 1 receipt naming the export file, source key, and head.
        receipt: crate::host_migration::MigrationReceipt,
        /// When true, start the imported world live on this host.
        #[serde(default)]
        start: bool,
        /// When true, allow idempotent crash-recovery resume for this `migration_id`.
        #[serde(default)]
        resume: bool,
        /// Who asked, recorded in the host file.
        actor: String,
    },
    /// Phase 3a of Q2 live world migration (#20627): after verified target
    /// import, archive the drained source world so it cannot accidentally
    /// restart into split-brain. Idempotent if already archived at the same head.
    MigrateCommit {
        /// The world.
        world: String,
        /// Expected blake3 journal digest from the Phase 1 receipt.
        journal_digest: String,
        /// Expected journal entry count from the Phase 1 receipt.
        head_entries: u64,
        /// Who asked, recorded in the host file.
        actor: String,
    },
    /// Phase 3b of Q2 live world migration (#20627): target import failed;
    /// restore the source world's prior wake mode and restart it to `Live`
    /// when `restart_live` is true. Refused if already committed/archived.
    MigrateRollback {
        /// The world.
        world: String,
        /// Expected blake3 journal digest from the Phase 1 receipt.
        journal_digest: String,
        /// Whether to bring the world back to `Live` (true if prepared from live).
        restart_live: bool,
        /// Who asked, recorded in the host file.
        actor: String,
    },
    /// Place or atomically refresh a hosted read-only replica from a signed
    /// `id-world-export/1` archive (#20628).
    ReplicaPlace {
        /// Optional local placement name (defaults to the export's verified world ID).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        /// Absolute path to the signed `id-world-export/1` archive.
        path: PathBuf,
        /// Lowercase hex Ed25519 verifying key that signed the export.
        source: String,
        /// When true, atomically refresh an existing placement (preserving prior valid state on error).
        #[serde(default)]
        refresh: bool,
    },
    /// Inspect one hosted read-only replica's verified cursor and optional lag (#20628).
    ReplicaStatus {
        /// Placement name (or world ID) of the hosted replica.
        name: String,
        /// Optional writer journal entry count to evaluate lag against.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        writer_entries: Option<u64>,
        /// Optional writer committed sequence paired with `writer_entries`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        writer_sequence: Option<u64>,
    },
    /// List every hosted read-only replica in this data root (#20628).
    ReplicaList,
    /// Remove a hosted read-only replica from this data root (#20628).
    ReplicaRemove {
        /// Placement name of the hosted replica to remove.
        name: String,
    },
    /// Hand a world to another host (#20627): stop it, fence it
    /// archived, export it signed to a new file and record the handoff.
    MigrateOut {
        /// The world.
        world: String,
        /// Absolute path of the export file to write.
        path: PathBuf,
        /// Who asked, recorded in the host file.
        actor: String,
    },
    /// Take back a migration (#20627): clear the marker and restore the
    /// world asleep on this host.
    AbortMigration {
        /// The world.
        world: String,
        /// Who asked, recorded in the host file.
        actor: String,
    },
}

impl Serialize for ControlRequest {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        Self::serialize(self, serializer)
    }
}

impl<'de> Deserialize<'de> for ControlRequest {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        // serde's internally tagged enum derive ignores `deny_unknown_fields` on
        // unit variants (`List`, `ReplicaList`). Validate those explicitly
        // before delegating to the derived remote deserializer.
        let value = serde_json::Value::deserialize(deserializer)?;
        if let Some(obj) = value.as_object()
            && let Some(op) = obj.get("op").and_then(serde_json::Value::as_str)
            && matches!(op, "list" | "replica_list")
            && obj.len() != 1
        {
            return Err(serde::de::Error::custom(format!(
                "unknown field in control request `{op}`"
            )));
        }
        Self::deserialize(value).map_err(serde::de::Error::custom)
    }
}

/// The host's answer, sent as one JSON line.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ControlResponse {
    /// The act was done.
    pub ok: bool,
    /// Why it was refused, when it was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// What the act produced: a census, an inspection, or the world's
    /// new state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<serde_json::Value>,
}

impl ControlResponse {
    pub(crate) const fn done(body: serde_json::Value) -> Self {
        Self {
            ok: true,
            error: None,
            body: Some(body),
        }
    }

    pub(crate) const fn refused(error: String) -> Self {
        Self {
            ok: false,
            error: Some(error),
            body: None,
        }
    }
}

/// Parse a pinned export source: 64 hex digits.
///
/// # Errors
///
/// Fails for anything that is not 32 bytes of hex.
pub fn parse_source(source: &str) -> Result<[u8; 32]> {
    crate::world_session::decode_hex(source)
        .and_then(|bytes| bytes.try_into().ok())
        .with_context(|| format!("source {source:?} is not 64 hex digits"))
}

pub(crate) fn export_body(manifest: &ExportManifest, path: &Path) -> Result<serde_json::Value> {
    let mut body = serde_json::to_value(manifest)?;
    body["path"] = serde_json::json!(path);
    Ok(body)
}

pub(crate) fn migration_body(
    world: &str,
    migration: &crate::host::MigrationOut,
) -> Result<serde_json::Value> {
    let mut body = serde_json::to_value(migration)?;
    body["world"] = serde_json::json!(world);
    body["state"] = serde_json::json!(LifecycleState::Archived);
    Ok(body)
}

pub(crate) fn state_body(world: &str, state: LifecycleState) -> serde_json::Value {
    serde_json::json!({ "world": world, "state": state })
}

/// Perform one request against the supervisor.
pub async fn handle(supervisor: &mut Supervisor, request: ControlRequest) -> ControlResponse {
    let result: Result<serde_json::Value> = match request {
        ControlRequest::List => serde_json::to_value(supervisor.census()).map_err(Into::into),
        ControlRequest::Inspect { world } => {
            inspect_world(supervisor.root(), supervisor.file(), &world)
                .and_then(|seen| serde_json::to_value(seen).map_err(Into::into))
        }
        ControlRequest::Start { world, actor } => {
            supervisor.start(&world, &actor).await.map(|report| {
                serde_json::json!({
                    "world": world,
                    "state": LifecycleState::Live,
                    "sequence": report.sequence,
                    "journal_entries": report.journal_entries,
                    "replayed_inputs": report.replayed_inputs,
                    "program_error": report.program_error,
                })
            })
        }
        ControlRequest::Stop { world, actor } => supervisor
            .stop(&world, &actor)
            .await
            .map(|()| state_body(&world, LifecycleState::Asleep)),
        ControlRequest::Archive { world, actor } => supervisor
            .archive(&world, &actor)
            .map(|()| state_body(&world, LifecycleState::Archived)),
        ControlRequest::Restore { world, actor } => supervisor
            .restore(&world, &actor)
            .map(|()| state_body(&world, LifecycleState::Asleep)),
        ControlRequest::Adopt { world, actor } => supervisor
            .adopt(&world, &actor)
            .map(|()| state_body(&world, LifecycleState::Asleep)),
        ControlRequest::SetPinned { world, pinned } => supervisor
            .set_pinned(&world, pinned)
            .and_then(|()| settings_body(supervisor.file(), &world)),
        ControlRequest::SetWake { world, wake } => supervisor
            .set_wake(&world, wake)
            .and_then(|()| settings_body(supervisor.file(), &world)),
        ControlRequest::SetSnapshots { world, policy } => supervisor
            .set_snapshot_policy(world.as_deref(), policy)
            .and_then(|()| {
                snapshot_settings_body(supervisor.root(), supervisor.file(), world.as_deref())
            }),
        ControlRequest::Snapshots { world } => {
            snapshot_settings_body(supervisor.root(), supervisor.file(), world.as_deref())
        }
        ControlRequest::SetDiskLimit { world, bytes } => supervisor
            .set_disk_limit(&world, bytes)
            .and_then(|()| settings_body(supervisor.file(), &world)),
        ControlRequest::BindJurisdiction {
            world,
            jurisdiction,
        } => supervisor
            .bind_jurisdiction(&world, &jurisdiction)
            .and_then(|()| settings_body(supervisor.file(), &world)),
        ControlRequest::BindRegion {
            world,
            region,
            shard,
        } => supervisor
            .bind_region(&world, &region, &shard)
            .and_then(|()| settings_body(supervisor.file(), &world)),
        ControlRequest::Export { world, path } => supervisor
            .export(&world, &path)
            .await
            .and_then(|manifest| export_body(&manifest, &path)),
        ControlRequest::Import {
            path,
            source,
            actor,
        } => match parse_source(&source) {
            Ok(source) => supervisor
                .import(&path, source, &actor)
                .await
                .and_then(|manifest| export_body(&manifest, &path)),
            Err(error) => Err(error),
        },
        ControlRequest::MigratePrepare { world, path, actor } => {
            crate::host_migration::prepare_source(supervisor, &world, path.as_deref(), &actor)
                .await
                .map_err(anyhow::Error::from)
                .and_then(|receipt| serde_json::to_value(receipt).map_err(Into::into))
        }
        ControlRequest::MigrateApply {
            receipt,
            start,
            resume,
            actor,
        } => crate::host_migration::apply_to_supervisor_resumable(
            supervisor, &receipt, start, resume, &actor,
        )
        .await
        .map_err(anyhow::Error::from)
        .and_then(|outcome| serde_json::to_value(outcome).map_err(Into::into)),
        ControlRequest::MigrateCommit {
            world,
            journal_digest,
            head_entries,
            actor,
        } => crate::host_migration::commit_source(
            supervisor,
            &world,
            &journal_digest,
            head_entries,
            &actor,
        )
        .map_err(anyhow::Error::from)
        .and_then(|res| serde_json::to_value(res).map_err(Into::into)),
        ControlRequest::MigrateRollback {
            world,
            journal_digest,
            restart_live,
            actor,
        } => crate::host_migration::rollback_source(
            supervisor,
            &world,
            &journal_digest,
            restart_live,
            &actor,
        )
        .await
        .map_err(anyhow::Error::from)
        .and_then(|res| serde_json::to_value(res).map_err(Into::into)),
        ControlRequest::ReplicaPlace {
            name,
            path,
            source,
            refresh,
        } => match parse_source(&source) {
            Ok(pinned) => match crate::host_replica::HostReplicaRegistry::open(supervisor.root()) {
                Ok(mut registry) => registry
                    .place_from_export_with_host_file(
                        supervisor.file(),
                        name.as_deref(),
                        &path,
                        pinned,
                        refresh,
                    )
                    .await
                    .map_err(anyhow::Error::from)
                    .and_then(|status| serde_json::to_value(status).map_err(Into::into)),
                Err(error) => Err(error.into()),
            },
            Err(error) => Err(error),
        },
        ControlRequest::ReplicaStatus {
            name,
            writer_entries,
            writer_sequence,
        } => crate::host_replica::HostReplicaRegistry::open(supervisor.root())
            .and_then(|registry| {
                registry.status_with_writer_coords(&name, writer_entries, writer_sequence)
            })
            .map_err(anyhow::Error::from)
            .and_then(|status| serde_json::to_value(status).map_err(Into::into)),
        ControlRequest::ReplicaList => {
            crate::host_replica::HostReplicaRegistry::open(supervisor.root())
                .and_then(|registry| registry.list())
                .map_err(anyhow::Error::from)
                .and_then(|list| serde_json::to_value(list).map_err(Into::into))
        }
        ControlRequest::ReplicaRemove { name } => {
            crate::host_replica::HostReplicaRegistry::open(supervisor.root())
                .and_then(|mut registry| registry.remove(&name))
                .map_err(anyhow::Error::from)
                .and_then(|removed| serde_json::to_value(removed).map_err(Into::into))
        }
        ControlRequest::MigrateOut { world, path, actor } => supervisor
            .migrate_out(&world, &path, &actor)
            .await
            .and_then(|migration| migration_body(&world, &migration)),
        ControlRequest::AbortMigration { world, actor } => supervisor
            .abort_migration(&world, &actor)
            .map(|()| state_body(&world, LifecycleState::Asleep)),
    };
    match result {
        Ok(body) => ControlResponse::done(body),
        Err(error) => ControlResponse::refused(format!("{error:#}")),
    }
}

/// Bind the control socket for `root`, readable and writable by its
/// owner alone. A socket file left by a host that is no longer running
/// is replaced.
///
/// # Errors
///
/// Refuses when a host already answers on the socket (two hosts must
/// never replay the same worlds), when something other than a socket
/// sits at its path, and on any filesystem error.
pub fn bind(root: &Path) -> Result<UnixListener> {
    let path = socket_path(root);
    match std::fs::symlink_metadata(&path) {
        Ok(meta) if meta.file_type().is_socket() => {
            if std::os::unix::net::UnixStream::connect(&path).is_ok() {
                bail!("a host is already running on {}", root.display());
            }
            std::fs::remove_file(&path)
                .with_context(|| format!("removing stale socket {}", path.display()))?;
        }
        Ok(_) => bail!(
            "{} exists and is not a socket: move it aside before running a host here",
            path.display()
        ),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(error).with_context(|| format!("checking {}", path.display()));
        }
    }
    let listener =
        UnixListener::bind(&path).with_context(|| format!("binding {}", path.display()))?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))
        .with_context(|| format!("restricting {}", path.display()))?;
    Ok(listener)
}

/// Answer requests on `listener` one at a time until `shutdown` resolves.
///
/// # Errors
///
/// Never for a bad request or a client that hangs up: those are logged
/// and the next connection is answered.
pub async fn serve(
    supervisor: &mut Supervisor,
    listener: &UnixListener,
    shutdown: impl Future<Output = ()>,
) -> Result<()> {
    tokio::pin!(shutdown);
    let mut snapshots = tokio::time::interval(Duration::from_secs(
        crate::host_snapshots::SNAPSHOT_TICK_SECS,
    ));
    snapshots.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            () = &mut shutdown => return Ok(()),
            _ = snapshots.tick() => {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |since| since.as_secs());
                log_snapshot_run(&supervisor.run_due_snapshots(now).await);
            }
            accepted = listener.accept() => match accepted {
                Ok((stream, _)) => {
                    if let Err(error) = answer(supervisor, stream).await {
                        tracing::warn!("host control: {error:#}");
                    }
                }
                Err(error) => tracing::warn!("host control: accept failed: {error}"),
            },
        }
    }
}

/// Log what a scheduled snapshot pass did, one line per set and failure.
pub(crate) fn log_snapshot_run(run: &crate::host_snapshots::SnapshotRun) {
    for set in &run.taken {
        tracing::info!(
            world = %set.world,
            entries = set.entries,
            bytes = set.bytes,
            "snapshot taken: {}",
            set.path.display()
        );
    }
    for set in &run.removed {
        tracing::info!(world = %set.world, "snapshot removed: {}", set.path.display());
    }
    for (world, error) in &run.failed {
        tracing::warn!(world = %world, "snapshot failed: {error}");
    }
}

async fn answer(supervisor: &mut Supervisor, stream: UnixStream) -> Result<()> {
    let (request, write) = read_request(stream).await?;
    let response = match request {
        Ok(request) => handle(supervisor, request).await,
        Err(refusal) => refusal,
    };
    write_response(write, &response).await
}

/// Read one request line from a connected client: the request, or the
/// refusal a line that does not parse gets, plus the half to answer on.
pub(crate) async fn read_request(
    stream: UnixStream,
) -> Result<(
    std::result::Result<ControlRequest, ControlResponse>,
    tokio::net::unix::OwnedWriteHalf,
)> {
    let (read, write) = stream.into_split();
    let mut reader = BufReader::new(read.take(MAX_REQUEST_BYTES));
    let mut line = String::new();
    tokio::time::timeout(REQUEST_TIMEOUT, reader.read_line(&mut line))
        .await
        .context("client sent no request in time")??;
    let request = serde_json::from_str::<ControlRequest>(line.trim())
        .map_err(|error| ControlResponse::refused(format!("bad request: {error}")));
    Ok((request, write))
}

/// Send one response line and close the connection.
pub(crate) async fn write_response(
    mut write: tokio::net::unix::OwnedWriteHalf,
    response: &ControlResponse,
) -> Result<()> {
    let mut bytes = serde_json::to_vec(response)?;
    bytes.push(b'\n');
    write.write_all(&bytes).await?;
    write.shutdown().await?;
    Ok(())
}

/// Send one request to the host running on `root` and wait for its answer.
///
/// # Errors
///
/// Fails when no host is running on `root`, or the connection or the
/// answer breaks. A refused act is an `Ok` response with `ok: false`.
pub async fn request(root: &Path, request: &ControlRequest) -> Result<ControlResponse> {
    try_request(root, request).await?.with_context(|| {
        format!(
            "no host is running on {} (start one with `id host run {}`, or serve it with `id serve --world-host`)",
            root.display(),
            root.display()
        )
    })
}

/// As [`request`], but `Ok(None)` when no host answers on `root`: no
/// socket, or a socket left by a host that is gone.
///
/// # Errors
///
/// Fails when the socket cannot be reached for another reason, or the
/// connection or the answer breaks.
pub async fn try_request(root: &Path, request: &ControlRequest) -> Result<Option<ControlResponse>> {
    let path = socket_path(root);
    let stream = match UnixStream::connect(&path).await {
        Ok(stream) => stream,
        Err(error)
            if matches!(
                error.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
            ) =>
        {
            return Ok(None);
        }
        Err(error) => {
            return Err(error).with_context(|| format!("connecting to {}", path.display()));
        }
    };
    let (read, mut write) = stream.into_split();
    let mut bytes = serde_json::to_vec(request)?;
    bytes.push(b'\n');
    write.write_all(&bytes).await?;
    write.shutdown().await?;
    let mut reader = BufReader::new(read.take(MAX_RESPONSE_BYTES));
    let mut line = String::new();
    reader.read_line(&mut line).await?;
    serde_json::from_str(line.trim())
        .context("reading the host's answer")
        .map(Some)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::host::{HostFile, LifecycleState};
    use tempfile::TempDir;

    fn data_root_with(names: &[&str]) -> TempDir {
        let root = TempDir::new().unwrap();
        for name in names {
            let dir = root.path().join(name);
            std::fs::create_dir_all(dir.join("modules")).unwrap();
            std::fs::write(dir.join("journal.jsonl"), "").unwrap();
        }
        root
    }

    fn act(op: &str, world: &str) -> ControlRequest {
        let world = world.to_owned();
        let actor = "ops".to_owned();
        match op {
            "start" => ControlRequest::Start { world, actor },
            "stop" => ControlRequest::Stop { world, actor },
            "archive" => ControlRequest::Archive { world, actor },
            "restore" => ControlRequest::Restore { world, actor },
            "adopt" => ControlRequest::Adopt { world, actor },
            other => panic!("no op {other}"),
        }
    }

    #[tokio::test]
    async fn operator_acts_reach_a_running_host_over_its_socket() {
        let root = data_root_with(&["alpha", "beta", "gamma"]);
        let listener = bind(root.path()).unwrap();
        let mode = std::fs::metadata(socket_path(root.path()))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
        let mut supervisor = Supervisor::open(root.path()).await.unwrap();
        let key = ed25519_dalek::SigningKey::from_bytes(&[5; 32]);
        let source = crate::world_session::encode_hex(key.verifying_key().as_bytes());
        supervisor.set_signing_key(key);
        let exports = TempDir::new().unwrap();
        let export_path = exports.path().join("alpha.export");
        let script_export = export_path.clone();
        let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
        let path = root.path().to_path_buf();

        let script = async move {
            // A second host on the same root is refused while this one runs.
            assert!(bind(&path).is_err());

            let export = ControlRequest::Export {
                world: "alpha".to_owned(),
                path: script_export.clone(),
            };
            let asleep = request(&path, &export).await.unwrap();
            assert!(asleep.error.unwrap().contains("start it"));

            let started = request(&path, &act("start", "alpha")).await.unwrap();
            assert!(started.ok, "{started:?}");
            assert_eq!(started.body.unwrap()["state"], "live");

            let exported = request(&path, &export).await.unwrap();
            assert!(exported.ok, "{exported:?}");
            assert_eq!(exported.body.unwrap()["world"], "alpha");
            // Restoring over a world this root records is refused.
            let again = ControlRequest::Import {
                path: script_export.clone(),
                source: source.clone(),
                actor: "ops".to_owned(),
            };
            let refused = request(&path, &again).await.unwrap();
            assert!(refused.error.unwrap().contains("already"), "refused");

            assert!(request(&path, &act("archive", "beta")).await.unwrap().ok);
            let refused = request(&path, &act("start", "beta")).await.unwrap();
            assert!(!refused.ok);
            assert!(refused.error.unwrap().contains("restore"));

            let census = request(&path, &ControlRequest::List).await.unwrap();
            let body = census.body.unwrap();
            assert_eq!(body["live"]["worlds"], 1);
            assert_eq!(body["asleep"]["worlds"], 1);
            assert_eq!(body["archived"]["worlds"], 1);

            let seen = request(
                &path,
                &ControlRequest::Inspect {
                    world: "beta".to_owned(),
                },
            )
            .await
            .unwrap();
            assert_eq!(seen.body.unwrap()["state"], "archived");

            assert!(request(&path, &act("restore", "beta")).await.unwrap().ok);
            assert!(request(&path, &act("stop", "alpha")).await.unwrap().ok);
            assert!(!request(&path, &act("stop", "nobody")).await.unwrap().ok);

            // A malformed line is answered, and the host keeps serving.
            let raw = UnixStream::connect(socket_path(&path)).await.unwrap();
            let (read, mut write) = raw.into_split();
            write.write_all(b"not json\n").await.unwrap();
            write.shutdown().await.unwrap();
            let mut answer = String::new();
            BufReader::new(read).read_line(&mut answer).await.unwrap();
            let bad: ControlResponse = serde_json::from_str(answer.trim()).unwrap();
            assert!(!bad.ok);
            assert!(bad.error.unwrap().starts_with("bad request"));
            assert!(request(&path, &ControlRequest::List).await.unwrap().ok);

            let pinned = request(
                &path,
                &ControlRequest::SetPinned {
                    world: "gamma".to_owned(),
                    pinned: true,
                },
            )
            .await
            .unwrap();
            assert!(pinned.ok, "{pinned:?}");
            assert_eq!(pinned.body.unwrap()["pinned"], true);
            let woke = request(
                &path,
                &ControlRequest::SetWake {
                    world: "gamma".to_owned(),
                    wake: WakeMode::Operator,
                },
            )
            .await
            .unwrap();
            assert_eq!(woke.body.unwrap()["wake"], "operator");
            let limited = request(
                &path,
                &ControlRequest::SetDiskLimit {
                    world: "gamma".to_owned(),
                    bytes: Some(4096),
                },
            )
            .await
            .unwrap();
            assert_eq!(limited.body.unwrap()["disk_limit_bytes"], 4096);
            let lifted = request(
                &path,
                &ControlRequest::SetDiskLimit {
                    world: "gamma".to_owned(),
                    bytes: None,
                },
            )
            .await
            .unwrap();
            assert!(lifted.body.unwrap()["disk_limit_bytes"].is_null());

            // Partition bindings (#3898) save through the host and are
            // permanent: another label or shard is refused.
            let bind = |world: &str, label: &str| ControlRequest::BindJurisdiction {
                world: world.to_owned(),
                jurisdiction: label.to_owned(),
            };
            for world in ["gamma", "alpha"] {
                let bound = request(&path, &bind(world, "eu")).await.unwrap();
                assert!(bound.ok, "{bound:?}");
                assert_eq!(bound.body.unwrap()["jurisdiction"], "eu");
            }
            assert!(!request(&path, &bind("gamma", "us")).await.unwrap().ok);
            let region = |shard: &str| ControlRequest::BindRegion {
                world: "gamma".to_owned(),
                region: "north".to_owned(),
                shard: shard.to_owned(),
            };
            let bound = request(&path, &region("alpha")).await.unwrap();
            assert!(bound.ok, "{bound:?}");
            assert_eq!(bound.body.unwrap()["regions"]["north"], "alpha");
            assert!(!request(&path, &region("beta")).await.unwrap().ok);
            let saved = HostFile::load(&path).unwrap();
            assert_eq!(saved.owner_jurisdiction("gamma", "north").unwrap(), "eu");

            let unknown = ControlRequest::SetPinned {
                world: "nobody".to_owned(),
                pinned: true,
            };
            assert!(!request(&path, &unknown).await.unwrap().ok);

            stop.send(()).unwrap();
        };
        let served = serve(&mut supervisor, &listener, async {
            stopped.await.unwrap();
        });
        let (served, ()) = tokio::join!(served, script);
        served.unwrap();
        supervisor.shutdown().await.unwrap();
        drop(listener);

        let file = HostFile::load(root.path()).unwrap();
        for name in ["alpha", "beta", "gamma"] {
            assert_eq!(file.worlds[name].state, LifecycleState::Asleep, "{name}");
        }
        assert!(file.worlds["gamma"].pinned);
        assert_eq!(file.worlds["gamma"].wake, WakeMode::Operator);
        let actors: Vec<&str> = file.worlds["beta"]
            .history
            .iter()
            .map(|change| change.actor.as_str())
            .collect();
        assert_eq!(actors, ["ops", "ops"]);

        // The export restores into another data root with no host running.
        let elsewhere = data_root_with(&[]);
        let restored = crate::host::import_into_root(
            elsewhere.path(),
            &export_path,
            parse_source(&source_hex_of(5)).unwrap(),
            "ops",
        )
        .await
        .unwrap();
        assert_eq!(restored.world, "alpha");
        let there = HostFile::load(elsewhere.path()).unwrap();
        assert_eq!(there.worlds["alpha"].state, LifecycleState::Asleep);
        assert_eq!(there.worlds["alpha"].history[0].actor, "ops");
        let mut moved = Supervisor::open(elsewhere.path()).await.unwrap();
        moved.start("alpha", "ops").await.unwrap();
        moved.shutdown().await.unwrap();

        // The host is gone: its socket file is stale and a new host binds.
        assert!(request(root.path(), &ControlRequest::List).await.is_err());
        assert!(
            try_request(root.path(), &ControlRequest::List)
                .await
                .unwrap()
                .is_none()
        );
        drop(bind(root.path()).unwrap());
    }

    #[tokio::test]
    async fn adopt_records_a_copied_in_directory_as_asleep() {
        let root = data_root_with(&["resident"]);
        let mut supervisor = Supervisor::open(root.path()).await.unwrap();
        // A world directory copied into the root after the host opened
        // it is not recorded until the operator adopts it (#10697).
        let dir = root.path().join("arrived");
        std::fs::create_dir_all(dir.join("modules")).unwrap();
        std::fs::write(dir.join("journal.jsonl"), "").unwrap();

        let adopted = handle(&mut supervisor, act("adopt", "arrived")).await;
        assert!(adopted.ok, "{adopted:?}");
        assert_eq!(adopted.body.unwrap()["state"], "asleep");
        assert_eq!(
            supervisor.file().worlds["arrived"].state,
            LifecycleState::Asleep
        );
        assert_eq!(supervisor.file().worlds["arrived"].history[0].actor, "ops");

        // Adopting it again is refused and records nothing new.
        let again = handle(&mut supervisor, act("adopt", "arrived")).await;
        assert!(!again.ok);
        assert_eq!(supervisor.file().worlds["arrived"].history.len(), 1);
        supervisor.shutdown().await.unwrap();
    }

    fn source_hex_of(seed: u8) -> String {
        let key = ed25519_dalek::SigningKey::from_bytes(&[seed; 32]);
        crate::world_session::encode_hex(key.verifying_key().as_bytes())
    }

    #[test]
    fn bind_refuses_to_replace_a_file_that_is_not_a_socket() {
        let root = data_root_with(&[]);
        std::fs::write(socket_path(root.path()), b"keep me").unwrap();
        assert!(bind(root.path()).is_err());
        assert_eq!(std::fs::read(socket_path(root.path())).unwrap(), b"keep me");
    }

    #[test]
    fn requests_round_trip_as_tagged_json() {
        let line = serde_json::to_string(&act("archive", "w")).unwrap();
        assert_eq!(line, r#"{"op":"archive","world":"w","actor":"ops"}"#);
        let list: ControlRequest = serde_json::from_str(r#"{"op":"list"}"#).unwrap();
        assert_eq!(list, ControlRequest::List);
        assert!(parse_source(&source_hex_of(1)).is_ok());
        assert!(parse_source("abc").is_err());
        let adopt: ControlRequest =
            serde_json::from_str(r#"{"op":"adopt","world":"w","actor":"ops"}"#).unwrap();
        assert_eq!(adopt, act("adopt", "w"));
        let wake: ControlRequest =
            serde_json::from_str(r#"{"op":"set_wake","world":"w","wake":"operator"}"#).unwrap();
        assert_eq!(
            wake,
            ControlRequest::SetWake {
                world: "w".to_owned(),
                wake: WakeMode::Operator
            }
        );
        let unlimited = ControlRequest::SetDiskLimit {
            world: "w".to_owned(),
            bytes: None,
        };
        let line = serde_json::to_string(&unlimited).unwrap();
        assert_eq!(line, r#"{"op":"set_disk_limit","world":"w"}"#);
        let region = ControlRequest::BindRegion {
            world: "w".to_owned(),
            region: "north".to_owned(),
            shard: "s".to_owned(),
        };
        let region_line = serde_json::to_string(&region).unwrap();
        assert_eq!(
            region_line,
            r#"{"op":"bind_region","world":"w","region":"north","shard":"s"}"#
        );
        assert_eq!(
            serde_json::from_str::<ControlRequest>(&region_line).unwrap(),
            region
        );
        let jurisdiction = ControlRequest::BindJurisdiction {
            world: "w".to_owned(),
            jurisdiction: "eu".to_owned(),
        };
        assert_eq!(
            serde_json::to_string(&jurisdiction).unwrap(),
            r#"{"op":"bind_jurisdiction","world":"w","jurisdiction":"eu"}"#
        );
        assert_eq!(
            serde_json::from_str::<ControlRequest>(&line).unwrap(),
            unlimited
        );

        let prep = ControlRequest::MigratePrepare {
            world: "w".to_owned(),
            path: Some(PathBuf::from("/tmp/w.idexport")),
            actor: "ops".to_owned(),
        };
        let prep_line = serde_json::to_string(&prep).unwrap();
        assert_eq!(
            prep_line,
            r#"{"op":"migrate_prepare","world":"w","path":"/tmp/w.idexport","actor":"ops"}"#
        );
        assert_eq!(
            serde_json::from_str::<ControlRequest>(&prep_line).unwrap(),
            prep
        );

        let prep_default = ControlRequest::MigratePrepare {
            world: "w".to_owned(),
            path: None,
            actor: "ops".to_owned(),
        };
        let prep_default_line = serde_json::to_string(&prep_default).unwrap();
        assert_eq!(
            prep_default_line,
            r#"{"op":"migrate_prepare","world":"w","actor":"ops"}"#
        );
        assert_eq!(
            serde_json::from_str::<ControlRequest>(&prep_default_line).unwrap(),
            prep_default
        );

        let apply = ControlRequest::MigrateApply {
            receipt: crate::host_migration::MigrationReceipt {
                version: crate::host_migration::MIGRATION_RECEIPT_VERSION,
                migration_id: "aa".repeat(16),
                world: "w".to_owned(),
                head_entries: 4,
                journal_digest: "ab".repeat(32),
                source_key: "cd".repeat(32),
                header_version: 1,
                export_nonce: "ef".repeat(16),
                export_path: PathBuf::from("/tmp/w.idexport"),
                source_prior_state: LifecycleState::Live,
                source_prior_wake: WakeMode::Connect,
                created_at_secs: 1_700_000_000,
            },
            start: true,
            resume: false,
            actor: "ops".to_owned(),
        };
        let apply_line = serde_json::to_string(&apply).unwrap();
        assert!(apply_line.contains(r#""op":"migrate_apply""#));
        assert_eq!(
            serde_json::from_str::<ControlRequest>(&apply_line).unwrap(),
            apply
        );

        let commit = ControlRequest::MigrateCommit {
            world: "w".to_owned(),
            journal_digest: "ab".repeat(32),
            head_entries: 4,
            actor: "ops".to_owned(),
        };
        let commit_line = serde_json::to_string(&commit).unwrap();
        assert!(commit_line.contains(r#""op":"migrate_commit""#));
        assert_eq!(
            serde_json::from_str::<ControlRequest>(&commit_line).unwrap(),
            commit
        );

        let rollback = ControlRequest::MigrateRollback {
            world: "w".to_owned(),
            journal_digest: "ab".repeat(32),
            restart_live: true,
            actor: "ops".to_owned(),
        };
        let rollback_line = serde_json::to_string(&rollback).unwrap();
        assert!(rollback_line.contains(r#""op":"migrate_rollback""#));
        assert_eq!(
            serde_json::from_str::<ControlRequest>(&rollback_line).unwrap(),
            rollback
        );
    }

    #[test]
    fn replica_control_requests_round_trip_wire_tags() {
        let place = ControlRequest::ReplicaPlace {
            name: Some("alpha-ro".to_owned()),
            path: PathBuf::from("/tmp/alpha.idexport"),
            source: "ab".repeat(32),
            refresh: true,
        };
        let place_line = serde_json::to_string(&place).unwrap();
        assert!(place_line.contains(r#""op":"replica_place""#));
        assert_eq!(
            serde_json::from_str::<ControlRequest>(&place_line).unwrap(),
            place
        );

        let status = ControlRequest::ReplicaStatus {
            name: "alpha-ro".to_owned(),
            writer_entries: Some(10),
            writer_sequence: Some(4),
        };
        let status_line = serde_json::to_string(&status).unwrap();
        assert!(status_line.contains(r#""op":"replica_status""#));
        assert_eq!(
            serde_json::from_str::<ControlRequest>(&status_line).unwrap(),
            status
        );

        let list = ControlRequest::ReplicaList;
        let list_line = serde_json::to_string(&list).unwrap();
        assert_eq!(list_line, r#"{"op":"replica_list"}"#);
        assert_eq!(
            serde_json::from_str::<ControlRequest>(&list_line).unwrap(),
            list
        );

        let remove = ControlRequest::ReplicaRemove {
            name: "alpha-ro".to_owned(),
        };
        let remove_line = serde_json::to_string(&remove).unwrap();
        assert_eq!(remove_line, r#"{"op":"replica_remove","name":"alpha-ro"}"#);
        assert_eq!(
            serde_json::from_str::<ControlRequest>(&remove_line).unwrap(),
            remove
        );
    }

    mod property_tests {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            #[test]
            fn parse_source_round_trips_32_byte_keys_and_rejects_bad_lengths(
                key in proptest::array::uniform32(any::<u8>()),
                extra_hex in "[0-9a-f]{1,8}",
            ) {
                let hex = crate::world_session::encode_hex(&key);
                prop_assert_eq!(parse_source(&hex).unwrap(), key);
                prop_assert_eq!(parse_source(&hex.to_ascii_uppercase()).unwrap(), key);
                prop_assert!(parse_source(&hex[..hex.len() - 1]).is_err());
                prop_assert!(parse_source(&format!("{hex}{extra_hex}")).is_err(), "over-long hex source must be rejected");
            }

            #[test]
            fn control_request_variants_round_trip_through_json(
                world in "[a-z0-9_-]{1,24}",
                actor in "[a-z0-9_-]{1,24}",
                pinned in any::<bool>(),
                bytes in proptest::option::of(any::<u64>()),
                jurisdiction in "[a-z0-9_-]{1,16}",
                region in "[a-z0-9_-]{1,16}",
                shard in "[a-z0-9_-]{1,16}",
            ) {
                let requests = vec![
                    ControlRequest::List,
                    ControlRequest::Inspect { world: world.clone() },
                    ControlRequest::Start { world: world.clone(), actor: actor.clone() },
                    ControlRequest::Stop { world: world.clone(), actor: actor.clone() },
                    ControlRequest::Archive { world: world.clone(), actor: actor.clone() },
                    ControlRequest::Restore { world: world.clone(), actor: actor.clone() },
                    ControlRequest::Adopt { world: world.clone(), actor },
                    ControlRequest::SetPinned { world: world.clone(), pinned },
                    ControlRequest::SetDiskLimit { world: world.clone(), bytes },
                    ControlRequest::Snapshots { world: Some(world.clone()) },
                    ControlRequest::BindJurisdiction { world: world.clone(), jurisdiction },
                    ControlRequest::BindRegion { world, region, shard },
                ];
                for req in requests {
                    let wire = serde_json::to_string(&req).unwrap();
                    let parsed: ControlRequest = serde_json::from_str(&wire).unwrap();
                    prop_assert_eq!(parsed, req);
                }
            }

            #[test]
            fn control_response_done_and_refused_round_trip(
                err_msg in "[a-zA-Z0-9 :._-]{1,64}",
                body_text in "[a-zA-Z0-9 :._-]{0,64}",
            ) {
                let done = ControlResponse::done(serde_json::json!({ "status": body_text }));
                let done_rt: ControlResponse =
                    serde_json::from_str(&serde_json::to_string(&done).unwrap()).unwrap();
                prop_assert_eq!(done_rt.clone(), done);
                prop_assert!(done_rt.ok);
                prop_assert!(done_rt.error.is_none());

                let refused = ControlResponse::refused(err_msg);
                let refused_rt: ControlResponse =
                    serde_json::from_str(&serde_json::to_string(&refused).unwrap()).unwrap();
                prop_assert_eq!(refused_rt.clone(), refused);
                prop_assert!(!refused_rt.ok);
                prop_assert!(refused_rt.body.is_none());
            }

            #[test]
            fn socket_path_always_ends_with_control_socket_name(
                dir in "[a-z0-9_-]{1,24}",
            ) {
                let path = socket_path(Path::new(&dir));
                prop_assert_eq!(
                    path.file_name().and_then(|n| n.to_str()),
                    Some(CONTROL_SOCKET_NAME)
                );
            }
        }
    }

    #[test]
    fn control_request_and_response_reject_unknown_fields() {
        assert!(
            serde_json::from_str::<ControlRequest>(r#"{"op":"list","escalate":true}"#).is_err()
        );
        assert!(
            serde_json::from_str::<ControlRequest>(r#"{"op":"replica_list","escalate":true}"#)
                .is_err()
        );
        assert!(
            serde_json::from_str::<ControlRequest>(
                r#"{"op":"start","world":"w","actor":"ops","sudo":true}"#,
            )
            .is_err()
        );
        assert!(
            serde_json::from_str::<ControlResponse>(r#"{"ok":true,"injected_role":"admin"}"#,)
                .is_err()
        );
    }
}
