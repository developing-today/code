//! World inspection, run limits, opening, snapshots and import for
//! host mode. Extracted from `host.rs` for the production-line guard
//! (#1411): moves only, no behaviour change.

use super::*;

/// One world's facts for `id host inspect` (#10696), read from the host
/// file and the world directory without opening the world for serving.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct WorldInspection {
    /// World name (directory name).
    pub name: String,
    /// The data root the host file describes.
    pub data_root: PathBuf,
    /// The world's directory under the data root.
    pub dir: PathBuf,
    /// Recorded lifecycle state.
    pub state: LifecycleState,
    /// Recorded transitions, oldest first.
    pub history: Vec<StateChange>,
    /// Pinned always-live by an operator.
    pub pinned: bool,
    /// How the world wakes from asleep.
    pub wake: WakeMode,
    /// The journal's entry count, version and torn tail, when it parses.
    pub journal: Option<JournalFacts>,
    /// Why the journal could not be read, when it could not.
    pub journal_error: Option<String>,
    /// Module files under `modules/`.
    pub module_count: u64,
    /// The world's storage row, as `id host list` shows it.
    pub storage: WorldCensus,
    /// What the last restart replay found, when there was one.
    pub last_recovery: Option<RecoveryRecord>,
    /// The ceilings `id host run` replays and serves the world under.
    pub ceilings: HostCeilings,
    /// The world's disk limit, when an operator set one (#13748).
    pub disk_limit_bytes: Option<u64>,
    /// The world holds more than its disk limit, so it may not wake.
    pub over_disk_limit: bool,
    /// The CPU and memory bounds the world runs under (#13748). `None`
    /// when its journal does not parse or its requested profile cannot
    /// be resolved, which the open would refuse too.
    pub run_limits: Option<WorldRunLimits>,
    /// What the world may send off the host (#13748).
    pub egress: WorldEgress,
}

/// What one hosted world may send off the host (#13748).
///
/// A world's outbound HTTP paths are `http.fetch` and `http.request`,
/// bounded by the host's fetch allowlist. A host-mode data root leaves
/// that list empty, so a hosted world makes no outbound HTTP request by
/// default. Credential bindings, when configured, add a host-only secret
/// to the named request header for that exact allowlist entry; the binding
/// value is never reported here. Session traffic to a world's own clients
/// is not egress.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct WorldEgress {
    /// Hosts `http.fetch` and `http.request` may reach; empty means no
    /// outbound HTTP request.
    pub http_fetch_hosts: Vec<String>,
    /// Most fetch attempts in one rate window.
    pub fetches_per_window: u64,
    /// The rate window, in milliseconds.
    pub window_ms: u64,
    /// Largest request URL, in bytes.
    pub request_url_bytes: u64,
    /// Largest response body read, in bytes.
    pub response_bytes: u64,
}

impl WorldEgress {
    /// The egress bounds `world` sets.
    pub fn of(world: &WorldLimits) -> Self {
        let wide = |n: usize| u64::try_from(n).unwrap_or(u64::MAX);
        Self {
            http_fetch_hosts: world.http_fetch_hosts.iter().cloned().collect(),
            fetches_per_window: wide(crate::world_caps::MAX_HTTP_FETCH_BURST),
            window_ms: crate::world_caps::HTTP_FETCH_RATE_WINDOW_MS,
            request_url_bytes: wide(crate::world_caps::MAX_HTTP_FETCH_URL_BYTES),
            response_bytes: wide(crate::world_caps::MAX_HTTP_FETCH_RESPONSE_BYTES),
        }
    }
}

/// The CPU and memory bounds one world runs under (#13748).
///
/// One authority sets them: the world's own requested execution profile,
/// read from its journal, resolved beneath the host's runtime ceilings by
/// the same [`WorldExecutionProfile::resolve`] the opener runs. The host
/// keeps no second counter for CPU or memory, so the two cannot disagree.
/// A request can only lower a bound, never raise it past the host's.
///
/// CPU is metered as Wasm fuel per guest call (and a CPU-seconds cap for
/// a native worker), shared fairly between worlds by the guest burn
/// scheduler; a world over a bound has that call refused, and the world
/// stays live. Memory is the world's whole logical memory budget, whose
/// over-limit charges are refused the same way.
///
/// [`WorldExecutionProfile::resolve`]: crate::world_limits::WorldExecutionProfile::resolve
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct WorldRunLimits {
    /// Wasm fuel per guest call; `None` in a build without the sandbox.
    pub wasm_fuel: Option<u64>,
    /// Wasm linear memory per instance, in bytes; `None` without the sandbox.
    pub wasm_memory_bytes: Option<u64>,
    /// CPU seconds per native worker.
    pub native_cpu_seconds: u64,
    /// Address space per native worker, in bytes.
    pub native_memory_bytes: u64,
    /// The world's whole logical memory budget, in bytes.
    pub total_memory_bytes: u64,
}

impl WorldRunLimits {
    /// The bounds `profile` resolves to beneath `hard`; `None` means the
    /// world never asked, so every bound is the host's.
    ///
    /// # Errors
    ///
    /// Fails for a requested bound that [`WorldExecutionProfile::validate`]
    /// refuses.
    ///
    /// [`WorldExecutionProfile::validate`]: crate::world_limits::WorldExecutionProfile::validate
    pub fn resolve(
        profile: Option<crate::world_limits::WorldExecutionProfile>,
        hard: RuntimeLimits,
    ) -> Result<Self> {
        let resolved = profile.unwrap_or_default().resolve(hard)?;
        #[cfg(feature = "sandbox-exec")]
        let (wasm_fuel, wasm_memory_bytes) = (
            Some(resolved.sandbox.fuel),
            Some(u64::try_from(resolved.sandbox.memory_bytes)?),
        );
        #[cfg(not(feature = "sandbox-exec"))]
        let (wasm_fuel, wasm_memory_bytes) = (None, None);
        Ok(Self {
            wasm_fuel,
            wasm_memory_bytes,
            native_cpu_seconds: resolved.native.cpu_seconds,
            native_memory_bytes: resolved.native.memory_bytes,
            total_memory_bytes: resolved.total_memory_bytes,
        })
    }
}

/// The ceilings a [`Supervisor`] replays and serves every world under:
/// the per-world bounds and the world's whole memory budget (#10696).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct HostCeilings {
    /// Most active capabilities in the world.
    pub participants: u64,
    /// Longest chat message, in bytes.
    pub chat_bytes: u64,
    /// Largest game input, in bytes.
    pub input_bytes: u64,
    /// Largest presentation text a program returns, in bytes.
    pub presentation_bytes: u64,
    /// Largest snapshot frame, in bytes.
    pub snapshot_bytes: u64,
    /// Recent events kept for reconnect catch-up.
    pub retained_events: u64,
    /// Events between program checkpoints; `0` turns checkpoints off.
    pub checkpoint_every: u64,
    /// The world's whole memory budget, in bytes.
    pub total_memory_bytes: u64,
}

impl HostCeilings {
    /// The ceilings that `world` and `runtime` set.
    pub fn of(world: &WorldLimits, runtime: &RuntimeLimits) -> Self {
        let wide = |n: usize| u64::try_from(n).unwrap_or(u64::MAX);
        Self {
            participants: wide(world.participants),
            chat_bytes: wide(world.chat_bytes),
            input_bytes: wide(world.input_bytes),
            presentation_bytes: wide(world.presentation_bytes),
            snapshot_bytes: wide(world.snapshot_bytes),
            retained_events: wide(world.retained_events),
            checkpoint_every: world.checkpoint_every,
            total_memory_bytes: runtime.total_memory_bytes,
        }
    }

    /// The ceilings a [`Supervisor`] uses.
    pub fn host() -> Self {
        let (world, runtime) = host_limits();
        Self::of(&world, &runtime)
    }
}

/// The limits a [`Supervisor`] replays and serves every world under.
pub(super) fn host_limits() -> (WorldLimits, RuntimeLimits) {
    (WorldLimits::default(), RuntimeLimits::default())
}

/// Replay the world `name` in the data root `root` under the host's
/// limits, without recording or holding it.
///
/// # Errors
///
/// Fails for a name that cannot be a world directory, a missing world
/// directory, a corrupt existing host file, a catalog/journal partition
/// mismatch, and a replay failure. An absent catalog remains unassigned;
/// a journal's binding never supplies authority missing from the catalog.
pub async fn open_in_root(root: &Path, name: &str) -> Result<(WorldService, OpenReport)> {
    validate_name(name)?;
    let file = if HostFile::path_for(root).try_exists()? {
        Some(HostFile::load(root)?)
    } else {
        None
    };
    let jurisdiction = file
        .as_ref()
        .and_then(|file| file.worlds.get(name))
        .and_then(WorldRecord::jurisdiction);
    open_in_root_with_jurisdiction(root, name, jurisdiction).await
}

// Both standalone replay and supervisor transitions use the catalog's label,
// never a request or the journal sidecar. The journal rechecks under its lock
// before reading/recovering bytes or opening ancillary world stores.
pub(crate) async fn open_in_root_with_jurisdiction(
    root: &Path,
    name: &str,
    jurisdiction: Option<&str>,
) -> Result<(WorldService, OpenReport)> {
    validate_name(name)?;
    crate::host_replica::check_no_replica_collision_for_dir(root, name)?;
    let dir = root.join(name);
    anyhow::ensure!(dir.is_dir(), "no world named {name:?} in this data root");
    let (world_limits, runtime_limits) = host_limits();
    let service = |handle: WorldHandle| WorldService::new(handle, None);
    let opened = match jurisdiction {
        Some(jurisdiction) => {
            open_world_in_partition(
                &dir,
                name,
                jurisdiction,
                world_limits,
                runtime_limits,
                None,
                service,
            )
            .await
        }
        None => open_world(&dir, name, world_limits, runtime_limits, service).await,
    };
    let (service, report) = opened.with_context(|| format!("replaying world {name:?}"))?;
    let graph_services = std::sync::Arc::new(
        crate::world_native::graph_services::OwnedGraphHostServices::for_world_dir(&dir, name)
            .with_context(|| format!("opening graph index for world {name:?}"))?,
    );
    service
        .world()
        .attach_graph_services(Some(graph_services))
        .await;
    Ok((service, report))
}

/// Inspect `name` in the data root `root` that `file` describes, reading
/// only the host file record and the world directory: nothing is opened
/// for serving, replayed or written.
///
/// # Errors
///
/// Fails when the host file has no world called `name`. A journal that
/// does not parse is reported in [`WorldInspection::journal_error`], not
/// as an error, so a damaged world can still be inspected.
pub fn inspect_world(root: &Path, file: &HostFile, name: &str) -> Result<WorldInspection> {
    // A recorded name that is not a plain directory name must never
    // reach the `root.join(name)` below (#25201): a host file carrying
    // `../elsewhere` would otherwise make inspection read outside
    // `root`.
    validate_name(name)?;
    let record = file
        .worlds
        .get(name)
        .with_context(|| format!("no world {name:?} in data root {}", root.display()))?;
    let dir = root.join(name);
    let (journal, journal_error) = match journal_facts(&dir.join(JOURNAL_FILE)) {
        Ok(facts) => (Some(facts), None),
        Err(error) => (None, Some(format!("{error:#}"))),
    };
    let module_count = inventory(&dir, WalkLimits::default())
        .map(|inv| inv.modules.files)
        .unwrap_or(0);
    let storage = census_of(root, file)
        .worlds
        .into_iter()
        .find(|row| row.name == name)
        .unwrap_or_default();
    let run_limits = journal
        .as_ref()
        .and_then(|facts| WorldRunLimits::resolve(facts.execution_profile, host_limits().1).ok());
    Ok(WorldInspection {
        name: name.to_owned(),
        data_root: file.data_root.clone(),
        dir,
        state: record.state,
        history: record.history.clone(),
        pinned: record.pinned,
        wake: record.wake,
        journal,
        journal_error,
        module_count,
        storage,
        last_recovery: record.last_recovery.clone(),
        ceilings: HostCeilings::host(),
        disk_limit_bytes: record.disk_limit_bytes,
        over_disk_limit: check_disk_limit(root, name, record).is_err(),
        run_limits,
        egress: WorldEgress::of(&host_limits().0),
    })
}

/// The answer body for a pin or wake-mode change: the world's settings as
/// the host file now records them.
///
/// # Errors
///
/// Fails for a world the file does not record.
pub fn settings_body(file: &HostFile, world: &str) -> Result<serde_json::Value> {
    let record = file
        .worlds
        .get(world)
        .with_context(|| format!("no world {world:?} in this data root"))?;
    let mut body = serde_json::json!({
        "world": world,
        "state": record.state,
        "pinned": record.pinned,
        "wake": record.wake,
        "disk_limit_bytes": record.disk_limit_bytes,
    });
    // Partition facts (#3898) appear only once bound, so an unbound world's
    // settings read as before.
    if let Some(jurisdiction) = record.jurisdiction() {
        body["jurisdiction"] = serde_json::json!(jurisdiction);
    }
    if !record.regions.is_empty() {
        body["regions"] = serde_json::json!(record.regions);
    }
    Ok(body)
}

/// Take a due snapshot set of a live world, then prune its sets (#13739).
///
/// A set of `name` is exported from `service` when `policy` says one is
/// due at `now_secs`. Both `id host run` and a serving node (`id serve
/// --world-host`) call this from their schedule.
///
/// A world whose journal has not grown since its newest set gets the
/// fresh set in place of that one. A failed export leaves no partial set
/// behind: it is written under a name that is not a set, then renamed.
///
/// # Errors
///
/// When the snapshot directory cannot be listed or created, the export
/// fails, a set cannot be renamed or removed, or the rename cannot be
/// made durable. What was taken and removed before the failure is
/// recorded in `run`.
pub async fn snapshot_live_world(
    service: &WorldService,
    key: &SigningKey,
    name: &str,
    policy: &SnapshotPolicy,
    snapshot_root: &Path,
    now_secs: u64,
    run: &mut SnapshotRun,
) -> Result<()> {
    snapshot_live_world_with_dir_sync(
        service,
        key,
        name,
        policy,
        snapshot_root,
        now_secs,
        run,
        &sync_snapshot_parent_dir,
    )
    .await
}

/// Make the rename of a snapshot set file durable by syncing its parent
/// directory (#16320), mirroring `sync_export_parent_dir` (#16179) and
/// [`HostFile::save`]: without it, a power loss can lose the renamed set
/// even though the snapshot pass returned `Ok`. The export's own sync
/// covers its `partial -> taking` rename, not this `taking -> set` one.
/// Best-effort no-op off unix, mirroring the `#[cfg(unix)]` shape in
/// `world_export.rs`.
///
/// # Errors
///
/// The parent directory cannot be opened, or its sync fails.
pub(super) fn sync_snapshot_parent_dir(path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        let parent = match path.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent,
            _ => Path::new("."),
        };
        std::fs::File::open(parent)
            .and_then(|dir| dir.sync_all())
            .with_context(|| format!("fsync snapshot directory {}", parent.display()))?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

/// [`snapshot_live_world`] with the parent-directory sync step
/// supplied, split out so tests can fault-inject a sync failure (the
/// same shape as the #16058/#16131/#16140 durability tests).
#[allow(clippy::too_many_arguments)]
pub(super) async fn snapshot_live_world_with_dir_sync(
    service: &WorldService,
    key: &SigningKey,
    name: &str,
    policy: &SnapshotPolicy,
    snapshot_root: &Path,
    now_secs: u64,
    run: &mut SnapshotRun,
    sync_dir: &(dyn Fn(&Path) -> Result<()> + Send + Sync),
) -> Result<()> {
    let sets = list_sets(snapshot_root, name)?;
    let previous = sets.last().cloned();
    if !is_due(policy, previous.as_ref(), now_secs) {
        return Ok(());
    }
    let dir = world_snapshot_dir(snapshot_root, name)?;
    std::fs::create_dir_all(&dir)
        .with_context(|| format!("creating snapshot directory {}", dir.display()))?;
    let taking = dir.join(format!(".{now_secs:020}.taking"));
    let manifest = export_world_to_file(service, key, &taking).await?;
    let path = dir.join(set_file_name(now_secs, manifest.entries));
    std::fs::rename(&taking, &path)
        .with_context(|| format!("renaming {} to {}", taking.display(), path.display()))?;
    // Make the rename itself durable before recording the take: the
    // directory entry is synced after the rename, and a sync failure
    // is propagated rather than acking a non-durable snapshot (#16320).
    sync_dir(&path)?;
    let bytes = std::fs::metadata(&path).map_or(0, |meta| meta.len());
    let taken = SnapshotSet {
        world: name.to_owned(),
        path,
        at_secs: now_secs,
        entries: manifest.entries,
        bytes,
    };
    run.taken.push(taken.clone());
    let mut after = sets;
    // An unchanged journal: the new set replaces the newest one. Entry
    // count alone does not prove "unchanged" — checkpoint compaction
    // rewrites the journal, so a different journal can carry the same
    // count (#16134). Compare the journal digest recorded in each
    // set's export manifest; a previous set whose manifest cannot be
    // read is kept, never deleted on a guess.
    if let Some(previous) = previous.filter(|set| set.entries == manifest.entries) {
        let previous_digest = read_export_manifest(&previous.path)
            .await
            .map(|previous_manifest| Some(previous_manifest.journal_digest))
            .unwrap_or(None);
        // `None` here means the manifest could not be read at all (the
        // helper's legacy fallback is `Some("")` from a manifest with
        // no digest field): keep the set rather than delete on a guess.
        if previous_digest.is_some()
            && replaces_previous(
                previous.entries,
                previous_digest.as_deref(),
                manifest.entries,
                &manifest.journal_digest,
            )
        {
            remove_sets(std::slice::from_ref(&previous))?;
            after.pop();
            run.removed.push(previous);
        }
    }
    after.push(taken);
    let plan = prune_plan(&after, policy, now_secs);
    remove_sets(&plan)?;
    run.removed.extend(plan);
    Ok(())
}

/// The answer body for a snapshot-policy change: the policy `world`
/// follows (or the host-wide default when `world` is `None`), where sets
/// live, and the world's sets on disk.
///
/// # Errors
///
/// Fails for a world the file does not record.
pub fn snapshot_settings_body(
    root: &Path,
    file: &HostFile,
    world: Option<&str>,
) -> Result<serde_json::Value> {
    let snapshot_root = file.snapshot_root(root);
    let Some(name) = world else {
        return Ok(serde_json::json!({
            "world": null,
            "policy": file.snapshots.unwrap_or(SnapshotPolicy::OFF),
            "dir": snapshot_root,
        }));
    };
    let record = file
        .worlds
        .get(name)
        .with_context(|| format!("no world {name:?} in this data root"))?;
    let sets = list_sets(&snapshot_root, name)?;
    let dir = world_snapshot_dir(&snapshot_root, name)?;
    Ok(serde_json::json!({
        "world": name,
        "state": record.state,
        "policy": file.snapshot_policy(name),
        "own_policy": record.snapshots.is_some(),
        "dir": dir,
        "sets": sets,
    }))
}

/// Name of the host's signing key inside a data root: the Ed25519 key
/// that signs world exports, readable by its owner alone.
pub const HOST_KEY_NAME: &str = "host.key";

/// Restore the export at `path` into `root/<world>`, the world the
/// export names, without recording it.
///
/// Cross-host import semantics (#20627, decided): a world ID the
/// target root already records is REFUSED — reject is the only
/// collision outcome. Fork-to-a-new-identity is not offered: the
/// export's signed frames verify against the journal's `Created`
/// identity, so a renamed restore would be a different world wearing
/// the old world's signed history. Overwrite-under-operator-
/// confirmation is not offered either: it would destroy the resident
/// world's journal in place and fight the deletion-tombstone
/// contract below. An operator who means to replace a world archives
/// or deletes it first (deletion leaves the tombstone, which then
/// refuses stale exports on its own terms) and imports after.
pub(crate) async fn restore_export_dir(
    root: &Path,
    file: &HostFile,
    path: &Path,
    pinned_source: [u8; 32],
) -> Result<ExportManifest> {
    let manifest = read_export_manifest(path).await?;
    validate_name(&manifest.world)?;
    crate::host_replica::check_no_replica_collision(root, &manifest.world, Some(&manifest.world))?;
    if file.worlds.contains_key(&manifest.world) {
        bail!(
            "world {:?} is already in this data root: archive or move it before restoring",
            manifest.world
        );
    }
    // The deletion refusal (#18856 contract §3.4): a world deleted
    // everywhere leaves a tombstone in this root's drill record, and
    // an export at or below the tombstone's head must not resurrect
    // it. Both restore paths — the direct import and the running
    // host's control handler — converge here, so the check lives
    // here, at the host layer that knows the root; `import_world`
    // itself stays root-agnostic (a drill's scratch restore sits
    // outside every data root and is never refused).
    if let Some(tombstone) =
        crate::host_drill::tombstone_refusal(root, &manifest.world, manifest.entries)?
    {
        bail!(
            "world {:?} was deleted from this data root at journal head {} \
             (tombstone recorded at {}); this export covers head {} and restoring \
             it would undo the deletion",
            manifest.world,
            tombstone.journal_head,
            tombstone.at_secs,
            manifest.entries
        );
    }
    import_world_from_file(path, &root.join(&manifest.world), pinned_source).await
}

/// Restore the export file `path`, signed by `pinned_source`, into the data
/// root `root` with no host running: the world directory is written and
/// the host file records the world asleep, adopted by `actor`.
///
/// # Errors
///
/// Fails for a world name that cannot be a directory, a world the host
/// file already records, an existing world directory, a world whose
/// deletion tombstone in this root covers the export's head (#18856
/// contract §3.4), and as [`import_world_from_file`]; the host file is
/// unchanged then.
pub async fn import_into_root(
    root: &Path,
    path: &Path,
    pinned_source: [u8; 32],
    actor: &str,
) -> Result<ExportManifest> {
    let mut file = HostFile::read_or_rebuild(root)?;
    let manifest = restore_export_dir(root, &file, path, pinned_source).await?;
    file.adopt(root, &manifest.world, actor)?;
    file.save(root)?;
    Ok(manifest)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod proptests {
    use proptest::prelude::*;

    use super::*;

    proptest! {
        #[test]
        fn world_egress_of_preserves_allowlist_and_static_caps(
            hosts in prop::collection::btree_set("[a-z0-9-]{1,12}\\.example\\.com", 0..8),
        ) {
            let mut limits = WorldLimits::default();
            limits.http_fetch_hosts = hosts.clone();
            let egress = WorldEgress::of(&limits);

            let expected_hosts: Vec<String> = hosts.into_iter().collect();
            prop_assert_eq!(egress.http_fetch_hosts, expected_hosts);
            prop_assert_eq!(
                egress.fetches_per_window,
                u64::try_from(crate::world_caps::MAX_HTTP_FETCH_BURST).unwrap_or(u64::MAX)
            );
            prop_assert_eq!(egress.window_ms, crate::world_caps::HTTP_FETCH_RATE_WINDOW_MS);
            prop_assert_eq!(
                egress.request_url_bytes,
                u64::try_from(crate::world_caps::MAX_HTTP_FETCH_URL_BYTES).unwrap_or(u64::MAX)
            );
            prop_assert_eq!(
                egress.response_bytes,
                u64::try_from(crate::world_caps::MAX_HTTP_FETCH_RESPONSE_BYTES).unwrap_or(u64::MAX)
            );
        }

        #[test]
        fn host_ceilings_of_matches_world_and_runtime_limits(
            participants in 1_usize..4096_usize,
            chat_bytes in 1_usize..65_536_usize,
            input_bytes in 1_usize..65_536_usize,
            presentation_bytes in 1_usize..65_536_usize,
            snapshot_bytes in 1_usize..65_536_usize,
            retained_events in 0_usize..4096_usize,
            checkpoint_every in any::<u64>(),
            total_memory_bytes in 1_u64..1_000_000_000_u64,
        ) {
            let mut world = WorldLimits::default();
            world.participants = participants;
            world.chat_bytes = chat_bytes;
            world.input_bytes = input_bytes;
            world.presentation_bytes = presentation_bytes;
            world.snapshot_bytes = snapshot_bytes;
            world.retained_events = retained_events;
            world.checkpoint_every = checkpoint_every;

            let mut runtime = RuntimeLimits::default();
            runtime.total_memory_bytes = total_memory_bytes;

            let ceilings = HostCeilings::of(&world, &runtime);
            prop_assert_eq!(ceilings.participants, participants as u64);
            prop_assert_eq!(ceilings.chat_bytes, chat_bytes as u64);
            prop_assert_eq!(ceilings.input_bytes, input_bytes as u64);
            prop_assert_eq!(ceilings.presentation_bytes, presentation_bytes as u64);
            prop_assert_eq!(ceilings.snapshot_bytes, snapshot_bytes as u64);
            prop_assert_eq!(ceilings.retained_events, retained_events as u64);
            prop_assert_eq!(ceilings.checkpoint_every, checkpoint_every);
            prop_assert_eq!(ceilings.total_memory_bytes, total_memory_bytes);
        }

        #[test]
        fn world_run_limits_resolve_never_exceeds_host_hard_ceilings(
            req_total_mem in prop::option::of(1_u64..=1_000_000_000_u64),
            req_native_cpu in prop::option::of(1_u64..=3600_u64),
        ) {
            let hard = RuntimeLimits::default();
            let baseline = WorldRunLimits::resolve(None, hard).unwrap();
            prop_assert_eq!(baseline.total_memory_bytes, hard.total_memory_bytes);
            prop_assert_eq!(baseline.native_cpu_seconds, hard.native.cpu_seconds);
            prop_assert_eq!(baseline.native_memory_bytes, hard.native.memory_bytes);

            let mut profile = crate::world_limits::WorldExecutionProfile::default();
            profile.total_memory_bytes = req_total_mem;
            profile.native_cpu_seconds = req_native_cpu;
            let resolved = WorldRunLimits::resolve(Some(profile), hard).unwrap();
            prop_assert!(resolved.total_memory_bytes <= hard.total_memory_bytes);
            prop_assert!(resolved.native_cpu_seconds <= hard.native.cpu_seconds);
            prop_assert!(resolved.native_memory_bytes <= hard.native.memory_bytes);
            if let Some(req) = req_total_mem {
                prop_assert_eq!(resolved.total_memory_bytes, req.min(hard.total_memory_bytes));
            }
            if let Some(req) = req_native_cpu {
                prop_assert_eq!(resolved.native_cpu_seconds, req.min(hard.native.cpu_seconds));
            }
        }
    }
}
