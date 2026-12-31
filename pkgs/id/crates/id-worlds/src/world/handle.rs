/// Cloneable, serialized access to a world core. Every request passes through
/// one actor task, which defines the authoritative event order.
#[derive(Clone, Debug)]
pub struct WorldHandle {
    /// Immutable identity captured from the actor core, not its hub alias.
    world_id: Arc<str>,
    commands: mpsc::Sender<WorldCommand>,
    events: fanout::EventFanout,
    revocations: broadcast::Sender<u64>,
    records: watch::Receiver<(u64, Arc<Records>)>,
    view_changed: watch::Receiver<u64>,
    /// The world's host metrics registry (F11.7), shared with the actor
    /// and the session layer.
    metrics: WorldMetrics,
    /// The world's retained audit log (F12.6), shared with the actor
    /// and the session layer.
    audit: WorldAuditLog,
    /// The world's client-provider broker (F13.7 step 3), shared with
    /// the actor and the session layer.
    provider_broker: ProviderBroker,
    /// Whether the actor runs in F12.13 read-only replica mode.
    read_only: bool,
    /// Verified watermark metadata for read-only replicas (#20628); `None` for writers.
    replica_status: Option<Arc<ReplicaStatus>>,
    /// The F12.14 portal transport sink (code#1068), shared by all
    /// clones of this handle. It lives here, not on the actor, so
    /// send orchestration runs outside the actor's command loop:
    /// a send never waits on a peer actor while holding its own
    /// loop (the bidirectional/self-send deadlock CodeRabbit
    /// flagged on PR #10840).
    portal_delivery: PortalDeliverySlot,
}

use super::*;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use anyhow::Result;
use tokio::sync::{broadcast, mpsc, oneshot, watch};

use crate::world_caps::{CapsReport, DeviceManifest};
#[cfg(feature = "sandbox-exec")]
use crate::world_function_tick::FunctionTickDriver;
#[cfg(feature = "sandbox-exec")]
use crate::world_intent::IntentResolver;

mod admission;
mod portal;

/// Only a successful viewer projection can construct this delivery.
pub(crate) struct ProjectedLive(Arc<LiveEvent>);

impl ProjectedLive {
    pub(crate) fn live(&self) -> &LiveEvent {
        &self.0
    }
}

#[derive(Default)]
struct FunctionTickRuntimeInit {
    #[cfg(feature = "sandbox-exec")]
    restored: Option<(FunctionTickDriver, IntentResolver)>,
}

impl WorldHandle {
    /// Spawn a world actor on the current Tokio runtime.
    pub fn spawn(core: WorldCore) -> Self {
        Self::spawn_with_program(core, Box::<EmptyWorldProgram>::default())
    }

    /// Spawn a world actor with an executable program. Only the actor owns
    /// the program instance, so calls are serialized with world mutations.
    pub fn spawn_with_program(core: WorldCore, program: Box<dyn WorldProgram>) -> Self {
        Self::spawn_durable(core, program, None)
    }

    /// Spawn a world actor for a world restored from durable state (see
    /// [`crate::world_store::open_world`]). Request ids the restored program
    /// already lists in `wants` are refused with `actor_denied` / `restarted`
    /// instead of re-executed: they may have run before the restart, and
    /// `handled_requests` is memory-only, so the actor cannot tell done from
    /// never-run. Requests the program issues after the open execute
    /// normally.
    pub fn spawn_restored(
        core: WorldCore,
        program: Box<dyn WorldProgram>,
        journal: Option<Box<dyn WorldJournal>>,
        device_manifest: Option<DeviceManifest>,
    ) -> Self {
        Self::spawn_durable_inner(
            core,
            program,
            journal,
            false,
            HashMap::new(),
            device_manifest,
            true,
        )
    }

    /// Spawn a restored writer with its previously installed host-private
    /// function runtime already attached, before the actor can process its
    /// next tick.
    #[cfg(feature = "sandbox-exec")]
    pub(crate) fn spawn_restored_with_function_tick_runtime(
        core: WorldCore,
        program: Box<dyn WorldProgram>,
        journal: Option<Box<dyn WorldJournal>>,
        device_manifest: Option<DeviceManifest>,
        restored: Option<(FunctionTickDriver, IntentResolver)>,
    ) -> Self {
        Self::spawn_durable_inner_gated_with_function_tick_runtime(
            core,
            program,
            journal,
            false,
            HashMap::new(),
            device_manifest,
            true,
            None,
            FunctionTickRuntimeInit { restored },
        )
    }

    /// Spawn a world actor that journals every mutation before acknowledging
    /// it. `program` must already reflect the journal (see
    /// [`WorldCore::restore`]); the actor only appends.
    pub fn spawn_durable(
        core: WorldCore,
        program: Box<dyn WorldProgram>,
        journal: Option<Box<dyn WorldJournal>>,
    ) -> Self {
        Self::spawn_inner(core, program, journal, false, HashMap::new(), None)
    }

    /// Spawn a world actor whose host supplies a device manifest
    /// (#7942): the manifest is enumerated once, here at the adapter
    /// boundary, cached by the actor, and served by `device.info`
    /// for the life of the world — never re-enumerated per request.
    /// `None` keeps the historical behaviour: the host cannot
    /// describe its device and `device.info` refuses `unknown_cap`.
    pub fn spawn_with_device_manifest(
        core: WorldCore,
        program: Box<dyn WorldProgram>,
        device_manifest: Option<DeviceManifest>,
    ) -> Self {
        Self::spawn_durable_with_device_manifest(core, program, None, device_manifest)
    }

    /// [`Self::spawn_durable`] with a host-supplied device manifest
    /// (#7942); see [`Self::spawn_with_device_manifest`].
    pub fn spawn_durable_with_device_manifest(
        core: WorldCore,
        program: Box<dyn WorldProgram>,
        journal: Option<Box<dyn WorldJournal>>,
        device_manifest: Option<DeviceManifest>,
    ) -> Self {
        Self::spawn_inner(
            core,
            program,
            journal,
            false,
            HashMap::new(),
            device_manifest,
        )
    }

    /// The device manifest of a served host (#7942): a headless
    /// server process. It has no display, keys, sensors, or audio
    /// device of its own; programs reach it over the network.
    /// Hosts with real hardware describe themselves instead of
    /// using this.
    #[must_use]
    pub fn host_device_manifest() -> DeviceManifest {
        DeviceManifest {
            display: serde_json::json!({"kind": "headless"}),
            input: serde_json::json!({"keys": 0, "encoder": false, "pointer": false, "text_entry": "none"}),
            sensors: serde_json::json!({"gnss": null, "microphone": false, "camera": false}),
            audio: serde_json::json!({"out": null, "in": null}),
            network: serde_json::json!({"transport": "https"}),
        }
    }

    /// Spawn a replica actor over a verified, already-restored world.
    /// Local mutations and program side effects are refused; the replica
    /// carries no journal to append to. Only a core returned by
    /// [`WorldCore::restore_replica`] may be served this way.
    pub(crate) fn spawn_read_only(
        core: WorldCore,
        program: Box<dyn WorldProgram>,
        restored_presence: BTreeMap<u64, u64>,
    ) -> Result<Self> {
        if !core.replica_mode {
            anyhow::bail!("read-only actors require a replica-restored core");
        }
        let presence = restored_presence
            .into_iter()
            .map(|(id, count)| (id, usize::try_from(count).map_or(usize::MAX, |count| count)))
            .collect();
        Ok(Self::spawn_inner(core, program, None, true, presence, None))
    }

    /// As [`Self::spawn_read_only`], with a policy-B admission gate
    /// (F12.13 phase 5): the actor checks the gate before admitting a
    /// spectator who was not present at the verified cursor. A `None`
    /// gate is exactly [`Self::spawn_read_only`].
    pub(crate) fn spawn_read_only_with_admission(
        core: WorldCore,
        program: Box<dyn WorldProgram>,
        restored_presence: BTreeMap<u64, u64>,
        admission_gate: Option<ReplicaAdmissionGate>,
    ) -> Result<Self> {
        if !core.replica_mode {
            anyhow::bail!("read-only actors require a replica-restored core");
        }
        let presence = restored_presence
            .into_iter()
            .map(|(id, count)| (id, usize::try_from(count).map_or(usize::MAX, |count| count)))
            .collect();
        Ok(Self::spawn_durable_inner_gated(
            core,
            program,
            None,
            true,
            presence,
            None,
            false,
            admission_gate,
        ))
    }

    /// Attach verified watermark metadata to an already read-only replica handle (#20628).
    /// Never modifies `read_only` (never-promote remains structural).
    pub(crate) fn with_replica_status(mut self, status: ReplicaStatus) -> Result<Self> {
        anyhow::ensure!(self.read_only, "replica status requires a read-only handle");
        status.validate()?;
        self.replica_status = Some(Arc::new(status));
        Ok(self)
    }

    /// Whether this handle fronts a read-only replica actor.
    #[must_use]
    pub const fn is_read_only(&self) -> bool {
        self.read_only
    }

    /// Verified journal cursor if this handle fronts a read-only replica (#20628).
    #[must_use]
    pub fn replica_cursor(&self) -> Option<ReplicaCursor> {
        self.replica_status.as_deref().map(|status| status.cursor)
    }

    /// Verified watermark and never-promote posture if this handle fronts a replica (#20628).
    #[must_use]
    pub fn replica_status(&self) -> Option<&ReplicaStatus> {
        self.replica_status.as_deref()
    }

    /// Evaluate lag/staleness against a known writer head; `None` for writer handles (#20628).
    #[must_use]
    pub fn replica_staleness_against(
        &self,
        writer_head: impl std::borrow::Borrow<WriterHead>,
    ) -> Option<ReplicaStaleness> {
        self.replica_status
            .as_deref()
            .map(|status| status.staleness_against(writer_head.borrow()))
    }

    fn spawn_inner(
        core: WorldCore,
        mut program: Box<dyn WorldProgram>,
        journal: Option<Box<dyn WorldJournal>>,
        read_only: bool,
        presence: HashMap<u64, usize>,
        device_manifest: Option<DeviceManifest>,
    ) -> Self {
        Self::spawn_durable_inner(
            core,
            program,
            journal,
            read_only,
            presence,
            device_manifest,
            false,
        )
    }

    /// Request ids the program lists in `wants` right now. A restored open
    /// captures these so the actor can refuse (rather than re-execute) the
    /// pre-restart intent; see
    /// [`WorldActor::stale_wants_at_open`](super::WorldActor::stale_wants_at_open).
    ///
    /// Fail-closed (#20617): a capture failure — `wants()` returning an
    /// error, or `parse_wants` rejecting the `Some` text — is an error,
    /// never an empty set. `Ok(None)` (the program lists no wants) is the
    /// only empty capture. The caller at a restored open logs the error
    /// and marks the program unhealthy, so `after_change` executes no
    /// wants at all: a transient read failure or malformed wants at open
    /// time cannot silently disarm the #839 at-most-once refusal and let
    /// a pre-restart request execute when `wants` later reads cleanly.
    pub(crate) fn stale_wants_from(program: &mut dyn WorldProgram) -> Result<BTreeSet<String>> {
        let Some(text) = program.wants()? else {
            return Ok(BTreeSet::new());
        };
        let wants = crate::world_caps::parse_wants(&text)?;
        Ok(wants
            .requests
            .iter()
            .map(|request| request.id.clone())
            .collect())
    }

    fn spawn_durable_inner(
        core: WorldCore,
        program: Box<dyn WorldProgram>,
        journal: Option<Box<dyn WorldJournal>>,
        read_only: bool,
        presence: HashMap<u64, usize>,
        device_manifest: Option<DeviceManifest>,
        restored: bool,
    ) -> Self {
        Self::spawn_durable_inner_gated(
            core,
            program,
            journal,
            read_only,
            presence,
            device_manifest,
            restored,
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_durable_inner_gated(
        core: WorldCore,
        program: Box<dyn WorldProgram>,
        journal: Option<Box<dyn WorldJournal>>,
        read_only: bool,
        presence: HashMap<u64, usize>,
        device_manifest: Option<DeviceManifest>,
        restored: bool,
        admission_gate: Option<ReplicaAdmissionGate>,
    ) -> Self {
        Self::spawn_durable_inner_gated_with_function_tick_runtime(
            core,
            program,
            journal,
            read_only,
            presence,
            device_manifest,
            restored,
            admission_gate,
            FunctionTickRuntimeInit::default(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_durable_inner_gated_with_function_tick_runtime(
        core: WorldCore,
        mut program: Box<dyn WorldProgram>,
        journal: Option<Box<dyn WorldJournal>>,
        read_only: bool,
        presence: HashMap<u64, usize>,
        device_manifest: Option<DeviceManifest>,
        restored: bool,
        admission_gate: Option<ReplicaAdmissionGate>,
        function_tick_runtime: FunctionTickRuntimeInit,
    ) -> Self {
        let (commands, receiver) = mpsc::channel(256);
        let events = fanout::EventFanout::new();
        let (revocations, _) = broadcast::channel(256);
        let (replication_sender, _) = broadcast::channel(256);
        let (view_changed_sender, view_changed) = watch::channel(core.sequence);
        // Records are recomputed from the (restored) program, so they are a
        // pure function of the journal and need no storage of their own here.
        let mut program_healthy = true;
        let initial = match program_records(program.as_mut()) {
            Ok(records) => records.unwrap_or_default(),
            Err(error) => {
                tracing::error!("world program records failed: {error:#}");
                program_healthy = false;
                Records::new()
            }
        };
        let (records_sender, records) = watch::channel((core.sequence, Arc::new(initial)));
        // Schedules the journal left pending that are already due fire late.
        let now = core.clock().now_ms();
        let overdue_at_open: BTreeSet<String> = core
            .schedules
            .iter()
            .filter(|(_, schedule)| schedule.at_ms <= now)
            .map(|(id, _)| id.clone())
            .collect();
        let metrics = WorldMetrics::default();
        metrics.record_memory_budget(&MemoryBudgetSnapshot {
            limit_bytes: core.memory_budget.limit_bytes(),
            charged_bytes: core.memory_budget.charged_bytes(),
            high_water_bytes: core.memory_budget.high_water_bytes(),
            refusals: core.memory_budget.refusal_count(),
        });
        let audit = WorldAuditLog::new();
        let provider_broker = ProviderBroker::new(core.world_id.clone(), audit.clone());
        // A restored program's current `wants` predates the restart: its
        // request ids are captured now so the first `after_change` passes
        // refuse rather than re-execute them (see
        // [`WorldActor::stale_wants_at_open`]). Fresh worlds start empty.
        let stale_wants_at_open: BTreeSet<String> = if restored {
            match Self::stale_wants_from(program.as_mut()) {
                Ok(stale) => stale,
                Err(error) => {
                    // Fail closed (#20617): without a trustworthy capture
                    // the actor cannot tell pre-restart intent from fresh
                    // intent, so it must execute no wants at all. Marking
                    // the program unhealthy (the same treatment a records
                    // failure gets above) makes `after_change` refuse to
                    // serve wants until a healthy reopen, and the named
                    // error keeps the disarmed guard visible to operators.
                    tracing::error!("world stale-wants capture failed at restored open: {error:#}");
                    program_healthy = false;
                    BTreeSet::new()
                }
            }
        } else {
            BTreeSet::new()
        };
        #[cfg(feature = "sandbox-exec")]
        let (function_tick_driver, intent_resolver) = function_tick_runtime
            .restored
            .map_or((None, None), |(driver, resolver)| {
                (Some(driver), Some(resolver))
            });
        #[cfg(not(feature = "sandbox-exec"))]
        let _ = function_tick_runtime;
        #[cfg(feature = "sandbox-exec")]
        let function_tick_runtime_dir = journal
            .as_ref()
            .and_then(|journal| journal.host_private_state_dir())
            .map(std::path::Path::to_path_buf);
        let world_id = Arc::from(core.world_id());
        let actor = WorldActor {
            core,
            program,
            journal,
            #[cfg(feature = "sandbox-exec")]
            function_tick_driver,
            #[cfg(feature = "sandbox-exec")]
            intent_resolver,
            #[cfg(feature = "sandbox-exec")]
            function_tick_runtime_dir,
            metrics: metrics.clone(),
            audit: audit.clone(),
            provider_broker: provider_broker.clone(),
            storage_failed: false,
            read_only,
            program_healthy,
            pending_transfer_replays: Vec::new(),
            view_failures: 0,
            compaction_off: false,
            event_sender: events.clone(),
            revocation_sender: revocations.clone(),
            records_sender,
            replication_sender,
            view_changed: view_changed_sender,
            presence,
            active_subs: BTreeSet::new(),
            handled_requests: BTreeSet::new(),
            pending_results: std::collections::VecDeque::new(),
            fuel_retry_not_before: None,
            pending_forms: BTreeMap::new(),
            denied_subs: BTreeSet::new(),
            ticks: BTreeMap::new(),
            overdue_at_open,
            stale_wants_at_open,
            acting: None,
            acting_session: None,
            acting_account: None,
            acting_device_input: None,
            command_refused: false,
            device_manifest,
            location_consent: crate::world_caps::LocationConsent::ConsentRequired,
            location_fix: None,
            location_fix_received_at: None,
            loc_watches: BTreeMap::new(),
            ws_clients: super::ws_client::WsClients::default(),
            schedule_delivery: None,
            graph_services: None,
            portal_rate: BTreeMap::new(),
            auth: crate::directory_auth::DirectoryAuth::default(),
            admission_gate,
        };
        tokio::spawn(actor.run(receiver, restored));
        Self {
            world_id,
            commands,
            events,
            revocations,
            records,
            view_changed,
            metrics,
            audit,
            provider_broker,
            read_only,
            replica_status: None,
            portal_delivery: PortalDeliverySlot::default(),
        }
    }

    /// The world's shared host metrics registry (F11.7): the session
    /// layer records frame bytes into it, the actor records the rest.
    #[must_use]
    pub fn shared_metrics(&self) -> WorldMetrics {
        self.metrics.clone()
    }

    /// The world's shared retained audit log (F12.6): the actor
    /// appends every record it emits.
    #[must_use]
    pub fn shared_audit_log(&self) -> WorldAuditLog {
        self.audit.clone()
    }

    /// The world's shared client-provider broker (F13.7 step 3): the
    /// actor begins requests through it, the session layer registers
    /// offers and replies and receives routed request frames.
    #[must_use]
    pub fn shared_provider_broker(&self) -> ProviderBroker {
        self.provider_broker.clone()
    }

    /// A snapshot of the world's retained audit records (F12.6),
    /// oldest first.
    #[must_use]
    pub fn audit_records(&self) -> Vec<AuditRecord> {
        self.audit.records()
    }

    /// A snapshot of the world's host metrics (F11.7), as surfaced by
    /// `id world stats`.
    ///
    /// # Errors
    ///
    /// Fails if the world actor is closed or drops the response.
    pub async fn metrics(&self) -> Result<MetricsSnapshot> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::Metrics { reply })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped metrics response")
    }

    /// Whether the world's program is still healthy: `false` once a
    /// guest call has failed inside the actor — a trap in the input
    /// call itself, or in the post-input `after_change` processing
    /// (such as `plaza_wants`) that the input triggered.
    ///
    /// The actor runs commands strictly in order and awaits
    /// `after_change` after each one before receiving the next, so
    /// querying this after an [`input`](Self::input) call returns only
    /// after that input's post-input processing has completed: the
    /// query is a barrier for post-input guest work.
    ///
    /// # Errors
    ///
    /// Fails if the world actor is closed or drops the response.
    pub async fn program_healthy(&self) -> Result<bool> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::ProgramHealth { reply })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped program health response")
    }

    /// Capture journal-order event history and its records for an admin export.
    /// The session layer must authorize the admin token before calling this.
    pub(crate) async fn admin_event_history(&self) -> Result<AdminEventHistory> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::AdminEventHistory { reply })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped admin history response")?
    }

    /// Capture a durable journal image and subscribe atomically to later
    /// appends and reset snapshots. The returned receiver is live before the
    /// snapshot is taken, preventing a write from being missed between them.
    ///
    /// A journal large enough to hold an over-bound entry is probed for a
    /// legacy oversized entry HERE, outside the actor (#8095): the scan is a
    /// full journal read, and awaiting it inside the actor would suspend all
    /// command processing until it finishes. When the probe finds one, the
    /// compaction itself is still a serialized actor operation
    /// ([`WorldCommand::ReplicationCompact`]); the feed is then rebuilt from
    /// the compacted image (the compaction publishes a reset to the first
    /// subscription, so it is replaced, exactly as the in-actor flow did).
    pub async fn replication_feed(
        &self,
    ) -> Result<(
        String,
        JournalSnapshotSource,
        broadcast::Receiver<ReplicationUpdate>,
    )> {
        let (world_id, snapshot_source, probe_source, updates) =
            self.replication_feed_snapshot().await?;
        let Some(probe) = probe_source else {
            return Ok((world_id, snapshot_source, updates));
        };
        let oversized = tokio::task::spawn_blocking(move || probe.first_oversized_entry())
            .await
            .context("scan replication journal for oversized entries")??;
        let Some((ordinal, encoded_size)) = oversized else {
            return Ok((world_id, snapshot_source, updates));
        };
        self.replication_compact(ordinal, encoded_size).await?;
        let (world_id, snapshot_source, _probe_source, updates) =
            self.replication_feed_snapshot().await?;
        Ok((world_id, snapshot_source, updates))
    }

    /// The authenticated sidecars for a replication snapshot of this
    /// world (F12.13 phase 5): the directory facts for `subjects` as
    /// JSONL entry bytes and the active module hash (whose bytes the
    /// caller loads from the world's module store). One actor round
    /// trip, so the facts are the ones in force at the actor's current
    /// state.
    ///
    /// # Errors
    ///
    /// Fails when the actor is closed or the directory facts cannot
    /// be derived for the given subjects.
    pub async fn replica_sidecars(
        &self,
        subjects: std::collections::BTreeSet<String>,
    ) -> Result<(Vec<u8>, Option<String>)> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::ReplicaSidecars { subjects, reply })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped replica sidecars response")?
    }

    /// One actor round trip: subscribe, capture the journal image, and —
    /// for a journal above the per-entry payload bound — capture a second
    /// source for the caller to probe outside the actor (#8095).
    async fn replication_feed_snapshot(
        &self,
    ) -> Result<(
        String,
        JournalSnapshotSource,
        Option<JournalSnapshotSource>,
        broadcast::Receiver<ReplicationUpdate>,
    )> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::ReplicationFeed { reply })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped replication feed response")?
    }

    /// Ask the actor to force-compact a journal whose out-of-actor probe
    /// found an oversized legacy entry. Serialized in the actor, like every
    /// other journal mutation.
    async fn replication_compact(&self, ordinal: usize, encoded_size: usize) -> Result<()> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::ReplicationCompact {
                ordinal,
                encoded_size,
                reply,
            })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped replication compact response")?
    }

    /// The latest `(sequence, records)` published by the world program.
    /// Callers must authorize the reader first (see [`Self::participant_id`]).
    #[must_use]
    pub fn records(&self) -> (u64, Arc<Records>) {
        let current = self.records.borrow();
        (current.0, Arc::clone(&current.1))
    }

    /// Watch record changes (coalesced: a slow reader sees the latest set).
    #[must_use]
    pub fn watch_records(&self) -> watch::Receiver<(u64, Arc<Records>)> {
        self.records.clone()
    }

    /// Subscribe to newly committed world events, as the host committed them:
    /// unprojected, with chat and the real install seed. Whatever forwards
    /// these to a participant must first pass each through
    /// [`WorldHandle::project_event`].
    #[must_use]
    pub fn subscribe(&self) -> broadcast::Receiver<WorldEvent> {
        self.events.subscribe()
    }

    pub(crate) fn subscribe_live(&self) -> broadcast::Receiver<Arc<LiveEvent>> {
        self.events.subscribe_live()
    }

    /// Subscribe to capability revocations.
    #[must_use]
    pub fn subscribe_revocations(&self) -> broadcast::Receiver<u64> {
        self.revocations.subscribe()
    }

    /// Watch for state changes a rendered view may want to reflect. The value
    /// is the world sequence at the change (unchanged for host events).
    #[must_use]
    pub fn watch_views(&self) -> watch::Receiver<u64> {
        self.view_changed.clone()
    }

    /// Tell the world a participant opened (`true`) or closed (`false`) a
    /// session. Drives presence and, while anyone is present, subscribed
    /// ticks.
    pub async fn presence(&self, participant: u64, joined: bool) {
        let _ = self
            .commands
            .send(WorldCommand::Presence {
                participant,
                joined,
            })
            .await;
    }

    /// Submit a deferred form answer from a trusted device presenter.
    ///
    /// The result is correlated against the pending `form_id`, validated, and
    /// delivered as a `form.result` system event. Rejections and unavailable
    /// forms are represented by [`FormSubmissionStatus`], not by the outer
    /// `Result`; callers must match the status rather than treating `Ok` as
    /// acceptance. A rejected answer remains pending with a fresh presentation
    /// token for the host to re-present, without a server-side retry loop.
    ///
    /// # Errors
    ///
    /// Returns an error when the actor is closed, delivery fails, or the
    /// serialized event exceeds [`crate::world_caps::MAX_EVENT_BYTES`]. An
    /// unknown or cancelled form returns `Ok(FormSubmissionStatus::Unavailable)`
    /// with reason `form_cancelled`.
    pub async fn submit_form_result(
        &self,
        result: id_core::world_presentation::FormResult,
    ) -> Result<FormSubmissionStatus> {
        self.submit_form_result_with_session(None, None, None, result, None)
            .await
    }

    /// Submit a form result from a joined session. The actor revalidates the
    /// session capability and the global `form.result` grant/ceiling.
    pub async fn submit_form_result_for_session(
        &self,
        token: JoinCapability,
        session_id: crate::world::SessionId,
        caller_account: Option<String>,
        result: id_core::world_presentation::FormResult,
    ) -> Result<FormSubmissionStatus> {
        self.submit_form_result_with_session(
            Some(token),
            Some(session_id),
            caller_account,
            result,
            None,
        )
        .await
    }

    /// Submit with a stable browser retry identity pinned to a form revision.
    pub async fn submit_form_result_for_session_with_attempt(
        &self,
        token: JoinCapability,
        session_id: crate::world::SessionId,
        caller_account: Option<String>,
        result: id_core::world_presentation::FormResult,
        attempt: Option<FormSubmissionAttempt>,
    ) -> Result<FormSubmissionStatus> {
        self.submit_form_result_with_session(
            Some(token),
            Some(session_id),
            caller_account,
            result,
            attempt,
        )
        .await
    }

    async fn submit_form_result_with_session(
        &self,
        token: Option<JoinCapability>,
        session_id: Option<crate::world::SessionId>,
        caller_account: Option<String>,
        result: id_core::world_presentation::FormResult,
        attempt: Option<FormSubmissionAttempt>,
    ) -> Result<FormSubmissionStatus> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::SubmitFormResult {
                token,
                session_id,
                caller_account,
                result,
                attempt,
                reply,
            })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped form result response")?
    }

    /// Grant and revoke capabilities for this world, and return the report.
    ///
    /// # Errors
    ///
    /// Fails on unknown capability names or world storage failure.
    pub async fn update_caps(&self, grant: Vec<String>, revoke: Vec<String>) -> Result<CapsReport> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::UpdateCaps {
                grant,
                revoke,
                reply,
            })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped caps response")?
    }

    /// Replace this world's capability ceiling. It applies immediately to new
    /// uses and active subscriptions; it does not rewrite the grants.
    ///
    /// # Errors
    ///
    /// Fails on `*`, on unknown names, or on world storage failure.
    pub async fn set_caps_ceiling(&self, ceiling: Vec<String>) -> Result<CapsReport> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::SetCapsCeiling { ceiling, reply })
            .await
            .ok()
            .context("world actor is closed")?;
        response
            .await
            .context("world actor dropped caps ceiling response")?
    }

    /// Persist this world's requested resource profile. The current program
    /// instance is deliberately left untouched.
    pub async fn set_execution_profile(
        &self,
        profile: crate::world_limits::WorldExecutionProfile,
    ) -> Result<ExecutionProfileUpdate> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::SetExecutionProfile { profile, reply })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped execution profile response")?
    }

    /// Durably replace this world's presentation policy (#14731 slice
    /// 2b) and return the stored policy.
    ///
    /// # Errors
    ///
    /// Fails on a policy past its size bounds, on a read-only world, or on
    /// world storage failure.
    pub async fn set_presentation_policy(
        &self,
        policy: id_core::presentation_policy::PresentationPolicy,
    ) -> Result<id_core::presentation_policy::PresentationPolicy> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::SetPresentationPolicy { policy, reply })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped presentation policy response")?
    }

    /// Read this world's presentation policy. It is public pre-join
    /// metadata (#5970 §5).
    ///
    /// # Errors
    ///
    /// Fails only when the world actor is closed.
    pub async fn presentation_policy(
        &self,
    ) -> Result<id_core::presentation_policy::PresentationPolicy> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::PresentationPolicyInfo { reply })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped presentation policy")
    }

    /// Replace the active program's declared `http.fetch` source set
    /// (#18746) and journal it when it changes (#18887). `None` clears
    /// the declaration. Returns whether the stored set changed; an
    /// unchanged declaration journals nothing.
    ///
    /// # Errors
    ///
    /// Fails on a source entry that is not a host with an optional
    /// port, a set over the source limit, a read-only world, or world
    /// storage failure.
    pub async fn set_http_fetch_sources(
        &self,
        sources: Option<Vec<crate::world_caps::HttpFetchSource>>,
    ) -> Result<bool> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::SetHttpFetchSources { sources, reply })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped http fetch sources response")?
    }

    /// Read the active program's declared `http.fetch` source set:
    /// `None` when no declaration is in force.
    ///
    /// # Errors
    ///
    /// Fails only when the world actor is closed.
    pub async fn http_fetch_sources(
        &self,
    ) -> Result<Option<Vec<crate::world_caps::HttpFetchSource>>> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::HttpFetchSourcesInfo { reply })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped http fetch sources")
    }

    /// Change how the active bundle install follows later versions
    /// (#8546), journaled before the reply. Returns whether the policy
    /// changed; the current policy journals nothing.
    ///
    /// # Errors
    ///
    /// Fails when no program is installed, the active program is not a
    /// bundle install, the world is read-only, or storage fails.
    pub async fn set_install_policy(&self, policy: crate::world::InstallPolicy) -> Result<bool> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::SetInstallPolicy { policy, reply })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped install policy response")?
    }

    /// Read the active install as the world journaled it (#8546): the
    /// active module hash and the provenance its install event recorded.
    /// Both survive a restart, unlike what a service observed in-process.
    ///
    /// # Errors
    ///
    /// Fails only when the world actor is closed.
    pub async fn active_install(&self) -> Result<(Option<String>, Option<ModuleProvenance>)> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::ActiveInstallInfo { reply })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped active install response")
    }

    /// Read this world's currently requested resource profile.
    pub async fn execution_profile(&self) -> Result<crate::world_limits::WorldExecutionProfile> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::ExecutionProfileInfo { reply })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped execution profile")
    }

    /// Read the manifest-reconciliation state: the active install seed and
    /// the pending schedules (id to fire time, unix ms). Admin-layer only:
    /// the seed never enters a participant projection (#240).
    ///
    /// # Errors
    ///
    /// Fails if the world actor is closed.
    pub async fn manifest_state(&self) -> Result<(u64, BTreeMap<String, u64>)> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::ManifestState { reply })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped manifest state response")
    }

    /// Admin: pend one schedule (replacing any pending schedule with the
    /// same id), journaled before it is visible. Returns the pending map.
    ///
    /// # Errors
    ///
    /// A malformed id, a time past the horizon, a full schedule, or world
    /// storage failure.
    pub async fn admin_schedule_at(&self, id: String, at_ms: u64) -> Result<BTreeMap<String, u64>> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::AdminScheduleAt { id, at_ms, reply })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped schedule response")?
    }

    /// Admin: set this world's schedule-delivery consent for one peer
    /// world (#1355 part 2): `send` lets this world's schedules target
    /// the peer, `receive` lets the peer's schedules be delivered here.
    /// Journaled before it is visible. Returns the full grant map.
    ///
    /// # Errors
    ///
    /// A malformed peer name or world storage failure.
    pub async fn admin_set_schedule_grant(
        &self,
        peer: String,
        send: bool,
        receive: bool,
    ) -> Result<BTreeMap<String, ScheduleGrant>> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::AdminSetScheduleGrant {
                peer,
                send,
                receive,
                reply,
            })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped schedule grant response")?
    }

    /// Deliver one cross-world schedule fire arriving from `source`
    /// (#1355 part 2). True only when this world durably accepted it
    /// (receive grant, fire journaled, receipt journaled) or already had.
    ///
    /// # Errors
    ///
    /// Fails only if the world actor is closed; refusal is `Ok(false)`.
    pub async fn deliver_schedule(
        &self,
        source: String,
        id: String,
        at_ms: u64,
        late: bool,
    ) -> Result<bool> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::DeliverSchedule {
                source,
                id,
                at_ms,
                late,
                reply,
            })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped schedule delivery response")
    }

    /// Install the cross-world schedule delivery sink used by this
    /// world's actor for its own outbound schedule fires (#1355 part 2).
    ///
    /// # Errors
    ///
    /// Fails if the world actor is closed.
    pub async fn set_schedule_delivery(
        &self,
        delivery: std::sync::Arc<dyn ScheduleDelivery>,
    ) -> Result<()> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::SetScheduleDelivery { delivery, reply })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped delivery-install response")
    }

    /// Attach (or clear with `None`) host-owned graph, auto-hint, activity,
    /// and Atlas Search backing services for `WANTS_PROTOCOL.md` §6.2 requests
    /// (`graph.query`, `hints.suggest`, `activity.recent`, `search.atlas`).
    pub async fn attach_graph_services(
        &self,
        services: Option<Arc<crate::world_native::graph_services::OwnedGraphHostServices>>,
    ) {
        let _ = self
            .commands
            .send(WorldCommand::AttachGraphServices(services))
            .await;
    }

    /// Install the host-owned per-user function mapper and its configured
    /// intent resolver for this live world. The actor runs them after each
    /// successfully delivered `time.tick` event. Journal-backed worlds save
    /// the runtime and its module artifacts in a host-private sidecar before
    /// acknowledging installation, then restore it before the next tick.
    ///
    /// # Errors
    ///
    /// Fails if the actor is closed, the world is not writable, or the
    /// host-private checkpoint cannot be persisted.
    #[cfg(feature = "sandbox-exec")]
    pub async fn install_function_tick_runtime(
        &self,
        driver: FunctionTickDriver,
        resolver: IntentResolver,
    ) -> Result<()> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::InstallFunctionTickRuntime {
                driver,
                resolver,
                reply,
            })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped function-driver install response")?
    }

    /// Internal server-compiler output only; not a client artifact upload API.
    #[cfg(feature = "sandbox-exec")]
    pub(crate) async fn publish_compiled_function(
        &self,
        user: &str,
        artifact: crate::world_compile::FunctionArtifact,
        seed: u64,
    ) -> Result<crate::world_functions::PublishAccepted> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::PublishFunction {
                user: user.to_owned(),
                artifact,
                seed,
                reply,
            })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped function publication response")?
    }

    /// Admin: cancel a pending schedule by id (a no-op when absent),
    /// journaled before it is visible. Returns the pending map.
    ///
    /// # Errors
    ///
    /// A malformed id or world storage failure.
    pub async fn admin_cancel_schedule(&self, id: String) -> Result<BTreeMap<String, u64>> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::AdminCancelSchedule { id, reply })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped schedule response")?
    }

    /// Whether `authority` may change this world's lifecycle: `act` names
    /// the change ("wakes the world", "pauses the world", "archives the
    /// world") for the refusal. Only the world's owner (an admin seat in
    /// one of its groups) or the operator may (#10694); nothing changes.
    ///
    /// # Errors
    ///
    /// Fails with a forbidden refusal for any other authority, or if the
    /// world actor is closed.
    pub async fn authorize_lifecycle(&self, authority: Authority, act: &'static str) -> Result<()> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::AuthorizeLifecycle {
                authority,
                act,
                reply,
            })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped lifecycle authorization response")?
    }

    /// Change the world's isolation.
    ///
    /// # Errors
    ///
    /// Fails with a forbidden refusal unless the authority is an admin or a
    /// moderator, or on world storage failure.
    pub async fn set_isolation(
        &self,
        authority: Authority,
        isolation: Isolation,
    ) -> Result<Isolation> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::SetIsolation {
                authority,
                isolation,
                reply,
            })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped isolation response")?
    }

    /// Expel an account from the world (#18842, the governance action
    /// **expel**): its live capabilities are revoked and the world mints it
    /// none until it is admitted again. `authority` must carry `expel`.
    /// Returns `false` when the account was already expelled.
    pub async fn expel(&self, authority: Authority, subject: impl Into<String>) -> Result<bool> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::Expel {
                authority,
                subject: subject.into(),
                reply,
            })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped expulsion response")?
    }

    /// Admit an expelled account again (#18842, the governance action
    /// **admit**). `authority` must carry `admit`. Returns `false` when the
    /// account was not expelled.
    pub async fn admit(&self, authority: Authority, subject: impl Into<String>) -> Result<bool> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::Admit {
                authority,
                subject: subject.into(),
                reply,
            })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped admission response")?
    }

    /// The world's isolation.
    ///
    /// # Errors
    ///
    /// Fails if the world actor is closed.
    pub async fn isolation(&self) -> Result<Isolation> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::IsolationInfo { reply })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped isolation response")
    }

    /// Let other unisolated worlds write here, or stop them.
    ///
    /// # Errors
    ///
    /// Fails with a forbidden refusal unless the authority is an admin or a
    /// moderator, or if a moderator turns off a forced setting, or on storage failure.
    pub async fn set_cross_world_write(
        &self,
        authority: Authority,
        enabled: bool,
    ) -> Result<WorldPolicy> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::SetCrossWorldWrite {
                authority,
                enabled,
                reply,
            })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped cross-world write response")?
    }

    /// Force cross-world writes on for an unisolated world.
    ///
    /// # Errors
    ///
    /// Fails with a forbidden refusal unless the authority is the admin, or if
    /// the world is isolated, or on storage failure.
    pub async fn force_cross_world_write(&self, authority: Authority) -> Result<WorldPolicy> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::ForceCrossWorldWrite { authority, reply })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped force response")?
    }

    /// Set the file scope, and with `write_override` the admin override.
    ///
    /// # Errors
    ///
    /// Fails with a forbidden refusal unless the authority is an admin or a
    /// moderator, or if a moderator sets the override, or on storage failure.
    pub async fn set_file_scope(
        &self,
        authority: Authority,
        scope: FileScope,
        write_override: Option<bool>,
    ) -> Result<WorldPolicy> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::SetFileScope {
                authority,
                scope,
                write_override,
                reply,
            })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped file scope response")?
    }

    /// The world's sharing and file settings.
    ///
    /// # Errors
    ///
    /// Fails if the world actor is closed.
    pub async fn policy(&self) -> Result<WorldPolicy> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::PolicyInfo { reply })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped policy response")
    }

    /// The world's capability report: grants, what the program wants, and use.
    ///
    /// # Errors
    ///
    /// Fails if the world actor is closed.
    pub async fn caps_report(&self) -> Result<CapsReport> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::CapsInfo { reply })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped caps response")?
    }

    /// Immutable actor identity. This is not itself proof of authorization.
    pub(crate) fn world_id(&self) -> &str {
        &self.world_id
    }

    /// Resolve the participant authorized by a join capability.
    pub async fn participant_id(&self, token: JoinCapability) -> Result<u64> {
        self.participant_id_inner(token, None, None, false).await
    }

    /// Resolve a join capability while requiring the active module to match
    /// the identity the client verified before connecting. The actor performs
    /// the comparison with authorization in one serialized command.
    pub async fn participant_id_for_module(
        &self,
        token: JoinCapability,
        expected_module_hash: Option<String>,
        expected_release_identity: Option<String>,
    ) -> Result<u64> {
        self.participant_id_inner(token, expected_module_hash, expected_release_identity, true)
            .await
    }

    async fn participant_id_inner(
        &self,
        token: JoinCapability,
        expected_module_hash: Option<String>,
        expected_release_identity: Option<String>,
        require_expected_module: bool,
    ) -> Result<u64> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::ParticipantId {
                token,
                expected_module_hash,
                expected_release_identity,
                require_expected_module,
                reply,
            })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped participant lookup response")?
    }

    /// Trusted host-only root provisioning (#18842). Requires process Admin,
    /// not a role-derived governance grant. Explicitly requested scopes may
    /// include SUCCEED; Admin itself still never carries that action. Each
    /// participant may be assigned once. No network endpoint is added.
    pub async fn trusted_bootstrap_governance(
        &self,
        authority: Authority,
        target: JoinCapability,
        scopes: id_caps::governance::GovernanceScopes,
    ) -> Result<u64> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::TrustedBootstrapGovernance {
                authority,
                target,
                scopes,
                reply,
            })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped governance bootstrap response")?
    }

    /// Assign a previously unassigned participant a subset of the issuer's
    /// live explicit governance grant. Requires DELEGATE. Revocation/expiry of
    /// either governance or participant ancestry disables use and delegation.
    /// Both bearers are authenticated; target IDs alone confer no authority.
    pub async fn delegate_governance(
        &self,
        token: JoinCapability,
        target: JoinCapability,
        scopes: id_caps::governance::GovernanceScopes,
    ) -> Result<u64> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::DelegateGovernance {
                token,
                target,
                scopes,
                reply,
            })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped governance delegation response")?
    }

    /// Check explicit governance scopes against a live authenticated bearer.
    /// This changes no world state and is not a succession operation. Future
    /// effect commands must repeat this check inside their actor transaction.
    pub async fn authorize_governance(
        &self,
        token: JoinCapability,
        required: id_caps::governance::GovernanceScopes,
    ) -> Result<u64> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::AuthorizeGovernance {
                token,
                required,
                reply,
            })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped governance authorization response")?
    }

    /// Authorize a live capability for `required` scopes, returning the
    /// derived participant ID (design #835 phase 3). The world actor
    /// performs the check against the capability's current scope,
    /// revocation state, and expiry; the error is the actor's
    /// non-oracular "invalid, revoked, or insufficient world
    /// capability" for every denial cause. Session paths use this as
    /// the early check before receiving upload bytes — the authorized
    /// operation commands still re-check at the effect boundary.
    pub async fn authorize(&self, token: JoinCapability, required: WorldScopes) -> Result<u64> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::AuthorizeScope {
                token,
                required,
                reply,
            })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped authorization response")?
    }

    /// Store a bounded blob from a joined shell session. The actor verifies
    /// that the supplied hash matches the bytes and rechecks the participant's
    /// `blob.put` scope and world grant at the storage effect boundary.
    pub(crate) async fn blob_put_from_session(
        &self,
        token: JoinCapability,
        hash: String,
        data_base64: String,
        session_id: SessionId,
        caller_account: Option<String>,
    ) -> Result<(String, usize)> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::BlobPut {
                token,
                hash,
                data_base64,
                session_id,
                caller_account,
                reply,
            })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped blob-put response")?
    }

    /// Issue a scoped participant capability.
    pub async fn issue(
        &self,
        name: impl Into<String>,
        scopes: WorldScopes,
    ) -> Result<(Participant, JoinCapability)> {
        self.issue_bounded(name, scopes, CapabilityBounds::default())
            .await
    }

    /// Issue a scoped participant capability that stops working at its bounds.
    pub async fn issue_bounded(
        &self,
        name: impl Into<String>,
        scopes: WorldScopes,
        bounds: CapabilityBounds,
    ) -> Result<(Participant, JoinCapability)> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::Issue {
                name: name.into(),
                scopes,
                bounds,
                reply,
            })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped capability response")?
    }

    /// Delegate a narrower capability from `token`, which must hold `JOIN`.
    pub async fn attenuate(
        &self,
        token: JoinCapability,
        scopes: WorldScopes,
        bounds: CapabilityBounds,
        name: impl Into<String>,
    ) -> Result<(Participant, JoinCapability)> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::Attenuate {
                token,
                name: name.into(),
                scopes,
                bounds,
                reply,
            })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped delegation response")?
    }

    /// Delegate a narrower capability to a friend of the account `token`
    /// acts for. The friendship must still hold when the capability is used.
    pub async fn delegate_to_friend(
        &self,
        token: JoinCapability,
        friend: impl Into<String>,
        scopes: WorldScopes,
        bounds: CapabilityBounds,
        name: impl Into<String>,
    ) -> Result<(Participant, JoinCapability)> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::DelegateToFriend {
                token,
                friend: friend.into(),
                name: name.into(),
                scopes,
                bounds,
                reply,
            })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped friend delegation response")?
    }

    /// Read or change the directory as the caller. The caller's proof must
    /// already be checked by the transport. `outbox` says whether this server
    /// can queue what the change sends to other servers.
    pub async fn directory(
        &self,
        caller: crate::directory_auth::Caller,
        action: crate::directory_view::DirectoryAction,
        outbox: bool,
    ) -> Result<crate::directory_view::DirectoryOutcome> {
        self.directory_with_boundary_gate(caller, action, outbox, None)
            .await
    }

    /// Read or change the directory as the caller, with the shared boundary
    /// evaluator available to the actor before outbound actions can mutate
    /// the directory.
    pub(crate) async fn directory_with_boundary_gate(
        &self,
        caller: crate::directory_auth::Caller,
        action: crate::directory_view::DirectoryAction,
        outbox: bool,
        envelope_boundary_gate: Option<
            std::sync::Arc<dyn id_sync::envelope_net::EnvelopeBoundaryGate>,
        >,
    ) -> Result<crate::directory_view::DirectoryOutcome> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::Directory {
                caller,
                action,
                outbox,
                envelope_boundary_gate,
                reply,
            })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped directory response")?
    }

    /// Apply a change prepared by a remote friend action, once its envelope is queued.
    pub async fn apply_directory_entry(
        &self,
        entry: crate::directory::DirectoryEntry,
    ) -> Result<()> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::ApplyDirectory { entry, reply })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped directory apply response")?
    }

    /// Whether this world's directory holds `account` — `None` when it
    /// does not, otherwise whether the account is verified (#8538). This
    /// is the directory capability authorization consults. Fails on a
    /// read-only replica, which never applies a local directory entry.
    pub async fn directory_account(&self, account: impl Into<String>) -> Result<Option<bool>> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::DirectoryAccount {
                account: account.into(),
                reply,
            })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped directory account response")?
    }

    /// Revoke an active capability and everything delegated from it.
    pub async fn revoke(&self, participant_id: u64) -> Result<bool> {
        self.revoke_by(participant_id, None).await
    }

    /// Revoke an active capability and everything delegated from it, recording
    /// the moderator participant that ordered it for the audit journal.
    pub async fn revoke_by(&self, participant_id: u64, by: Option<u64>) -> Result<bool> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::Revoke {
                participant_id,
                by,
                reply,
            })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped revocation response")
    }

    /// Revoke a participant on the authority of a joined moderator's live
    /// capability (design #835 phase 2). The world actor authorizes the
    /// capability itself and derives the audit actor from it. Returns
    /// `Err` when the capability is invalid, expired, revoked, or lacks
    /// `MODERATOR`, and when the revoke's journal append fails (the
    /// in-memory revocation still stands in that case).
    pub async fn revoke_authorized(
        &self,
        token: JoinCapability,
        participant_id: u64,
    ) -> Result<bool> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::RevokeAuthorized {
                token,
                participant_id,
                reply,
            })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped revocation response")?
    }

    /// Submit a bounded chat message.
    pub async fn chat(&self, token: JoinCapability, text: impl Into<String>) -> Result<WorldEvent> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::Chat {
                token,
                text: text.into(),
                reply,
            })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped chat response")?
    }

    /// Submit bounded opaque game input.
    pub async fn input(&self, token: JoinCapability, input: Vec<u8>) -> Result<WorldEvent> {
        self.input_with_session(token, input, None, None, None)
            .await
    }

    /// Submit bounded opaque game input from a live session connection.
    pub(crate) async fn input_from_session(
        &self,
        token: JoinCapability,
        input: Vec<u8>,
        session_id: SessionId,
        device_input: Option<serde_json::Value>,
        caller_account: Option<String>,
    ) -> Result<WorldEvent> {
        self.input_with_session(token, input, Some(session_id), device_input, caller_account)
            .await
    }

    async fn input_with_session(
        &self,
        token: JoinCapability,
        input: Vec<u8>,
        session_id: Option<SessionId>,
        device_input: Option<serde_json::Value>,
        caller_account: Option<String>,
    ) -> Result<WorldEvent> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::Input {
                token,
                input,
                session_id,
                caller_account,
                device_input,
                signed_move: None,
                reply,
            })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped input response")?
    }

    /// Bind the calling participant's author key for signed play (#2814).
    /// Once bound, the participant's inputs must be player-signed.
    pub async fn bind_author_key(
        &self,
        token: JoinCapability,
        author_key: [u8; 32],
    ) -> Result<u64> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::BindAuthorKey {
                token,
                author_key,
                reply,
            })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped bind response")?
    }

    /// Submit a player-signed game input (#2814): `signed_move` is the
    /// chain event the player signed over exactly `input` (see
    /// [`super::signed::sign_move`]).
    pub async fn input_signed(
        &self,
        token: JoinCapability,
        input: Vec<u8>,
        signed_move: Vec<u8>,
    ) -> Result<WorldEvent> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::Input {
                token,
                input,
                session_id: None,
                caller_account: None,
                device_input: None,
                signed_move: Some(signed_move),
                reply,
            })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped input response")?
    }

    /// Submit bounded input addressed to one application-owned entity.
    pub async fn entity_input(
        &self,
        token: JoinCapability,
        entity_ref: impl Into<String>,
        input: Vec<u8>,
    ) -> Result<WorldEvent> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::EntityInput {
                token,
                entity_ref: entity_ref.into(),
                input,
                reply,
            })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped entity input response")?
    }

    /// Export an entity from this source shard. The caller must first ask
    /// the handoff coordinator to mark export dispatch, then pass the returned
    /// opaque permit here. This ordering fences cancellation before
    /// the request can enter the actor mailbox. The actor journals the complete
    /// bounded payload and source event before applying it and returns the
    /// receipt only after application succeeds.
    pub async fn export_entity(
        &self,
        dispatch: ExportDispatchPermit,
    ) -> Result<HandoffTransferState> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::ExportEntity { dispatch, reply })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped entity export response")?
    }

    /// Import an entity into this destination shard. The envelope is
    /// validated (module hash, payload schema, payload digest) before any
    /// mutation; the actor journals the import event in one
    /// `EntityImported` entry before applying it and returns the durable
    /// receipt only after application succeeds. An exact retry returns
    /// the existing receipt; a conflicting reuse of the handoff ID fails
    /// closed.
    pub async fn import_entity(
        &self,
        handoff_id: impl Into<String>,
        entity_ref: impl Into<String>,
        source_region: impl Into<String>,
        target_region: impl Into<String>,
        prior_owner_epoch: u64,
        program_module_hash: impl Into<String>,
        payload_schema: impl Into<String>,
        payload: Vec<u8>,
        payload_digest: impl Into<String>,
    ) -> Result<HandoffTransferState> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::ImportEntity {
                handoff_id: handoff_id.into(),
                entity_ref: entity_ref.into(),
                source_region: source_region.into(),
                target_region: target_region.into(),
                prior_owner_epoch,
                program_module_hash: program_module_hash.into(),
                payload_schema: payload_schema.into(),
                payload,
                payload_digest: payload_digest.into(),
                reply,
            })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped entity import response")?
    }

    /// Hand the write lease to `to` at `epoch` (design #2819, #3805).
    /// The actor journals `LeaseHandedOff` before changing its live lease;
    /// from that boundary this actor refuses world mutations unless it is the
    /// holder. Commands queued behind the handoff are refused with a
    /// retryable `not_holder` error and are never executed. The host adapter
    /// must authenticate the caller and have drained/replayed the
    /// destination before calling this.
    pub async fn handoff_write_lease(
        &self,
        to: impl Into<String>,
        epoch: u64,
        expires_at_ms: Option<u64>,
    ) -> Result<u64> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::HandoffWriteLease {
                to: to.into(),
                epoch,
                expires_at_ms,
                reply,
            })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped lease handoff response")?
    }

    /// Recover an expired native lease back to the DO (#13938 slice 1).
    /// The actor journals `LeaseRevoked` for the expired holder and then
    /// `LeaseGranted` for the DO before reopening DO mutations; between
    /// the two journaled transitions the world has no holder and refuses
    /// writes. Only an expired native term may recover this way.
    ///
    /// # Errors
    ///
    /// Fails when the term has not expired, when no native holder stands,
    /// or on world storage failure (including a failed grant append after
    /// a durable revoke, which leaves the world holder-less and read-only).
    pub async fn recover_expired_lease(&self) -> Result<u64> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::RecoverExpiredLease { reply })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped lease recovery response")?
    }

    /// Run a spill v2 automatic failover (design #5787 §1, #7572).
    /// The actor plans from its journaled lease and the supplied
    /// grantor-side pool and journals the revoke/grant pair in plan
    /// order; the returned execution names the successor, its epoch,
    /// and the grant position it must replay through before writing.
    /// The host adapter must authenticate the caller and supply pool
    /// observations gathered from the roster's readers.
    pub async fn failover_write_lease(
        &self,
        pool: spill_pool::SpillPool,
        journal_tip: u64,
        max_catch_up_lag: u64,
        term_ms: u64,
    ) -> Result<spill_pool::FailoverExecution> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::FailoverWriteLease {
                pool,
                journal_tip,
                max_catch_up_lag,
                term_ms,
                reply,
            })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped lease failover response")?
    }

    /// Release a journal copy for a spilled holder only after the holder's
    /// verified replay cursor reaches the current grant boundary. The
    /// serialized authority actor rechecks holder, epoch, term, and boundary
    /// immediately before returning the bytes; callers must authenticate the
    /// holder and cursor and pass the residency gate before invoking this
    /// method, then send only returned bytes. A refused copy is never
    /// released for dispatch. The sanctioned production caller is
    /// [`super::spill_controller::SpillController`], which fixes that
    /// authenticate → residency → dispatch order with no bypass.
    pub async fn dispatch_spill_copy(
        &self,
        holder: impl Into<String>,
        epoch: u64,
        replayed_position: u64,
        journal_copy: Vec<u8>,
    ) -> Result<Vec<u8>> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::DispatchSpillCopy {
                holder: holder.into(),
                epoch,
                replayed_position,
                journal_copy,
                reply,
            })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped spill dispatch response")?
    }

    /// Read a world snapshot.
    pub async fn snapshot(&self, token: JoinCapability) -> Result<WorldSnapshot> {
        self.snapshot_inner(token, None, None, false).await
    }

    /// Take a join snapshot only if the active module still matches the
    /// identity the client verified before connecting. Comparison and snapshot
    /// happen in the world's serialized actor command.
    pub async fn snapshot_for_module(
        &self,
        token: JoinCapability,
        expected_module_hash: Option<String>,
        expected_release_identity: Option<String>,
    ) -> Result<WorldSnapshot> {
        self.snapshot_inner(token, expected_module_hash, expected_release_identity, true)
            .await
    }

    async fn snapshot_inner(
        &self,
        token: JoinCapability,
        expected_module_hash: Option<String>,
        expected_release_identity: Option<String>,
        require_expected_module: bool,
    ) -> Result<WorldSnapshot> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::Snapshot {
                token,
                expected_module_hash,
                expected_release_identity,
                require_expected_module,
                reply,
            })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped snapshot response")?
    }

    /// Return the admin-only snapshot and presentation for a read-only host
    /// view. The caller must authenticate the world admin before invoking it.
    pub async fn host_view(&self) -> Result<(WorldSnapshot, Option<String>)> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::HostView { reply })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped host-view response")?
    }

    /// What the holder of `token` may see of a live `event` (from
    /// [`WorldHandle::subscribe`]): `Ok(None)` if the event is not for this
    /// viewer, `Err` if the capability no longer joins. Judged by the
    /// viewer's scopes at this moment.
    pub async fn project_event(
        &self,
        token: JoinCapability,
        event: WorldEvent,
    ) -> Result<Option<WorldEvent>> {
        let scopes = self.projection_scopes(token).await?;
        Ok(project_event_for(scopes, &event))
    }

    pub(crate) async fn project_live(
        &self,
        token: JoinCapability,
        live: Arc<LiveEvent>,
    ) -> Result<Option<ProjectedLive>> {
        let scopes = self.projection_scopes(token).await?;
        Ok(match projected_event(scopes, &live.event) {
            Some(std::borrow::Cow::Borrowed(_)) => Some(ProjectedLive(live)),
            Some(std::borrow::Cow::Owned(shown)) => {
                Some(ProjectedLive(Arc::new(LiveEvent::new(shown))))
            }
            None => None,
        })
    }

    async fn projection_scopes(&self, token: JoinCapability) -> Result<WorldScopes> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::ProjectEvent { token, reply })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped projection response")?
    }

    /// Catch up from an event cursor, or learn that a new snapshot is needed.
    pub async fn events_after(&self, token: JoinCapability, sequence: u64) -> Result<EventPage> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::EventsAfter {
                token,
                sequence,
                reply,
            })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped event response")?
    }

    /// Render the current world for an authorized participant. A chat-only
    /// world returns `None`.
    pub async fn view(&self, token: JoinCapability) -> Result<Option<String>> {
        self.view_with_caller(token, None).await
    }

    /// Render the current world for a joined session using its server supplied
    /// billing account for the duration of this guest call.
    pub(crate) async fn view_from_session(
        &self,
        token: JoinCapability,
        caller_account: Option<String>,
    ) -> Result<Option<String>> {
        self.view_with_caller(token, caller_account).await
    }

    async fn view_with_caller(
        &self,
        token: JoinCapability,
        caller_account: Option<String>,
    ) -> Result<Option<String>> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::View {
                token,
                caller_account,
                reply,
            })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped view response")?
    }

    /// Render for one viewer at a viewport. Programs that cannot reflow fall
    /// back to their fixed view, and rendering never advances the sequence.
    pub async fn view_at(
        &self,
        token: JoinCapability,
        width: u16,
        height: u16,
    ) -> Result<Option<String>> {
        self.view_at_with_caller(token, width, height, None).await
    }

    /// Render a joined session at a viewport using its server supplied billing
    /// account for the duration of the layout and any fallback view call.
    pub(crate) async fn view_at_from_session(
        &self,
        token: JoinCapability,
        width: u16,
        height: u16,
        caller_account: Option<String>,
    ) -> Result<Option<String>> {
        self.view_at_with_caller(token, width, height, caller_account)
            .await
    }

    async fn view_at_with_caller(
        &self,
        token: JoinCapability,
        width: u16,
        height: u16,
        caller_account: Option<String>,
    ) -> Result<Option<String>> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::ViewAt {
                token,
                width,
                height,
                caller_account,
                reply,
            })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped layout response")?
    }

    /// Atomically replace the active program and sequence a host-authored
    /// module-installed event. The new program is used after this command.
    pub async fn install_program(
        &self,
        module_hash: String,
        seed: u64,
        program: Box<dyn WorldProgram>,
    ) -> Result<WorldEvent> {
        self.install_program_with_provenance(module_hash, seed, None, program)
            .await
    }

    /// As [`Self::install_program`], preserving server-observed origin metadata.
    pub async fn install_program_with_provenance(
        &self,
        module_hash: String,
        seed: u64,
        provenance: Option<ModuleProvenance>,
        program: Box<dyn WorldProgram>,
    ) -> Result<WorldEvent> {
        self.install_program_by(module_hash, seed, provenance, None, program)
            .await
    }

    /// As [`Self::install_program_with_provenance`], recording the builder
    /// participant that ordered the install for the audit journal.
    pub async fn install_program_by(
        &self,
        module_hash: String,
        seed: u64,
        provenance: Option<ModuleProvenance>,
        installed_by: Option<u64>,
        program: Box<dyn WorldProgram>,
    ) -> Result<WorldEvent> {
        self.install_program_with_trust(module_hash, seed, provenance, installed_by, None, program)
            .await
    }

    /// Install a program on the authority of a joined builder's live
    /// capability (design #835 phase 2). The world actor authorizes the
    /// capability itself at the mutation boundary and derives the audit
    /// actor (`BuilderInstalled { by }`) from it. The caller's module
    /// trust decision is carried through to the durable install event,
    /// exactly as on the admin path (#1069): a verified publisher must
    /// stay attributable in the journal.
    pub async fn install_program_authorized(
        &self,
        token: JoinCapability,
        module_hash: String,
        seed: u64,
        provenance: Option<ModuleProvenance>,
        trust: Option<TrustDecision>,
        program: Box<dyn WorldProgram>,
    ) -> Result<WorldEvent> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::InstallProgramAuthorized {
                token,
                module_hash,
                seed,
                provenance,
                trust,
                program,
                reply,
            })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped install response")?
    }

    /// As [`Self::install_program_by`], also recording the module trust
    /// decision that admitted the module for the audit journal (#1069).
    pub async fn install_program_with_trust(
        &self,
        module_hash: String,
        seed: u64,
        provenance: Option<ModuleProvenance>,
        installed_by: Option<u64>,
        trust: Option<crate::world::TrustDecision>,
        program: Box<dyn WorldProgram>,
    ) -> Result<WorldEvent> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::InstallProgram {
                module_hash,
                seed,
                provenance,
                installed_by,
                trust,
                program,
                reply,
            })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped install response")?
    }

    /// Replace the running program with `program`, carrying the running
    /// program's state into it instead of starting it fresh (#8546).
    ///
    /// The running program's verified snapshot becomes the replacement's
    /// starting state, journaled with the install so a restart restores
    /// the same state. The upgrade is refused, and the old program keeps
    /// running byte for byte, when the running program cannot snapshot,
    /// the replacement cannot start from that state, or the state does
    /// not carry across exactly.
    pub async fn upgrade_program(
        &self,
        module_hash: String,
        seed: u64,
        provenance: Option<ModuleProvenance>,
        upgraded_by: Option<u64>,
        trust: Option<TrustDecision>,
        program: Box<dyn WorldProgram>,
    ) -> Result<WorldEvent> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::UpgradeProgram {
                module_hash,
                seed,
                provenance,
                upgraded_by,
                trust,
                program,
                reply,
            })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped upgrade response")?
    }

    /// Stop the actor after processing all commands queued before shutdown.
    /// On success the actor has dropped its journal, so the file can be reopened.
    pub async fn shutdown(&self) -> Result<()> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(WorldCommand::Shutdown { reply })
            .await
            .map_err(|_| anyhow::anyhow!("world actor is closed"))?;
        response
            .await
            .context("world actor dropped shutdown response")
    }
}

#[cfg(test)]
mod proptests {
    use super::*;
    use proptest::prelude::*;

    struct StaticWantsProgram(Result<Option<String>, String>);

    impl WorldProgram for StaticWantsProgram {
        fn wants(&mut self) -> Result<Option<String>> {
            match &self.0 {
                Ok(value) => Ok(value.clone()),
                Err(msg) => Err(anyhow::anyhow!("{msg}")),
            }
        }
    }

    #[test]
    fn host_device_manifest_preserves_headless_contract() {
        let manifest = WorldHandle::host_device_manifest();
        assert_eq!(manifest.display["kind"], "headless");
        assert_eq!(manifest.input["keys"], 0);
        assert_eq!(manifest.input["text_entry"], "none");
        assert_eq!(manifest.network["transport"], "https");
    }

    proptest! {
        #[test]
        fn stale_wants_from_extracts_exact_deduplicated_request_ids(
            ids in prop::collection::btree_set("[a-z0-9_-]{1,20}", 0..=8)
        ) {
            let requests: Vec<serde_json::Value> = ids
                .iter()
                .map(|id| {
                    serde_json::json!({
                        "id": id,
                        "cap": "chat.say",
                        "args": {"text": "ping"},
                    })
                })
                .collect();
            let doc = serde_json::json!({
                "v": 1,
                "requests": requests,
            })
            .to_string();
            let mut program = StaticWantsProgram(Ok(Some(doc)));
            let captured = WorldHandle::stale_wants_from(&mut program);
            prop_assert!(captured.is_ok());
            if let Ok(set) = captured {
                let expected: BTreeSet<String> = ids.into_iter().collect();
                prop_assert_eq!(set, expected);
            }
        }

        #[test]
        fn stale_wants_from_fails_closed_on_error_and_malformed_json(
            err_msg in "[a-z0-9 _-]{1,32}",
            garbage in "[a-zA-Z0-9 _-]{1,40}"
        ) {
            let mut err_prog = StaticWantsProgram(Err(err_msg));
            prop_assert!(WorldHandle::stale_wants_from(&mut err_prog).is_err());

            let mut bad_prog = StaticWantsProgram(Ok(Some(garbage)));
            prop_assert!(WorldHandle::stale_wants_from(&mut bad_prog).is_err());

            let mut none_prog = StaticWantsProgram(Ok(None));
            let empty = WorldHandle::stale_wants_from(&mut none_prog);
            prop_assert!(empty.is_ok());
            if let Ok(set) = empty {
                prop_assert!(set.is_empty());
            }
        }

        #[test]
        fn spawn_read_only_rejects_non_replica_core(
            world_id in "[a-z0-9-]{1,24}"
        ) {
            let core_a = WorldCore::new(world_id.clone(), WorldLimits::default());
            prop_assert!(core_a.is_ok());
            if let Ok(core) = core_a {
                let res = WorldHandle::spawn_read_only(
                    core,
                    Box::<EmptyWorldProgram>::default(),
                    BTreeMap::new(),
                );
                prop_assert!(res.is_err());
            }

            let core_b = WorldCore::new(world_id, WorldLimits::default());
            prop_assert!(core_b.is_ok());
            if let Ok(core) = core_b {
                let res = WorldHandle::spawn_read_only_with_admission(
                    core,
                    Box::<EmptyWorldProgram>::default(),
                    BTreeMap::new(),
                    None,
                );
                prop_assert!(res.is_err());
            }
        }
    }
}
