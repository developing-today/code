//! World hosting for the serve command: the write-access
//! policy, world directory/idle helpers, and the `ServeWorlds`
//! world-hub opener.
//! Extracted from `serve.rs` for the production-line guard (#10456;
//! split tracked in #16255): moves only, no behaviour change.

use super::*;

/// Operator-owned selection of one already-synchronized read replica.
/// Paths in this file are resolved relative to the config file itself.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct MemberReadReplicaConfigFile {
    world: String,
    replica_directory: PathBuf,
    writer_source_key_hex: String,
    admission_lease: id_worlds::world::SignedAdmissionLease,
}

/// Read and validate a hosted member replica configuration. The replica
/// journal and lease are verified again by `open_replica_with_admission`
/// whenever the hosted opener opens that world's read service.
#[cfg(feature = "world-state")]
pub(super) fn load_member_read_replica_config(
    path: &Path,
    runtime: id_caps::world_limits::RuntimeLimits,
) -> Result<MemberReadReplicaOpener> {
    use anyhow::Context;

    let bytes = std::fs::read(path)
        .with_context(|| format!("reading hosted member replica config {}", path.display()))?;
    let mut config: MemberReadReplicaConfigFile = serde_json::from_slice(&bytes)
        .with_context(|| format!("parsing hosted member replica config {}", path.display()))?;
    id_worlds::world_hub::validate_world_name(&config.world)
        .map_err(|error| anyhow::anyhow!("invalid hosted member replica world: {error}"))?;
    let source_key = id_worlds::world_session::decode_hex(&config.writer_source_key_hex)
        .ok_or_else(|| anyhow::anyhow!("writer_source_key_hex must be 32-byte hex"))?;
    let source_key: [u8; 32] = source_key
        .as_slice()
        .try_into()
        .map_err(|_| anyhow::anyhow!("writer_source_key_hex must be 32-byte hex"))?;
    if config.replica_directory.is_relative() {
        let parent = path.parent().unwrap_or_else(|| Path::new("."));
        config.replica_directory = parent.join(config.replica_directory);
    }
    anyhow::ensure!(
        config.replica_directory.is_dir(),
        "hosted member replica directory {} does not exist or is not a directory",
        config.replica_directory.display()
    );
    Ok(MemberReadReplicaOpener {
        world: config.world,
        directory: config.replica_directory,
        source_key,
        admission_lease: config.admission_lease,
        runtime,
    })
}

#[cfg(feature = "world-state")]
pub(super) struct MemberReadReplicaOpener {
    world: String,
    directory: PathBuf,
    source_key: [u8; 32],
    admission_lease: id_worlds::world::SignedAdmissionLease,
    runtime: id_caps::world_limits::RuntimeLimits,
}

#[cfg(feature = "world-state")]
impl id_worlds::world_hub::WorldOpener for MemberReadReplicaOpener {
    fn open<'a>(&'a self, name: &'a str, create: bool) -> id_worlds::world_hub::OpenFuture<'a> {
        Box::pin(async move {
            if create || name != self.world {
                return Ok(None);
            }
            let (service, _, _, _) = id_worlds::world_store::open_replica_with_admission(
                &self.directory,
                name,
                self.source_key,
                id_worlds::world::WorldLimits::default(),
                self.runtime,
                |world| id_worlds::world_session::WorldService::new(world, None),
                Some(self.admission_lease.clone()),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis()
                    .try_into()
                    .unwrap_or(u64::MAX),
            )
            .await?;
            Ok(Some(service))
        })
    }

    fn exists(&self, name: &str) -> bool {
        name == self.world
    }

    fn list(&self) -> Vec<String> {
        vec![self.world.clone()]
    }

    fn durable(&self) -> bool {
        true
    }
}

#[cfg(all(test, feature = "world-state"))]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod member_replica_config_tests {
    use super::*;
    use id_worlds::world_hub::WorldOpener;

    // Oracle: the named config opens its verified read-only replica, while
    // a differently named world and create/admin-first access stay primary-only.
    #[tokio::test]
    async fn hosted_serve_installs_member_replica_from_config() {
        use ed25519_dalek::SigningKey;
        use id_worlds::world::{
            DurableReceiver, JournalEntry, MAX_JOURNAL_VERSION, ReplicationEnvelope,
            SignedAdmissionLease, SignedReplicationEnvelope, frame_digest, journal_entry_line,
        };

        let temp = tempfile::TempDir::new().unwrap();
        let replica_dir = temp.path().join("replica");
        std::fs::create_dir_all(&replica_dir).unwrap();
        let world = "arena";
        let writer_key = SigningKey::from_bytes(&[43; 32]);
        let source_key = *writer_key.verifying_key().as_bytes();
        let entries = [JournalEntry::Created {
            world_id: world.to_owned(),
            version: MAX_JOURNAL_VERSION,
        }];
        let journal: Vec<u8> = entries.iter().flat_map(journal_entry_line).collect();
        let nonce = [19; id_worlds::world::SESSION_NONCE_BYTES];
        let mut receiver = DurableReceiver::open(&replica_dir, world, source_key).unwrap();
        receiver.begin_session(nonce);
        let snapshot = ReplicationEnvelope::snapshot(
            world,
            source_key,
            MAX_JOURNAL_VERSION,
            nonce,
            [0; 32],
            journal,
        )
        .unwrap();
        let cursor = snapshot.cursor_after;
        let snapshot_frame = SignedReplicationEnvelope::sign(snapshot, &writer_key)
            .unwrap()
            .encode_frame()
            .unwrap();
        let previous = frame_digest(&snapshot_frame);
        receiver.accept_frame(&snapshot_frame).unwrap();
        let terminal = ReplicationEnvelope::terminal(
            world,
            source_key,
            MAX_JOURNAL_VERSION,
            nonce,
            cursor,
            previous,
        );
        let terminal_frame = SignedReplicationEnvelope::sign(terminal, &writer_key)
            .unwrap()
            .encode_frame()
            .unwrap();
        receiver.accept_frame(&terminal_frame).unwrap();
        drop(receiver);

        let lease = SignedAdmissionLease::issue(
            world,
            &writer_key,
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis() as u64,
            60_000,
        )
        .unwrap();
        let config_path = temp.path().join("member-replica.json");
        std::fs::write(
            &config_path,
            serde_json::json!({
                "world": world,
                "replica_directory": "replica",
                "writer_source_key_hex": id_worlds::world_session::encode_hex(&source_key),
                "admission_lease": lease,
            })
            .to_string(),
        )
        .unwrap();

        let opener = load_member_read_replica_config(
            &config_path,
            id_caps::world_limits::RuntimeLimits::default(),
        )
        .unwrap();
        let replica = id_worlds::world_hub::WorldOpener::open(&opener, world, false)
            .await
            .unwrap()
            .expect("configured hosted world selects its replica");
        assert!(replica.world().is_read_only());
        assert!(
            id_worlds::world_hub::WorldOpener::open(&opener, "another-world", false)
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            id_worlds::world_hub::WorldOpener::open(&opener, world, true)
                .await
                .unwrap()
                .is_none(),
            "world creation must remain on the primary"
        );

        struct Primary(id_worlds::world_session::WorldService);
        impl id_worlds::world_hub::WorldOpener for Primary {
            fn open<'a>(
                &'a self,
                _name: &'a str,
                _create: bool,
            ) -> id_worlds::world_hub::OpenFuture<'a> {
                Box::pin(async move { Ok(Some(self.0.clone())) })
            }

            fn exists(&self, _name: &str) -> bool {
                true
            }

            fn list(&self) -> Vec<String> {
                vec!["arena".to_owned()]
            }

            fn durable(&self) -> bool {
                false
            }
        }

        let host_root = temp.path().join("host");
        std::fs::create_dir_all(&host_root).unwrap();
        let host = std::sync::Arc::new(id_worlds::host::HostLifecycle::open(&host_root).unwrap());
        host.admit_create(world).unwrap();
        let primary = id_worlds::world_session::WorldService::new(
            id_worlds::world::WorldHandle::spawn_durable(
                id_worlds::world::WorldCore::new(world, id_worlds::world::WorldLimits::default())
                    .unwrap(),
                Box::<id_worlds::world::EmptyWorldProgram>::default(),
                None,
            ),
            Some("primary-admin".to_owned()),
        );
        let primary_world = primary.world().clone();
        let hosted = id_worlds::host_opener::HostedOpener::new(Primary(primary), host)
            .with_member_read_replica_opener(std::sync::Arc::new(opener));
        let opened = hosted
            .open(world, false)
            .await
            .unwrap()
            .expect("hosted opener returns the writable primary service");
        assert!(!opened.world().is_read_only());
        opened.authorize_admin(Some("primary-admin")).unwrap();
        primary_world.shutdown().await.unwrap();
        replica.world().shutdown().await.unwrap();
    }

    // Oracle: route the config-loaded opener through HostedOpener and an
    // actual member join. The replica's verified cursor must be visible in
    // the join snapshot, while the primary keeps admin and write authority.
    #[tokio::test]
    async fn hosted_serve_config_routes_member_join_to_replica_snapshot() {
        use ed25519_dalek::SigningKey;
        use id_worlds::world::{
            DurableReceiver, EmptyWorldProgram, JoinCapability, JournalEntry, ReplicationEnvelope,
            SignedAdmissionLease, SignedReplicationEnvelope, WorldCore, WorldHandle, WorldLimits,
            WorldScopes, frame_digest,
        };
        use id_worlds::world_hub::{OpenFuture, WorldHub, WorldOpener};
        use id_worlds::world_session::{Inbound, SessionConfig, SessionIo, WorldService};
        use id_worlds::world_store::FileJournal;
        use tokio::sync::mpsc;

        struct Primary(WorldService);
        impl WorldOpener for Primary {
            fn open<'a>(&'a self, _name: &'a str, _create: bool) -> OpenFuture<'a> {
                Box::pin(async move { Ok(Some(self.0.clone())) })
            }

            fn exists(&self, _name: &str) -> bool {
                true
            }

            fn list(&self) -> Vec<String> {
                vec!["arena".to_owned()]
            }

            fn durable(&self) -> bool {
                true
            }
        }

        struct ChannelIo {
            inbound: mpsc::Receiver<Inbound>,
            outbound: mpsc::Sender<String>,
        }

        impl SessionIo for ChannelIo {
            async fn recv(&mut self) -> Inbound {
                self.inbound.recv().await.unwrap_or(Inbound::Closed)
            }

            async fn send(&mut self, frame: String) -> bool {
                self.outbound.send(frame).await.is_ok()
            }
        }

        let temp = tempfile::TempDir::new().unwrap();
        let world = "arena";
        let writer_dir = temp.path().join("writer");
        std::fs::create_dir_all(&writer_dir).unwrap();
        let writer_journal_path = writer_dir.join("journal.jsonl");
        let (writer_journal, _) = FileJournal::open(&writer_journal_path, world).unwrap();
        let writer = WorldHandle::spawn_durable(
            WorldCore::new(world, WorldLimits::default()).unwrap(),
            Box::<EmptyWorldProgram>::default(),
            Some(Box::new(writer_journal)),
        );
        let primary = WorldService::new(writer.clone(), Some("primary-admin".to_owned()));
        let invite = primary
            .invite_scoped(
                Some("primary-admin"),
                "replica member".to_owned(),
                None,
                Some(8),
                WorldScopes::GUEST,
            )
            .await
            .unwrap();
        let join_token = JoinCapability::from_wire(invite.capability.clone());
        writer
            .chat(join_token.clone(), "replica prefix")
            .await
            .unwrap();
        let replica_sequence = writer
            .snapshot(join_token.clone())
            .await
            .unwrap()
            .current_sequence;
        let verified_journal = std::fs::read(&writer_journal_path).unwrap();
        let header_line = verified_journal
            .split(|byte| *byte == b'\n')
            .next()
            .unwrap();
        let journal_version = match serde_json::from_slice::<JournalEntry>(header_line).unwrap() {
            JournalEntry::Created { version, .. } => version,
            entry => panic!("writer journal must begin with Created, found {entry:?}"),
        };

        let replica_dir = temp.path().join("replica");
        std::fs::create_dir_all(&replica_dir).unwrap();
        let writer_key = SigningKey::from_bytes(&[61; 32]);
        let source_key = *writer_key.verifying_key().as_bytes();
        let nonce = [29; id_worlds::world::SESSION_NONCE_BYTES];
        let mut receiver = DurableReceiver::open(&replica_dir, world, source_key).unwrap();
        receiver.begin_session(nonce);
        let snapshot = ReplicationEnvelope::snapshot(
            world,
            source_key,
            journal_version,
            nonce,
            [0; 32],
            verified_journal,
        )
        .unwrap();
        let snapshot_cursor = snapshot.cursor_after;
        let snapshot_frame = SignedReplicationEnvelope::sign(snapshot, &writer_key)
            .unwrap()
            .encode_frame()
            .unwrap();
        let previous = frame_digest(&snapshot_frame);
        receiver.accept_frame(&snapshot_frame).unwrap();
        let terminal = ReplicationEnvelope::terminal(
            world,
            source_key,
            journal_version,
            nonce,
            snapshot_cursor,
            previous,
        );
        let terminal_frame = SignedReplicationEnvelope::sign(terminal, &writer_key)
            .unwrap()
            .encode_frame()
            .unwrap();
        receiver.accept_frame(&terminal_frame).unwrap();
        drop(receiver);

        let lease = SignedAdmissionLease::issue(
            world,
            &writer_key,
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis() as u64,
            60_000,
        )
        .unwrap();
        let config_path = temp.path().join("member-replica.json");
        std::fs::write(
            &config_path,
            serde_json::json!({
                "world": world,
                "replica_directory": "replica",
                "writer_source_key_hex": id_worlds::world_session::encode_hex(&source_key),
                "admission_lease": lease,
            })
            .to_string(),
        )
        .unwrap();
        let replica_opener = load_member_read_replica_config(
            &config_path,
            id_caps::world_limits::RuntimeLimits::default(),
        )
        .unwrap();

        let host_root = temp.path().join("host");
        std::fs::create_dir_all(&host_root).unwrap();
        let host = std::sync::Arc::new(id_worlds::host::HostLifecycle::open(&host_root).unwrap());
        host.admit_create(world).unwrap();
        let primary_world = writer.clone();
        let hosted = id_worlds::host_opener::HostedOpener::new(Primary(primary), host)
            .with_member_read_replica_opener(std::sync::Arc::new(replica_opener));
        let opened = hosted.open(world, false).await.unwrap().unwrap();
        assert!(!opened.world().is_read_only());
        opened.authorize_admin(Some("primary-admin")).unwrap();
        let hub = WorldHub::single_named(world, opened.clone());

        // The writer advances after the signed replica snapshot, making the
        // source of the member join observable rather than equal by accident.
        writer
            .chat(join_token.clone(), "writer is newer")
            .await
            .unwrap();
        let writer_sequence = writer
            .snapshot(join_token.clone())
            .await
            .unwrap()
            .current_sequence;
        assert!(
            writer_sequence > replica_sequence,
            "writer sequence {writer_sequence} must advance beyond replica sequence {replica_sequence}"
        );

        let (to_server, inbound) = mpsc::channel(16);
        let (outbound, mut from_server) = mpsc::channel(64);
        let server = tokio::spawn(async move {
            let mut io = ChannelIo { inbound, outbound };
            id_worlds::world_session::run_session_with(&hub, &mut io, SessionConfig::default())
                .await;
        });
        to_server
            .send(Inbound::Text(
                serde_json::json!({
                    "type": "join",
                    "capability": invite.capability,
                    "after": null
                })
                .to_string(),
            ))
            .await
            .unwrap();
        let snapshot = loop {
            let text = tokio::time::timeout(std::time::Duration::from_secs(2), from_server.recv())
                .await
                .unwrap()
                .unwrap();
            let frame: serde_json::Value = serde_json::from_str(&text).unwrap();
            if frame["type"] == "snapshot" {
                break frame;
            }
        };
        assert_eq!(snapshot["snapshot"]["current_sequence"], replica_sequence);
        assert_eq!(
            snapshot["snapshot"]["replica"]["verified_through_sequence"],
            replica_sequence
        );
        assert_ne!(snapshot["snapshot"]["current_sequence"], writer_sequence);

        // The member's mutating input is refused by the read service; a
        // primary write with the same capability still commits.
        to_server
            .send(Inbound::Text(
                serde_json::json!({"type": "input", "data_hex": "6e"}).to_string(),
            ))
            .await
            .unwrap();
        let refusal: serde_json::Value = serde_json::from_str(
            &tokio::time::timeout(std::time::Duration::from_secs(2), from_server.recv())
                .await
                .unwrap()
                .unwrap(),
        )
        .unwrap();
        assert!(
            refusal["type"] == "error",
            "expected member mutation refusal from the replica, received {refusal}"
        );
        assert!(
            refusal["message"]
                .as_str()
                .is_some_and(|message| !message.is_empty())
        );
        assert_eq!(
            writer
                .snapshot(join_token.clone())
                .await
                .unwrap()
                .current_sequence,
            writer_sequence,
            "a rejected member write must leave the primary unchanged"
        );
        primary_world
            .input(join_token.clone(), b"primary remains writable".to_vec())
            .await
            .unwrap();
        let primary_sequence = primary_world
            .snapshot(join_token)
            .await
            .unwrap()
            .current_sequence;
        assert!(primary_sequence > writer_sequence);

        drop(to_server);
        server.await.unwrap();
        primary_world.shutdown().await.unwrap();
    }
}

/// Runtime settings for the two outbound HTTP providers. Secret values stay
/// in owner-only files; this configuration holds only names and paths.
#[cfg(feature = "world-state")]
pub(super) struct HttpRequestOperatorSettings {
    pub(super) hosts: std::collections::BTreeSet<String>,
    pub(super) bindings: Vec<id_caps::http_request::HostHeaderBinding>,
    pub(super) secret_dir: Option<PathBuf>,
}

/// Normalize the shared allowlist and read the operator's host-header binding
/// names. Binding values never come from CLI arguments or this config file.
#[cfg(feature = "world-state")]
pub(super) fn http_request_settings(
    hosts: &[String],
    bindings_file: Option<&Path>,
    secret_dir: Option<PathBuf>,
) -> Result<HttpRequestOperatorSettings> {
    use anyhow::{Context, ensure};
    use id_caps::http_request::{HostHeaderBinding, validate_host_header_bindings};

    ensure!(
        bindings_file.is_some() || secret_dir.is_none(),
        "--world-http-request-secret-dir requires --world-http-request-bindings"
    );

    let hosts: std::collections::BTreeSet<String> = hosts
        .iter()
        .map(|host| id_caps::http_fetch_url::validate_http_fetch_entry(host))
        .collect::<Result<_>>()?;
    let bindings: Vec<HostHeaderBinding> = match bindings_file {
        Some(path) => {
            let bytes = std::fs::read(path).with_context(|| {
                format!("reading http.request bindings from {}", path.display())
            })?;
            let bindings: Vec<HostHeaderBinding> =
                serde_json::from_slice(&bytes).with_context(|| {
                    format!("parsing http.request bindings from {}", path.display())
                })?;
            validate_host_header_bindings(&bindings)
                .context("validating http.request host-header bindings")?
        }
        None => Vec::new(),
    };
    for binding in &bindings {
        ensure!(
            hosts.contains(&binding.entry),
            "http.request binding entry {:?} must also appear in --world-http-fetch-host",
            binding.entry
        );
    }
    ensure!(
        bindings.is_empty() || secret_dir.is_some(),
        "--world-http-request-bindings needs --world-http-request-secret-dir"
    );
    if !bindings.is_empty() {
        let secret_dir = secret_dir
            .as_deref()
            .context("http.request secret directory is required for configured bindings")?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let metadata = std::fs::symlink_metadata(secret_dir).with_context(|| {
                format!(
                    "reading http.request secret directory {}",
                    secret_dir.display()
                )
            })?;
            ensure!(
                metadata.file_type().is_dir() && metadata.permissions().mode() & 0o077 == 0,
                "http.request secret directory must be a non-symlink directory with owner-only permissions"
            );
        }
        #[cfg(not(unix))]
        anyhow::bail!("http.request secret files require Unix permission support");
    }
    Ok(HttpRequestOperatorSettings {
        hosts,
        bindings,
        secret_dir,
    })
}

/// Build the write-access policy for a server.
///
/// Trusted automatically: the server's own key and this data directory's
/// client key (so the local CLI and REPL work without setup). Added to those:
/// `--allow-node` IDs and the `.iroh-allowed` file. With `open_writes`, every
/// peer may write.
///
/// # Errors
///
/// Fails if an `--allow-node` value is not a valid node ID.
pub async fn build_access_policy(
    node_id: EndpointId,
    allow_node: &[String],
    open_writes: bool,
) -> Result<id_core::access::AccessPolicy> {
    use id_core::access::{AccessPolicy, load_allowed_nodes};
    if open_writes {
        return Ok(AccessPolicy::open());
    }
    let client_key = load_or_create_keypair(crate::CLIENT_KEY_FILE).await?;
    let mut writers = vec![node_id, client_key.public()];
    for id in allow_node {
        writers.push(
            id.parse::<EndpointId>()
                .map_err(|e| anyhow::anyhow!("invalid --allow-node {id:?}: {e}"))?,
        );
    }
    writers.extend(load_allowed_nodes(std::path::Path::new(".")));
    Ok(AccessPolicy::restricted(writers))
}

/// Root directory for durable worlds, relative to the data directory.
#[cfg(feature = "world-state")]
pub const WORLDS_DIR: &str = ".id-worlds";

/// Idle window when `--world-idle-secs` is not given.
pub const DEFAULT_WORLD_IDLE_SECS: u64 = 600;

/// Idle window under `--world-host` when `--world-idle-secs` is not given:
/// the hosted-worlds design's 15 minutes (#10694).
pub const DEFAULT_HOST_IDLE_SECS: u64 = 900;

/// The idle window `serve` uses, from `--world-idle-secs` and
/// `--world-host`.
///
/// # Errors
///
/// Refuses `0` under `--world-host`: a hosted world always sleeps once its
/// last client has been gone for the window, and `id host pin` is how an
/// operator keeps one awake.
pub fn resolve_world_idle_secs(given: Option<u64>, world_host: bool) -> Result<u64> {
    match (given, world_host) {
        (Some(0), true) => anyhow::bail!(
            "--world-idle-secs 0 would keep every hosted world awake: \
             pin the worlds that must stay live with `id host pin` instead"
        ),
        (Some(secs), _) => Ok(secs),
        (None, true) => Ok(DEFAULT_HOST_IDLE_SECS),
        (None, false) => Ok(DEFAULT_WORLD_IDLE_SECS),
    }
}

#[cfg(feature = "world-state")]
pub(super) const OUTBOX_FLUSH_SECS: u64 = 30;

/// Validate a partition before using it as a single directory component.
/// Keep the journal binding and CLI label grammar: 1–63 ASCII `[a-z0-9-]` bytes.
pub(super) fn validate_partition(partition: &str) -> Result<()> {
    anyhow::ensure!(
        !partition.is_empty()
            && partition.len() <= 63
            && partition
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'),
        "invalid --world-partition: expected 1–63 lowercase ASCII letters, digits or hyphens"
    );
    Ok(())
}

/// Validate effective serve settings, including programmatic/config callers.
pub(super) fn validate_partition_options(
    world: bool,
    ephemeral: bool,
    host: bool,
    partition: Option<&str>,
) -> Result<()> {
    if let Some(partition) = partition {
        validate_partition(partition)?;
        anyhow::ensure!(world, "--world-partition requires --world");
        anyhow::ensure!(
            !ephemeral,
            "--world-partition requires durable worlds, not --ephemeral"
        );
        anyhow::ensure!(
            !host,
            "--world-host cannot be combined with --world-partition: hosted control still uses flat storage; remove --world-host for partition-local serving (host-root migration is not yet supported)"
        );
    }
    Ok(())
}

/// Select exactly one durable root; never fall back to flat legacy worlds.
#[cfg(feature = "world-state")]
fn serving_root(root: &Path, partition: Option<&str>) -> Result<PathBuf> {
    match partition {
        Some(partition) => {
            validate_partition(partition)?;
            Ok(root.join("partitions").join(partition).join("worlds"))
        }
        None => Ok(root.to_owned()),
    }
}

/// The common path for existence, listing, creation, accounting and opening.
#[cfg(feature = "world-state")]
pub(super) fn serving_world_dir(
    root: &Path,
    name: &str,
    partition: Option<&str>,
) -> Result<PathBuf> {
    id_worlds::world_hub::validate_world_name(name)?;
    Ok(serving_root(root, partition)?.join(name))
}

/// Resolve the compile settings: an explicit flag, the environment, or the
/// conventional repository layout. Absence is fine (compilation stays off).
///
/// An explicit flag or `ID_ROC_PLATFORM` that is not a built platform is an
/// error. A conventional checkout that is not built (no
/// `targets/wasm32/host.wasm`, as in a source tree or the nix test sandbox)
/// only leaves compilation off: the operator never asked for it.
#[cfg(all(feature = "world-state", feature = "sandbox-exec"))]
pub(super) fn resolve_compiler(
    roc_bin: Option<String>,
    roc_platform: Option<PathBuf>,
) -> Result<Option<id_worlds::world_compile::Compiler>> {
    let explicit =
        roc_platform.or_else(|| std::env::var("ID_ROC_PLATFORM").ok().map(PathBuf::from));
    let Some(platform) = explicit.or_else(|| discover_platform_dir(Path::new("."))) else {
        return Ok(None);
    };
    let roc_bin = roc_bin
        .or_else(|| std::env::var("ID_ROC_BIN").ok())
        .unwrap_or_else(|| "roc".to_owned());
    let compiler = id_worlds::world_compile::Compiler::new(platform, roc_bin)?;
    info!(
        platform = %compiler.platform_dir.display(),
        roc = %compiler.roc_bin,
        "world: on-the-fly compilation enabled"
    );
    // The shared compiled-world cache (design #5965 §2/§4, P1 in
    // #6235) is opt-in: ID_WORLD_COMPILE_CACHE_DIR names its root,
    // ID_WORLD_COMPILE_CACHE_LRU_BYTES its tier-1 budget (default
    // 2 GiB). Unset, compiles behave exactly as before the cache.
    let Some(cache_dir) = std::env::var("ID_WORLD_COMPILE_CACHE_DIR")
        .ok()
        .filter(|dir| !dir.is_empty())
    else {
        return Ok(Some(compiler));
    };
    let lru_bytes = std::env::var("ID_WORLD_COMPILE_CACHE_LRU_BYTES")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(id_worlds::world_cache::DEFAULT_LRU_BYTES);
    let cache = id_worlds::world_cache::WorldCache::open(PathBuf::from(&cache_dir), lru_bytes)?;
    info!(
        cache_dir,
        lru_bytes, "world: shared compiled-world cache enabled"
    );
    Ok(Some(compiler.with_cache(std::sync::Arc::new(cache))))
}

/// State-only builds keep the world server available but do not probe or
/// launch a compiler; execution requests receive the feature-unavailable
/// response at the command boundary.
#[cfg(all(feature = "world-state", not(feature = "sandbox-exec")))]
pub(super) fn resolve_compiler(
    _roc_bin: Option<String>,
    _roc_platform: Option<PathBuf>,
) -> Result<Option<id_worlds::world_compile::Compiler>> {
    Ok(None)
}

/// The conventional platform checkout (`examples/roc-world`, or
/// `../examples/roc-world` from a subdirectory such as `e2e/`) under
/// `base`, when one is present and built. An unbuilt checkout is skipped
/// with a warning rather than failing the server.
#[cfg(feature = "world-state")]
pub(super) fn discover_platform_dir(base: &Path) -> Option<PathBuf> {
    let found = ["examples/roc-world", "../examples/roc-world"]
        .into_iter()
        .map(|rel| base.join(rel))
        .find(|dir| dir.is_dir())?;
    if id_worlds::world_compile::is_platform_dir(&found) {
        Some(found)
    } else {
        warn!(
            platform = %found.display(),
            "world: platform checkout has no built host (targets/wasm32/host.wasm); on-the-fly compilation stays off"
        );
        None
    }
}

/// Builds this server's worlds: durable under [`WORLDS_DIR`] unless
/// `ephemeral`. The `--world-module` goes through the same journaled install
/// as an admin upload, so it is pinned, downloadable and restored after a
/// restart; it is only installed when it differs from the module the world
/// already runs. It applies to the default world only.
#[cfg(feature = "world-state")]
pub(super) fn mail_sink(
    outbox: Option<PathBuf>,
    command: Option<PathBuf>,
    smtp: Option<SocketAddr>,
    from: Option<String>,
) -> Result<Option<Arc<dyn id_directory::directory_mail::MailSink>>> {
    use anyhow::Context as _;
    use id_directory::directory_mail::{CommandSink, MailSink, OutboxSink, SmtpSink};
    let sink: Arc<dyn MailSink> = match (outbox, command, smtp) {
        (Some(dir), _, _) => Arc::new(OutboxSink::new(dir)),
        (None, Some(program), _) => Arc::new(CommandSink::new(program, Vec::new())),
        (None, None, Some(relay)) => {
            let from = from.context("--world-mail-from is needed with --world-mail-smtp")?;
            Arc::new(SmtpSink::new(relay, from)?)
        }
        (None, None, None) => return Ok(None),
    };
    Ok(Some(sink))
}

/// The server's capability ceiling: the named capabilities, or the default
/// ceiling ([`id_caps::world_caps::default_ceiling_names`]) when no list is
/// given — providers whose manifest default is `Excluded` do not join a
/// server by registration alone (#838). Like a world ceiling, it names
/// capabilities; `*` is refused.
#[cfg(feature = "world-state")]
pub(super) fn allowed_caps(names: Option<&[String]>) -> Result<std::collections::BTreeSet<String>> {
    match names {
        None => Ok(id_caps::world_caps::default_ceiling_names()),
        Some(names) => {
            id_caps::world_caps::validate_ceiling_names(names)?;
            Ok(names.iter().cloned().collect())
        }
    }
}

#[cfg(feature = "world-state")]
pub(super) struct ServeWorlds {
    pub(super) ephemeral: bool,
    pub(super) admin_token: Option<String>,
    pub(super) boundary_config: Option<crate::server_config::Boundaries>,
    pub(super) boundary_server: String,
    pub(super) envelope_boundary_gate: Option<Arc<dyn id_sync::envelope_net::EnvelopeBoundaryGate>>,
    pub(super) blobs: iroh_blobs::api::Store,
    pub(super) docs: Docs,
    pub(super) checkpoint_every: u64,
    pub(super) min_tick_ms: u64,
    pub(super) default_world: String,
    pub(super) default_module: Option<PathBuf>,
    pub(super) grant_on_use: bool,
    pub(super) server_caps: std::collections::BTreeSet<String>,
    pub(super) http_fetch_hosts: std::collections::BTreeSet<String>,
    pub(super) http_request_bindings: Vec<id_caps::http_request::HostHeaderBinding>,
    pub(super) http_request_secret_dir: Option<PathBuf>,
    pub(super) compiler: Option<id_worlds::world_compile::Compiler>,
    pub(super) native: bool,
    pub(super) source_only: bool,
    pub(super) trusted_module_keys: Vec<[u8; 32]>,
    pub(super) runtime: id_caps::world_limits::RuntimeLimits,
    pub(super) mail: Option<Arc<dyn id_directory::directory_mail::MailSink>>,
    /// The jurisdiction partition this server's worlds live in
    /// (`--world-partition`, #3898); `None` serves unassigned local worlds.
    pub(super) partition: Option<String>,
}

#[cfg(feature = "world-state")]
impl id_worlds::world_hub::WorldOpener for ServeWorlds {
    fn open<'a>(&'a self, name: &'a str, create: bool) -> id_worlds::world_hub::OpenFuture<'a> {
        Box::pin(async move {
            if !create && !self.exists(name) {
                return Ok(None);
            }
            // Refuse conflicting bindings inside the selected partition root;
            // same-name worlds in other roots never participate (#3898).
            if create
                && partition_create_refused(Path::new(WORLDS_DIR), name, self.partition.as_deref())
            {
                return Ok(None);
            }
            self.open_world(name).await.map(Some)
        })
    }

    fn exists(&self, name: &str) -> bool {
        !self.ephemeral && world_visible(Path::new(WORLDS_DIR), name, self.partition.as_deref())
    }

    fn list(&self) -> Vec<String> {
        if self.ephemeral {
            return Vec::new();
        }
        visible_worlds(Path::new(WORLDS_DIR), self.partition.as_deref())
    }

    fn durable(&self) -> bool {
        !self.ephemeral
    }

    fn partition(&self) -> Option<&str> {
        self.partition.as_deref()
    }

    fn stored_bytes(&self, name: &str) -> Option<u64> {
        // The journal is the world's durable bytes (#1067, F12.10):
        // a stat, never an open, so it stays cheap under the hub's
        // slot-map lock. Ephemeral servers keep nothing, and a missing
        // journal (a world about to be created) measures zero via the
        // hub's `unwrap_or(0)`.
        if self.ephemeral {
            return None;
        }
        stored_world_bytes(Path::new(WORLDS_DIR), name, self.partition.as_deref())
    }
}

/// Cheap accounting at the exact path used to open the world; hidden or
/// malformed bindings must not expose another world's stored size.
#[cfg(feature = "world-state")]
pub(super) fn stored_world_bytes(root: &Path, name: &str, partition: Option<&str>) -> Option<u64> {
    if !world_visible(root, name, partition) {
        return None;
    }
    let dir = serving_world_dir(root, name, partition).ok()?;
    std::fs::metadata(dir.join(id_worlds::world_storage::JOURNAL_FILE))
        .ok()
        .map(|meta| meta.len())
}

/// Whether `name` is a durable world under `root` that this server may
/// see. Unscoped, any journal counts; scoped to a partition (#3898), only
/// a journal bound to that partition does, so worlds bound elsewhere,
/// unassigned legacy worlds and malformed bindings all read as absent.
#[cfg(feature = "world-state")]
pub(super) fn world_visible(root: &Path, name: &str, partition: Option<&str>) -> bool {
    let Ok(dir) = serving_world_dir(root, name, partition) else {
        return false;
    };
    // The sidecar is terminal lifecycle state. Malformed tombstones fail
    // closed too: discovery cannot make a deleted or ambiguous world visible.
    if !matches!(id_worlds::world_store::read_world_tombstone(&dir), Ok(None)) {
        return false;
    }
    match partition {
        None => dir.join("journal.jsonl").is_file(),
        Some(partition) => id_worlds::world_store::world_bound_to_partition(&dir, name, partition),
    }
}

/// The world names under `root` that [`world_visible`] admits, sorted.
#[cfg(feature = "world-state")]
pub(super) fn visible_worlds(root: &Path, partition: Option<&str>) -> Vec<String> {
    let Ok(selected_root) = serving_root(root, partition) else {
        return Vec::new();
    };
    let mut names: Vec<String> = std::fs::read_dir(selected_root)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| id_worlds::world_hub::validate_world_name(name).is_ok())
        .filter(|name| world_visible(root, name, partition))
        .collect();
    names.sort();
    names
}

/// Whether a partition-scoped server must refuse to create `name`: a
/// journal or partition record is already there but the world is not
/// bound to this partition. Fail closed; an interrupted creation that
/// left only a record is for the operator to clear.
#[cfg(feature = "world-state")]
pub(super) fn partition_create_refused(root: &Path, name: &str, partition: Option<&str>) -> bool {
    let Ok(dir) = serving_world_dir(root, name, partition) else {
        return true;
    };
    let Some(partition) = partition else {
        return false;
    };
    let present = ["journal.jsonl", "journal.jsonl.partition.json"]
        .iter()
        .any(|file| std::fs::symlink_metadata(dir.join(file)).is_ok());
    present && !id_worlds::world_store::world_bound_to_partition(&dir, name, partition)
}

#[cfg(feature = "world-state")]
impl ServeWorlds {
    async fn open_world(&self, name: &str) -> Result<id_worlds::world_session::WorldService> {
        use id_worlds::world::{WorldCore, WorldHandle, WorldLimits};
        use id_worlds::world_session::WorldService;

        let limits = WorldLimits {
            checkpoint_every: self.checkpoint_every,
            min_tick_ms: self.min_tick_ms,
            grant_on_use: self.grant_on_use,
            server_caps: self.server_caps.clone(),
            http_fetch_hosts: self.http_fetch_hosts.clone(),
            http_request_bindings: self.http_request_bindings.clone(),
            http_request_secret_dir: self.http_request_secret_dir.clone(),
            ..WorldLimits::default()
        };
        let runtime = self.runtime;
        // Until the serving process has live placement evidence sources, an
        // enabled boundary receives no claims and therefore fails closed.
        let boundary_gate = self.boundary_config.as_ref().map(|boundaries| {
            Arc::new(
                crate::boundary_gate::ServerBoundaryGate::without_hop_evidence(
                    boundaries.clone(),
                    self.boundary_server.clone(),
                    Some(name.to_owned()),
                    Arc::new(crate::boundary_evidence::AppEvidenceVerifier::default()),
                ),
            ) as Arc<dyn id_directory::directory::BoundaryGate>
        });
        let make = {
            let admin_token = self.admin_token.clone();
            let blobs = self.blobs.clone();
            let mail = self.mail.clone();
            let source_only = self.source_only;
            let trusted_module_keys = self.trusted_module_keys.clone();
            let envelope_boundary_gate = self.envelope_boundary_gate.clone();
            move |handle| {
                let service = WorldService::new(handle, admin_token)
                    .with_blob_store(blobs)
                    .with_runtime_limits(runtime)
                    .with_source_only(source_only)
                    .with_module_trust_keys(trusted_module_keys);
                let service = match &envelope_boundary_gate {
                    Some(gate) => service.with_envelope_boundary_gate(Arc::clone(gate)),
                    None => service,
                };
                match &mail {
                    Some(sink) => service.with_mail(Arc::clone(sink)),
                    None => service,
                }
            }
        };
        let dir = serving_world_dir(Path::new(WORLDS_DIR), name, self.partition.as_deref())?;
        let namespace_file = (!self.ephemeral).then(|| dir.join("records.namespace"));
        let records =
            id_worlds::world_records::RecordsStore::open(&self.docs, namespace_file.as_deref())
                .await?;
        info!(
            world = name,
            namespace = %records.namespace(),
            "world: records document ready"
        );
        info!(
            world = name,
            ephemeral = self.ephemeral,
            "serve startup: records ready, building world service (#190 breadcrumb)"
        );
        let service = if self.ephemeral {
            let mut core = WorldCore::new(name, limits)?;
            if let Some(gate) = boundary_gate {
                core.directory_mut().set_boundary_gate(Arc::clone(&gate));
                core.set_world_boundary_gate(gate);
            }
            make(WorldHandle::spawn_with_device_manifest(
                core,
                Box::<id_worlds::world::EmptyWorldProgram>::default(),
                Some(WorldHandle::host_device_manifest()),
            ))
            .with_records_store(records)
        } else {
            let (service, report) = match self.partition.as_deref() {
                Some(partition) => {
                    id_worlds::world_store::open_world_in_partition(
                        &dir,
                        name,
                        partition,
                        limits,
                        runtime,
                        boundary_gate,
                        make,
                    )
                    .await?
                }
                None => {
                    id_worlds::world_store::open_world_with_directory_gate(
                        &dir,
                        name,
                        limits,
                        runtime,
                        boundary_gate,
                        make,
                    )
                    .await?
                }
            };
            status!(
                "world {name}: restored {} at sequence {} ({} input(s) replayed)",
                dir.display(),
                report.sequence,
                report.replayed_inputs
            );
            if let Some(error) = &report.program_error {
                status_err!("warning: world {name}: program not restored ({error}); reinstall it");
            }
            service.with_records_store(records)
        };
        info!(
            world = name,
            "serve startup: world service built (#190 breadcrumb)"
        );

        let graph_services = if self.ephemeral {
            id_worlds::world_native::graph_services::OwnedGraphHostServices::for_ephemeral_world(
                name,
            )
            .map_err(|err| {
                anyhow::anyhow!("initializing ephemeral graph services for world {name:?}: {err}")
            })?
        } else {
            id_worlds::world_native::graph_services::OwnedGraphHostServices::for_world_dir(
                &dir, name,
            )
            .map_err(|err| anyhow::anyhow!("opening graph index for world {name:?}: {err}"))?
        };
        service
            .world()
            .attach_graph_services(Some(Arc::new(graph_services)))
            .await;

        let service = if self.native {
            service.with_native_enabled()
        } else {
            service
        };
        let service = match self.compiler.clone() {
            Some(compiler) => service.with_compiler(compiler),
            None => service,
        };
        if name == self.default_world
            && let Some(path) = self.default_module.as_deref()
        {
            self.install_default_module(&service, path).await?;
        }
        info!(
            world = name,
            "serve startup: world open complete (#190 breadcrumb)"
        );
        Ok(service)
    }

    #[cfg(feature = "sandbox-exec")]
    async fn install_default_module(
        &self,
        service: &id_worlds::world_session::WorldService,
        path: &std::path::Path,
    ) -> Result<()> {
        let metadata = tokio::fs::metadata(path).await?;
        ensure!(
            usize::try_from(metadata.len())
                .is_ok_and(|len| len <= id_worlds::world_session::MAX_WORLD_MODULE_BYTES),
            "world module exceeds the configured module size limit"
        );
        let wasm = tokio::fs::read(path).await?;
        let hash = id_worlds::world_session::module_hash(&wasm);
        if service.active_module_hash().await.as_deref() == Some(hash.as_str()) {
            info!(module = %path.display(), "world: module already active");
        } else {
            let seed = rand::rng().random::<u64>();
            service
                .install_wasm(self.admin_token.as_deref(), wasm, seed, &hash)
                .await
                .map_err(|e| anyhow::anyhow!("install {}: {e:?}", path.display()))?;
            info!(module = %path.display(), seed, "world: installed module");
        }
        Ok(())
    }

    #[cfg(not(feature = "sandbox-exec"))]
    #[allow(clippy::unused_async)]
    async fn install_default_module(
        &self,
        _service: &id_worlds::world_session::WorldService,
        _path: &std::path::Path,
    ) -> Result<()> {
        anyhow::bail!("--world-module requires a build with the `sandbox-exec` feature");
    }
}

/// The group log the serve warning watcher reads: the global
/// `--groups-log` option when given, else the default file name —
/// resolved with the group commands' semantics (#2778; serve used
/// to hardcode the default and ignore the option).
/// The transport set this node currently advertises (#8214
/// slice 4): its endpoint's direct UDP socket addresses and its
/// home relay, in the #5671 fallback order (direct first, relay
/// second). Recomputed from the live endpoint address, so a
/// watcher re-minting on change always signs the current set.
pub(super) fn ad_transports(
    endpoint: &iroh::endpoint::Endpoint,
) -> Vec<id_core::transport_advertisement::TransportEntry> {
    use id_core::transport_advertisement::{TransportEntry, TransportKind};
    let mut out = Vec::new();
    for addr in endpoint.addr().addrs {
        match addr {
            iroh::TransportAddr::Ip(socket) => out.push(TransportEntry {
                kind: TransportKind::Udp,
                endpoint: socket.to_string(),
                priority: 10,
                broker: None,
            }),
            iroh::TransportAddr::Relay(url) => out.push(TransportEntry {
                kind: TransportKind::RelayUdp,
                endpoint: url.to_string(),
                priority: 20,
                broker: None,
            }),
            _ => {}
        }
    }
    out
}

/// Unix seconds now, for advertisement minting.
pub(super) fn ad_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub(super) fn serve_groups_log_path(path: Option<PathBuf>) -> PathBuf {
    crate::commands::group::log_path(path)
}

/// Starts the serve process.
///
/// Initializes the Iroh endpoint, blob store, protocol handlers, and
/// (optionally) gossip-based peer discovery, then waits for incoming
/// connections until interrupted with Ctrl+C.
///
/// # Arguments
///
/// * `ephemeral` - If `true`, use in-memory storage (lost on exit)
/// * `no_relay` - If `true`, disable relay servers (direct connections only)
/// * `no_gossip` - If `true`, disable gossip/DHT peer discovery entirely
/// * `web` - If `true`, start the web interface (requires `web` feature)
/// * `port` - Port for the web interface (default 3000)
/// * `bootstrap` - Additional node IDs for manual peer bootstrapping
/// * `topic` - Custom gossip topic name (default: from `defaults.json` or `DEFAULT_TOPIC`)
/// * `topic_secret` - Custom shared secret for topic access control
/// * `no_default_bootstrap` - If `true`, skip default bootstrap nodes from `defaults.json`
/// * `no_default_topic` - If `true`, skip file topic/secret defaults
///
/// # Behavior
///
/// 1. Loads or creates the node keypair
/// 2. Opens the blob store (persistent or ephemeral)
/// 3. Creates the Iroh endpoint with DNS/Pkarr address lookup
/// 4. Creates peer discovery table
/// 5. Unless `no_gossip`: creates gossip instance, registers gossip ALPN,
///    joins topic via DHT, spawns announce/receive/cleanup tasks
/// 6. Registers `MetaProtocol` and `BlobsProtocol` handlers
/// 7. Optionally starts the web interface on the specified port
/// 8. Creates the lock file for local process discovery
/// 9. Waits for Ctrl+C
/// 10. Cleans up and exits
///
/// # Output
///
/// Prints the node ID, mode, and peer discovery status to stdout.
/// Status messages go to stderr.

pub(super) fn resolve_network_overrides(
    default_relay: id_core::connectivity::RelayPolicy,
    default_gossip: bool,
    no_relay: bool,
    gossip: bool,
    no_gossip: bool,
) -> (id_core::connectivity::RelayPolicy, bool) {
    let relay = if no_relay {
        id_core::connectivity::RelayPolicy::Disabled
    } else {
        default_relay
    };
    let gossip = gossip || (default_gossip && !no_gossip);
    (relay, gossip)
}

#[cfg(all(test, feature = "world-state", unix))]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod http_request_settings_tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn binding_file_is_normalized_and_must_use_the_shared_host_allowlist() {
        // Oracle: id-caps' host-entry normalizer and binding validator define
        // the exact operator configuration accepted by the runtime.
        let root = tempfile::tempdir().unwrap();
        let bindings_path = root.path().join("bindings.json");
        let secret_dir = root.path().join("secrets");
        std::fs::create_dir(&secret_dir).unwrap();
        std::fs::set_permissions(&secret_dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        let bindings = serde_json::json!([{
            "entry": "API.Example.test:443",
            "header": "Authorization",
            "secret": "api-token"
        }]);
        std::fs::write(&bindings_path, serde_json::to_vec(&bindings).unwrap()).unwrap();

        let settings = http_request_settings(
            &["api.example.test:443".to_owned()],
            Some(&bindings_path),
            Some(secret_dir.clone()),
        )
        .unwrap();
        assert_eq!(
            settings.hosts,
            std::collections::BTreeSet::from(["api.example.test:443".to_owned()])
        );
        assert_eq!(settings.bindings.len(), 1);
        assert_eq!(settings.bindings[0].entry, "api.example.test:443");
        assert_eq!(settings.bindings[0].header, "authorization");
        assert_eq!(settings.bindings[0].secret, "api-token");
        assert_eq!(settings.secret_dir.as_deref(), Some(secret_dir.as_path()));

        let refused = http_request_settings(
            &["other.example.test:443".to_owned()],
            Some(&bindings_path),
            Some(secret_dir),
        );
        assert!(refused.is_err(), "binding outside the allowlist must fail");
    }
}
