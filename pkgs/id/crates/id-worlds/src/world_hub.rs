//! Many worlds in one process.
//!
//! A [`WorldHub`] maps world names to [`WorldService`]s. Sessions name their
//! world in the first frame (`"world": "<name>"`, default: the hub's default
//! world) and hold a [`WorldLease`] for as long as they run:
//!
//! - Worlds **open lazily** from storage the first time they are named, with a
//!   single-flight open so concurrent first sessions share one restore.
//! - Only an **admin-authenticated** request may create a world. Every other
//!   unknown name is "unknown world", indistinguishable from a bad capability,
//!   so names cannot be probed or squatted by outsiders.
//! - **Bounds**: a ceiling on concurrent sessions and on open worlds.
//! - **Idle eviction**: a durable world without sessions is shut down after an
//!   idle period and reopens from its journal on next use, so the number of
//!   worlds that *exist* is limited by disk, not by memory.
//!
//! The hub knows nothing about files, blobs or docs: a [`WorldOpener`] builds
//! services, which keeps the hub testable and the storage policy in one place
//! (`serve`).

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex as StdMutex, Weak};
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow, ensure};
use serde::Serialize;
use tokio::sync::{OnceCell, OwnedSemaphorePermit, Semaphore};
use tokio::task::JoinHandle;

use crate::account_charge::{AccountStorageQuota, AccountStorageRefusal, AccountWorldQuota};
use crate::world::{
    FiredSignal, HostCapacitySnapshot, HotnessBand, HotnessReport, Isolation, OverloadController,
    OverloadReport, PortalDelivery, PortalDeliveryFuture, PortalGrants, PortalSendError,
    ScheduleDelivery, ScheduleDeliveryFuture,
};
use crate::world_native::graph_services::OwnedGraphHostServices;
use crate::world_session::WorldService;

/// Longest world name, in bytes.
pub const MAX_WORLD_NAME_BYTES: usize = 64;

/// Name of the world sessions get when they name none.
pub const DEFAULT_WORLD_NAME: &str = "lobby";

/// Reject names that could escape the worlds directory or confuse operators:
/// `a-z`, `0-9`, `-` and `_`, one path segment.
///
/// # Errors
///
/// Fails with a human-readable reason.
pub fn validate_world_name(name: &str) -> Result<()> {
    ensure!(
        !name.is_empty() && name.len() <= MAX_WORLD_NAME_BYTES,
        "world name must be 1 to {MAX_WORLD_NAME_BYTES} characters"
    );
    ensure!(name != "." && name != "..", "world name must not be a path");
    ensure!(
        name.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_'),
        "world name may contain only a-z, 0-9, '-' and '_'"
    );
    Ok(())
}

/// Whether a server-authenticated caller belongs to the hub's configured
/// partition. An unpartitioned hub keeps legacy behavior; a partitioned hub
/// admits only an exact caller match.
#[must_use]
pub(crate) fn caller_partition_matches(
    partition: Option<&str>,
    caller_jurisdiction: Option<&str>,
) -> bool {
    partition.is_none_or(|partition| caller_jurisdiction == Some(partition))
}

/// A boxed future, so [`WorldOpener`] stays object-safe.
pub type OpenFuture<'a> = Pin<Box<dyn Future<Output = Result<Option<WorldService>>> + Send + 'a>>;

/// Builds worlds for a hub.
pub trait WorldOpener: Send + Sync + 'static {
    /// Open `name`. With `create`, a missing world is made; without it a
    /// missing world is `Ok(None)`.
    fn open<'a>(&'a self, name: &'a str, create: bool) -> OpenFuture<'a>;

    /// Whether `name` exists in storage (without opening it).
    fn exists(&self, name: &str) -> bool;

    /// Names of the worlds in storage.
    fn list(&self) -> Vec<String>;

    /// Explicit server-configured storage partition, never a client hint or a
    /// value inferred from a journal. `None` denotes legacy unassigned storage.
    fn partition(&self) -> Option<&str> {
        None
    }

    /// Whether a closed world can be reopened from storage. Only durable
    /// worlds are ever evicted.
    fn durable(&self) -> bool;

    /// The hub shut `name` down after an eviction (idle, or to make room
    /// for another world); it reopens from storage when next named. Called
    /// once the world's actor has drained. A host-mode opener records the
    /// world asleep here (#10693); the default does nothing.
    fn closed(&self, _name: &str) {}

    /// Whether an operator pinned `name` always-live: the hub never closes
    /// a pinned world for idleness or to make room for another world
    /// (#10694). Asked while the hub's slot map is locked, so it must be
    /// cheap and must not call back into the hub. The default pins none.
    fn pinned(&self, _name: &str) -> bool {
        false
    }

    /// Stored bytes of `name`'s world data, for per-account storage
    /// quotas (#1067, F12.10). `None` (the default) means the size is
    /// unknown — the hub charges nothing for it. Asked while the hub's
    /// slot map is locked, so it must be cheap (a file stat, never an
    /// open) and must not call back into the hub.
    fn stored_bytes(&self, _name: &str) -> Option<u64> {
        None
    }
}

/// Ceilings a hub enforces.
#[derive(Clone, Copy, Debug)]
pub struct HubLimits {
    /// Most worlds open at once (idle durable worlds are evicted to make room).
    pub max_open_worlds: usize,
    /// Most sessions at once, across all worlds.
    pub max_sessions: usize,
    /// How long after the hub starts signed requests are refused, because a
    /// restart empties the replay memory. `ZERO` refuses none.
    pub signed_boot_window: Duration,
    /// Most worlds one account may hold at once (#1067, F12.10
    /// per-account quotas). `0` = no per-account bound: accounts
    /// share the hub-wide ceiling under the existing rules alone,
    /// exactly as before. Mirrors
    /// [`id_caps::account_quota::AccountQuotas::max_worlds`]; a
    /// nonzero value enforces that quota at open/create for calls
    /// that carry an account.
    pub max_worlds_per_account: u32,
    /// Most storage bytes one account may be charged at once
    /// (#1067, F12.10 per-account quotas). `0` = no per-account
    /// bound. Mirrors
    /// [`id_caps::account_quota::AccountQuotas::max_storage_bytes`];
    /// the hub owns the ledger and the write paths charge it — the
    /// measurement slice lands the charges, this slice lands the
    /// ledger, its limit, and the explicit charge/release API.
    pub max_storage_bytes_per_account: u64,
}

impl Default for HubLimits {
    fn default() -> Self {
        Self {
            max_open_worlds: 256,
            max_sessions: 1024,
            signed_boot_window: Duration::ZERO,
            max_worlds_per_account: 0,
            max_storage_bytes_per_account: 0,
        }
    }
}

/// Why a world could not be leased.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResolveError {
    /// No such world (or the caller may not create it).
    UnknownWorld,
    /// The name is not a valid world name.
    InvalidName,
    /// The server is at its session ceiling.
    Busy,
    /// The server is at its open-world ceiling and none is idle.
    TooManyWorlds,
    /// The acting account is at its per-account storage quota (#1067,
    /// F12.10): charging the world's measured bytes would take it past
    /// the limit, so the open or create charges nothing and is refused
    /// whole — like [`Self::TooManyWorlds`] for the world count.
    StorageQuota,
    /// Storage failed to open the world.
    Unavailable,
}

impl ResolveError {
    /// Message safe to show a client.
    #[must_use]
    pub const fn message(self) -> &'static str {
        match self {
            Self::UnknownWorld => "unknown world",
            Self::InvalidName => "invalid world name",
            Self::Busy => "server is busy; try again shortly",
            Self::TooManyWorlds => "server has too many worlds open; try again shortly",
            Self::StorageQuota => {
                "account is at its storage quota; try again after freeing storage"
            }
            Self::Unavailable => "world is unavailable",
        }
    }
}

/// One world in a listing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct WorldInfo {
    /// World name.
    pub name: String,
    /// Whether it is currently open in memory. This says nothing about whether the
    /// world is open to join: a stored world opens when it is next named. The
    /// directory JSON ([`directory_json`]) names this field `loaded`, for what it
    /// means; `open` remains the session-wire name for this struct.
    pub open: bool,
    /// How many sessions are live on this world right now (the hub's lease
    /// count for the world; 0 for a stored world). This is a count only: the
    /// directory never names who is present (#812 shape ruling, 2026-10-29).
    pub presence: usize,
}

/// The JSON shape of a world directory listing: the shared serializer for the
/// directory feed (#812). The CLI's `id world list --json` prints exactly this,
/// and the web UI's directory surface is expected to consume the same shape.
///
/// The shape is `{ "default": <name>, "worlds": [{ "name": ..., "loaded": ...,
/// "default": ..., "presence": ... }] }`. The per-world field for
/// [`WorldInfo::open`] is named `loaded`, because that is what the value
/// means — the world is currently open in memory — and not open-to-join: a
/// world with `loaded: false` is stored and opens when selected. `presence`
/// is the count of sessions live on the world right now (#812): a count
/// only, never an identity — who is present is not directory data.
#[must_use]
pub fn directory_json(worlds: &[WorldInfo], default: &str) -> serde_json::Value {
    let worlds: Vec<serde_json::Value> = worlds
        .iter()
        .map(|world| {
            serde_json::json!({
                "name": world.name,
                "loaded": world.open,
                "default": world.name == default,
                "presence": world.presence,
            })
        })
        .collect();
    serde_json::json!({
        "default": default,
        "worlds": worlds,
    })
}

struct Slot {
    service: OnceCell<WorldService>,
    leases: AtomicUsize,
    last_active: StdMutex<Instant>,
    graph_services_attached: StdMutex<Arc<OnceCell<()>>>,
}

impl Slot {
    fn new() -> Self {
        Self {
            service: OnceCell::new(),
            leases: AtomicUsize::new(0),
            last_active: StdMutex::new(Instant::now()),
            graph_services_attached: StdMutex::new(Arc::new(OnceCell::new())),
        }
    }

    fn touch(&self) {
        if let Ok(mut last) = self.last_active.lock() {
            *last = Instant::now();
        }
    }

    fn idle_for(&self) -> Duration {
        self.last_active
            .lock()
            .map_or(Duration::ZERO, |last| last.elapsed())
    }
}

struct HubInner {
    opener: Option<Arc<dyn WorldOpener>>,
    admin_token: Option<String>,
    default_world: String,
    limits: HubLimits,
    sessions: Arc<Semaphore>,
    slots: StdMutex<HashMap<String, Arc<Slot>>>,
    replays: StdMutex<crate::directory_auth::ReplayGuard>,
    /// Worlds attributed to accounts for the per-account world-count
    /// quota (#1067, F12.10). Taken only under (or after) the slots
    /// lock, never before it, so the two locks cannot deadlock.
    account_worlds: StdMutex<AccountWorldQuota>,
    /// Storage bytes charged to accounts for the per-account
    /// storage quota (#1067, F12.10, #8546). Shared with leased
    /// [`WorldService`] instances so apply-time update checks share the
    /// hub's single ledger. `0` max means unbounded, so an unconfigured
    /// hub behaves exactly as before.
    account_storage: Arc<StdMutex<AccountStorageQuota>>,
    /// One sustained pressure controller for this host's shared capacity.
    overload: StdMutex<OverloadController>,
    /// When a guest frame last fed the controller a sample (#20616):
    /// see [`WorldHub::refresh_overload`].
    overload_sampled_at: StdMutex<Option<std::time::Instant>>,
    /// Optional default host graph/hint/activity/Atlas services attached to
    /// worlds opened or leased through this hub.
    default_graph_services: StdMutex<Option<Arc<OwnedGraphHostServices>>>,
}

/// The shortest gap between two hotness samples taken for guest frames
/// (#20616). The hotness window holds eight samples, so this keeps it
/// spanning at least eight seconds however fast frames arrive.
pub const OVERLOAD_GUEST_SAMPLE_INTERVAL: std::time::Duration = std::time::Duration::from_secs(1);

/// Registry of worlds. Cheap to clone.
///
/// A hub may carry a *pin* (#5728): a view of the same registry that
/// names exactly one world. Every world-resolving operation on a
/// pinned view — [`WorldHub::lease`], [`WorldHub::create`],
/// [`WorldHub::list`], [`WorldHub::default_world`] — is confined to
/// the pinned world; naming any other world behaves exactly as if
/// that world did not exist. The program-only router
/// (`create_program_router`) serves its session bridge through a
/// pinned view, so a listener bound to one world cannot be used to
/// reach another, whichever bridge entry point a request takes
/// (HTTP handlers, explore pages, websocket sessions). The pin lives
/// here, at the one choke point every bridge path resolves through,
/// rather than as a check each handler must remember to make.
#[derive(Clone)]
pub struct WorldHub {
    inner: Arc<HubInner>,
    pin: Option<Arc<str>>,
}

impl std::fmt::Debug for WorldHub {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorldHub")
            .field("default_world", &self.inner.default_world)
            .field("open", &self.open_count())
            .finish_non_exhaustive()
    }
}

impl From<WorldService> for WorldHub {
    fn from(service: WorldService) -> Self {
        Self::single(service)
    }
}

/// A session's claim on one open world; releasing it makes the world
/// eligible for idle eviction again.
pub struct WorldLease {
    service: WorldService,
    name: String,
    slot: Arc<Slot>,
    _permit: OwnedSemaphorePermit,
}

impl std::fmt::Debug for WorldLease {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorldLease")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

impl WorldLease {
    /// The leased world.
    #[must_use]
    pub const fn service(&self) -> &WorldService {
        &self.service
    }

    /// The world's name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }
}

impl WorldLease {
    /// Whether this session may read `owner`'s directory.
    ///
    /// # Errors
    ///
    /// See [`WorldLease::authorize`].
    pub async fn authorize_read(&self, owner: &Self) -> Result<(), ResolveError> {
        self.authorize(owner, CrossAccess::Read).await
    }

    /// Whether this session's world may write into `owner`.
    ///
    /// # Errors
    ///
    /// See [`WorldLease::authorize`].
    pub async fn authorize_write(&self, owner: &Self) -> Result<(), ResolveError> {
        self.authorize(owner, CrossAccess::Write).await
    }

    /// The single cross-world gate. Same-world access always passes. A denial
    /// is reported as an unknown world, like a missing one.
    ///
    /// # Errors
    ///
    /// [`ResolveError::UnknownWorld`] when denied; [`ResolveError::Unavailable`]
    /// when either world cannot answer.
    async fn authorize(&self, owner: &Self, access: CrossAccess) -> Result<(), ResolveError> {
        if self.name == owner.name {
            return Ok(());
        }
        let reader = self
            .service
            .world()
            .policy()
            .await
            .map_err(|_| ResolveError::Unavailable)?;
        let target = owner
            .service
            .world()
            .policy()
            .await
            .map_err(|_| ResolveError::Unavailable)?;
        if cross_world_allowed(
            access,
            reader.isolation,
            target.isolation,
            target.cross_world_write,
        ) {
            Ok(())
        } else {
            Err(ResolveError::UnknownWorld)
        }
    }
}

/// What one world asks of another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CrossAccess {
    /// Reading the other world's directory.
    Read,
    /// Writing into the other world.
    Write,
}

/// The cross-world rule. A read needs both worlds unisolated. A write also
/// needs the target's cross-world write setting on.
#[must_use]
pub const fn cross_world_allowed(
    access: CrossAccess,
    reader: Isolation,
    owner: Isolation,
    owner_write: bool,
) -> bool {
    let both_unisolated = matches!(
        (reader, owner),
        (Isolation::Unisolated, Isolation::Unisolated)
    );
    match access {
        CrossAccess::Read => both_unisolated,
        CrossAccess::Write => both_unisolated && owner_write,
    }
}

impl Drop for WorldLease {
    fn drop(&mut self) {
        self.slot.touch();
        self.slot.leases.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Releases the lease `acquire_slot` counted if `lease_with` leaves without
/// handing it to a [`WorldLease`] — on the error path, and on cancellation
/// of the open await (for example the envelope acceptor's per-stream
/// deadline dropping a callback mid-lease). Without this, a cancelled open
/// leaks the count forever: the slot can never be evicted, and an
/// uninitialized slot is never removed from the map.
struct SlotLeaseGuard {
    hub: WorldHub,
    name: String,
    slot: Arc<Slot>,
    /// The account this acquire acted for, if any.
    account: Option<String>,
    /// Whether this acquire recorded a new world hold for `account`
    /// (rolled back if the guard drops while armed).
    noted: bool,
    /// Storage bytes this acquire charged for `account` (rolled back
    /// with the hold if the guard drops while armed).
    storage_charged: u64,
    armed: bool,
}

impl Drop for SlotLeaseGuard {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        if self.noted
            && let Some(account) = self.account.as_deref()
            && let Ok(mut worlds) = self.hub.inner.account_worlds.lock()
        {
            worlds.release(account, &self.name);
            self.hub.release_storage_as(account, self.storage_charged);
        }
        self.slot.leases.fetch_sub(1, Ordering::AcqRel);
        if let Ok(mut slots) = self.hub.inner.slots.lock()
            && self.slot.leases.load(Ordering::Acquire) == 0
            && self.slot.service.get().is_none()
            && slots
                .get(&self.name)
                .is_some_and(|held| Arc::ptr_eq(held, &self.slot))
        {
            slots.remove(&self.name);
        }
    }
}

impl WorldHub {
    /// A hub that builds worlds with `opener`.
    #[must_use]
    pub fn new(
        opener: Arc<dyn WorldOpener>,
        admin_token: Option<String>,
        default_world: impl Into<String>,
        limits: HubLimits,
    ) -> Self {
        Self::build(Some(opener), admin_token, default_world.into(), limits)
    }

    /// A hub around one existing world, named [`DEFAULT_WORLD_NAME`]: it can
    /// neither create nor evict worlds.
    #[must_use]
    pub fn single(service: WorldService) -> Self {
        Self::single_named(DEFAULT_WORLD_NAME, service)
    }

    /// Like [`Self::single`] with an explicit name.
    #[must_use]
    pub fn single_named(name: &str, service: WorldService) -> Self {
        let hub = Self::build(
            None,
            service.admin_token().map(str::to_owned),
            name.to_owned(),
            HubLimits::default(),
        );
        let slot = Arc::new(Slot::new());
        let _ = slot.service.set(service);
        if let Ok(mut slots) = hub.inner.slots.lock() {
            slots.insert(name.to_owned(), slot);
        }
        hub
    }

    fn build(
        opener: Option<Arc<dyn WorldOpener>>,
        admin_token: Option<String>,
        default_world: String,
        limits: HubLimits,
    ) -> Self {
        Self {
            pin: None,
            inner: Arc::new(HubInner {
                opener,
                admin_token,
                default_world,
                limits,
                sessions: Arc::new(Semaphore::new(limits.max_sessions.max(1))),
                slots: StdMutex::new(HashMap::new()),
                replays: StdMutex::new(crate::directory_auth::ReplayGuard::after_boot(
                    crate::time::unix_ms(),
                    limits.signed_boot_window,
                )),
                account_worlds: StdMutex::new(AccountWorldQuota::new(
                    limits.max_worlds_per_account,
                )),
                account_storage: Arc::new(StdMutex::new(AccountStorageQuota::new(
                    limits.max_storage_bytes_per_account,
                ))),
                overload: StdMutex::new(OverloadController::default()),
                overload_sampled_at: StdMutex::new(None),
                default_graph_services: StdMutex::new(None),
            }),
        }
    }

    /// Configure default host graph, auto-hint, activity, and Atlas Search
    /// services attached to worlds opened or leased through this hub (including
    /// [`WorldHub::single`] and [`WorldHub::single_named`]).
    #[must_use]
    pub fn with_graph_services(self, services: Arc<OwnedGraphHostServices>) -> Self {
        if let Ok(mut slot) = self.inner.default_graph_services.lock() {
            *slot = Some(services);
        }
        if let Ok(slots) = self.inner.slots.lock() {
            for slot in slots.values() {
                if let Ok(mut cell) = slot.graph_services_attached.lock() {
                    *cell = Arc::new(OnceCell::new());
                }
            }
        }
        self
    }

    fn default_graph_services(&self) -> Option<Arc<OwnedGraphHostServices>> {
        self.inner
            .default_graph_services
            .lock()
            .ok()
            .and_then(|slot| slot.clone())
    }

    /// A view of this hub pinned to `name` (#5728): the same
    /// registry, sessions, and admin token, but every resolution is
    /// confined to the one world (see the type's docs). The unpinned
    /// hub is unaffected.
    #[must_use]
    pub fn pinned_to(&self, name: &str) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
            pin: Some(Arc::from(name)),
        }
    }

    /// The world this view is pinned to, if any.
    #[must_use]
    pub fn pinned_world(&self) -> Option<&str> {
        self.pin.as_deref()
    }

    /// Whether this view may resolve `name`: always true unpinned;
    /// on a pinned view only the pinned world itself resolves.
    fn pin_allows(&self, name: &str) -> bool {
        self.pin.as_deref().is_none_or(|pin| pin == name)
    }

    /// Name sessions get when they name no world: the pinned world
    /// on a pinned view, the hub's default otherwise.
    #[must_use]
    pub fn default_world(&self) -> &str {
        self.pin.as_deref().unwrap_or(&self.inner.default_world)
    }

    /// The server-configured storage partition, if this hub is partitioned.
    /// This value comes from the opener configuration, never from a world
    /// name, journal, or caller-supplied hint.
    #[must_use]
    pub fn partition(&self) -> Option<&str> {
        self.inner
            .opener
            .as_ref()
            .and_then(|opener| opener.partition())
    }

    /// Whether the authenticated caller belongs to this hub's configured
    /// partition. Caller jurisdiction must be resolved by a trusted server
    /// transport.
    #[must_use]
    pub fn admits_caller_jurisdiction(&self, caller_jurisdiction: Option<&str>) -> bool {
        caller_partition_matches(self.partition(), caller_jurisdiction)
    }

    /// Whether `token` is the process-wide admin token.
    #[must_use]
    pub fn admin_ok(&self, token: &str) -> bool {
        self.inner
            .admin_token
            .as_deref()
            .filter(|expected| !expected.is_empty())
            .is_some_and(|expected| {
                crate::world_session::secret_eq(expected.as_bytes(), token.as_bytes())
            })
    }

    /// The key a signed request proves, once its signature and time check and
    /// its nonce is unused.
    ///
    /// # Errors
    ///
    /// Fails with an unauthenticated refusal for a bad, stale, or reused request,
    /// and with a rate-limited refusal during the boot window.
    pub fn verify_signed(
        &self,
        signed: &crate::directory_auth::Signed,
        method: &str,
        target: &str,
        body: &[u8],
    ) -> Result<String> {
        let mut replays = self
            .inner
            .replays
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        crate::directory_auth::verify_signed(
            &mut replays,
            signed,
            method,
            target,
            body,
            crate::time::unix_ms(),
        )
    }

    /// Number of worlds currently open.
    #[must_use]
    pub fn open_count(&self) -> usize {
        self.inner.slots.lock().map_or(0, |slots| slots.len())
    }

    /// Aggregate capacity metrics from the hub's currently opened worlds.
    /// Each slot contributes once, regardless of how many sessions reconnect
    /// or hold leases against it.
    #[must_use]
    pub fn capacity_metrics(&self) -> HostCapacitySnapshot {
        let contributors = self
            .inner
            .slots
            .lock()
            .map(|slots| {
                slots
                    .values()
                    .filter_map(|slot| {
                        slot.service.get().map(|service| {
                            (
                                service.metrics.clone(),
                                u64::try_from(slot.leases.load(Ordering::Acquire))
                                    .unwrap_or(u64::MAX),
                            )
                        })
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let snapshots = contributors
            .into_iter()
            .map(|(metrics, sessions)| metrics.snapshot(sessions))
            .collect::<Vec<_>>();
        let host = HostCapacitySnapshot::aggregate(&snapshots);
        let mut hotness = HotnessReport {
            samples: snapshots
                .iter()
                .map(|snapshot| snapshot.hotness.samples)
                .min()
                .unwrap_or_default(),
            ..HotnessReport::default()
        };
        for snapshot in &snapshots {
            if snapshot.hotness.band > hotness.band {
                hotness.band = snapshot.hotness.band;
            }
            hotness
                .fired
                .extend(snapshot.hotness.fired.iter().map(|fired| FiredSignal {
                    signal: fired.signal,
                    band: fired.band,
                }));
        }
        if let Ok(mut controller) = self.inner.overload.lock() {
            controller.observe(&hotness, &host);
        }
        host
    }

    /// Feed the overload controller a fresh sample for a guest frame, at
    /// most once per [`OVERLOAD_GUEST_SAMPLE_INTERVAL`] (#20616), and
    /// return its decision. Every [`Self::capacity_metrics`] call retains
    /// one hotness sample, so sampling on each frame let a single
    /// participant's flood shrink the "sustained" window to a few dozen
    /// milliseconds of its own traffic and push the whole host into
    /// refusing new guest work.
    pub fn refresh_overload(&self) -> OverloadReport {
        let due = self
            .inner
            .overload_sampled_at
            .lock()
            .is_ok_and(|mut sampled_at| {
                let now = std::time::Instant::now();
                let due = sampled_at.is_none_or(|at| {
                    now.saturating_duration_since(at) >= OVERLOAD_GUEST_SAMPLE_INTERVAL
                });
                if due {
                    *sampled_at = Some(now);
                }
                due
            });
        if due {
            let _ = self.capacity_metrics();
        }
        self.overload_report()
    }

    /// Return the most recent host pressure decision. `capacity_metrics`
    /// refreshes it from the current shared metrics before this is read.
    #[must_use]
    pub fn overload_report(&self) -> OverloadReport {
        self.inner.overload.lock().map_or_else(
            |_| OverloadReport::default(),
            |controller| controller.report(),
        )
    }

    /// Claim `name` (default world when `None`) for a session.
    ///
    /// `admin` is the admin token the request carries, if any: a valid one
    /// may create a world that does not exist yet.
    ///
    /// # Errors
    ///
    /// See [`ResolveError`].
    pub async fn lease(
        &self,
        name: Option<&str>,
        admin: Option<&str>,
    ) -> Result<WorldLease, ResolveError> {
        self.lease_as(name, admin, None).await
    }

    /// Claim `name` for a session acting for `account` (#1067, F12.10
    /// per-account world quotas).
    ///
    /// Behaves exactly like [`Self::lease`], except a creation this
    /// call would perform — an admin creation of a world that does
    /// not exist yet — is charged against the account's world-count
    /// quota and refused with [`ResolveError::TooManyWorlds`] when
    /// the account is already at its limit. Naming (or reopening) a
    /// world the hub already knows is never a new hold and is never
    /// refused by the quota; a `None` account skips the quota, as
    /// every pre-quota path does.
    ///
    /// # Errors
    ///
    /// See [`ResolveError`].
    pub async fn lease_as(
        &self,
        name: Option<&str>,
        admin: Option<&str>,
        account: Option<&str>,
    ) -> Result<WorldLease, ResolveError> {
        let name = name.unwrap_or_else(|| self.default_world());
        // A pinned view resolves only its own world (#5728): any
        // other name is UnknownWorld, exactly as if the world did
        // not exist — and it is refused here, before any slot is
        // claimed, so a refused name is never leased or created.
        if !self.pin_allows(name) {
            return Err(ResolveError::UnknownWorld);
        }
        validate_world_name(name).map_err(|_| ResolveError::InvalidName)?;
        let permit = Arc::clone(&self.inner.sessions)
            .try_acquire_owned()
            .map_err(|_| ResolveError::Busy)?;
        let create = admin.is_some_and(|token| self.admin_ok(token));
        self.lease_with(name, create, permit, account).await
    }

    async fn lease_with(
        &self,
        name: &str,
        create: bool,
        permit: OwnedSemaphorePermit,
        account: Option<&str>,
    ) -> Result<WorldLease, ResolveError> {
        let (slot, evicted, noted, storage_charged) = self.acquire_slot(name, create, account)?;
        // Armed until the lease is handed to the caller: dropping the guard
        // (error return, or cancellation of the awaits below) releases the
        // counted lease exactly once, and rolls back a world hold this
        // acquire recorded, so a creation that never opens charges no quota.
        let mut guard = SlotLeaseGuard {
            hub: self.clone(),
            name: name.to_owned(),
            slot: Arc::clone(&slot),
            account: account.map(str::to_owned),
            noted,
            storage_charged,
            armed: true,
        };
        for (victim, service) in evicted {
            let _ = service.world().shutdown().await;
            if let Some(opener) = self.inner.opener.as_ref() {
                opener.closed(&victim);
            }
        }
        let opened = slot
            .service
            .get_or_try_init(|| async {
                let Some(opener) = self.inner.opener.as_ref() else {
                    return Err(ResolveError::UnknownWorld);
                };
                match opener.open(name, create).await {
                    Ok(Some(service)) => Ok(service),
                    Ok(None) => Err(ResolveError::UnknownWorld),
                    Err(error) => {
                        tracing::error!("world {name}: open failed: {error:#}");
                        Err(ResolveError::Unavailable)
                    }
                }
            })
            .await;
        match opened {
            Ok(service) => {
                // F12.14 (code#1068): every world this hub opens -
                // created, reopened after eviction, or its pinned
                // single world - carries the hub's portal transport
                // sink, installed on lease when it has none yet, so
                // portal sends work in production and not only in
                // tests that install a sink by hand (CodeRabbit
                // finding on PR #10840). Install-if-absent: a sink
                // a world already carries is never displaced.
                service
                    .world()
                    .install_portal_delivery(self.portal_delivery());
                if self.storage_limit_per_account() > 0 {
                    service.install_storage_quota(self.storage_quota());
                }
                if let Some(graph_services) = self.default_graph_services() {
                    let attach_cell = slot.graph_services_attached.lock().map_or_else(
                        |poisoned| Arc::clone(&poisoned.into_inner()),
                        |cell| Arc::clone(&cell),
                    );
                    attach_cell
                        .get_or_init(|| async {
                            service
                                .world()
                                .attach_graph_services(Some(graph_services))
                                .await;
                        })
                        .await;
                }
                guard.armed = false;
                Ok(WorldLease {
                    service: service.clone(),
                    name: name.to_owned(),
                    slot,
                    _permit: permit,
                })
            }
            // The guard's drop releases the counted lease and removes the
            // still-uninitialized slot, as the manual cleanup here used to.
            Err(error) => Err(error),
        }
    }

    /// Find or create the slot for `name` and count a lease on it. Returns
    /// the worlds evicted to make room (name and service), to be shut down
    /// by the caller — plus whether this call recorded a new world hold
    /// for `account` and how many storage bytes it charged (both for the
    /// [`SlotLeaseGuard`] rollback).
    ///
    /// A slot that already exists is never a new hold, so the
    /// per-account quota cannot refuse a reopen; a `None` account
    /// skips the quota entirely. Refusing with
    /// [`ResolveError::TooManyWorlds`] reuses the global ceiling's
    /// refusal, so every bridge path handles it as it already does;
    /// a storage refusal is [`ResolveError::StorageQuota`], whose
    /// message the session bridge surfaces verbatim.
    fn acquire_slot(
        &self,
        name: &str,
        create: bool,
        account: Option<&str>,
    ) -> Result<(Arc<Slot>, Vec<(String, WorldService)>, bool, u64), ResolveError> {
        let mut slots = self
            .inner
            .slots
            .lock()
            .map_err(|_| ResolveError::Unavailable)?;
        if let Some(slot) = slots.get(name) {
            // Counted under the map lock so eviction cannot slip in between.
            slot.leases.fetch_add(1, Ordering::AcqRel);
            slot.touch();
            return Ok((Arc::clone(slot), Vec::new(), false, 0));
        }
        let opener = self
            .inner
            .opener
            .as_ref()
            .ok_or(ResolveError::UnknownWorld)?;
        if !create && !opener.exists(name) {
            return Err(ResolveError::UnknownWorld);
        }
        let mut evicted = Vec::new();
        while slots.len() >= self.inner.limits.max_open_worlds.max(1) {
            let victim = opener
                .durable()
                .then(|| {
                    slots
                        .iter()
                        .filter(|(key, slot)| {
                            slot.leases.load(Ordering::Acquire) == 0
                                && slot.service.get().is_some()
                                && !opener.pinned(key)
                        })
                        .max_by_key(|(_, slot)| slot.idle_for())
                        .map(|(key, _)| key.clone())
                })
                .flatten();
            let Some(victim) = victim else {
                return Err(ResolveError::TooManyWorlds);
            };
            if let Some(slot) = slots.remove(&victim)
                && let Some(service) = slot.service.get()
            {
                evicted.push((victim, service.clone()));
            }
        }
        let slot = Arc::new(Slot::new());
        slot.leases.store(1, Ordering::Release);
        // The per-account quota is checked and recorded under the same
        // map lock as the slot insert, so two concurrent creations for
        // one account cannot both slip past the limit. The hold is
        // rolled back by the lease guard when the open never completes.
        // A new hold also charges the world's measured bytes against
        // the account's storage quota (#1067, F12.10): the charge reads
        // the opener's stored size (a stat, never an open) and refuses
        // whole with `StorageQuota` before the slot is inserted, so a
        // refused create leaves no slot, no hold, and no charge.
        let mut noted = false;
        let mut storage_charged: u64 = 0;
        if let Some(account) = account
            && let Ok(mut worlds) = self.inner.account_worlds.lock()
        {
            match worlds.try_acquire(account, name) {
                Ok(new_hold) => noted = new_hold,
                Err(_) => return Err(ResolveError::TooManyWorlds),
            }
            if noted && let Ok(mut storage) = self.inner.account_storage.lock() {
                let bytes = opener.stored_bytes(name).unwrap_or(0);
                if storage.try_charge(account, bytes).is_err() {
                    worlds.release(account, name);
                    return Err(ResolveError::StorageQuota);
                }
                storage_charged = bytes;
            }
        }
        slots.insert(name.to_owned(), Arc::clone(&slot));
        Ok((slot, evicted, noted, storage_charged))
    }

    /// The cross-world schedule delivery sink backed by this hub
    /// (#1355 part 2): install it on a world's handle
    /// (`WorldHandle::set_schedule_delivery`) and that world's outbound
    /// schedule fires are delivered through the hub to their target
    /// worlds. Delivery leases the target (never creates it) and answers
    /// with the target's durable acceptance.
    #[must_use]
    pub fn schedule_delivery(&self) -> Arc<dyn ScheduleDelivery> {
        Arc::new(HubScheduleDelivery { hub: self.clone() })
    }

    /// The F12.14 portal transport sink backed by this hub
    /// (code#1068 wiring slice): install it on a world's handle
    /// (`WorldHandle::set_portal_delivery`) and that world's outbound
    /// portal sends are checked against the peer's grant book and
    /// delivered through the hub to the target world. The sink
    /// leases worlds (never creates them); policy stays in the
    /// actors.
    #[must_use]
    pub fn portal_delivery(&self) -> Arc<dyn PortalDelivery> {
        Arc::new(HubPortalDelivery { hub: self.clone() })
    }

    /// Open the default world (creating it), for startup.
    ///
    /// # Errors
    ///
    /// Fails if the world cannot be opened.
    pub async fn open_default(&self) -> Result<WorldService> {
        tracing::info!("serve startup: open_default acquiring session permit (#190 breadcrumb)");
        let permit = Arc::clone(&self.inner.sessions)
            .acquire_owned()
            .await
            .map_err(|e| anyhow::anyhow!("session limiter closed: {e}"))?;
        tracing::info!(
            "serve startup: open_default session permit acquired, leasing world (#190 breadcrumb)"
        );
        let name = self.inner.default_world.clone();
        let lease = self
            .lease_with(&name, true, permit, None)
            .await
            .map_err(|e| anyhow::anyhow!("open default world: {}", e.message()))?;
        tracing::info!("serve startup: open_default lease acquired (#190 breadcrumb)");
        Ok(lease.service().clone())
    }

    /// Create `name` if it does not exist. Returns whether it was created.
    ///
    /// # Errors
    ///
    /// See [`ResolveError`]; hubs without an opener cannot create worlds.
    pub async fn create(&self, name: &str) -> Result<bool, ResolveError> {
        self.create_as(name, None).await
    }

    /// Create `name` for `account` if it does not exist (#1067, F12.10
    /// per-account world quotas). Returns whether it was created.
    ///
    /// Behaves exactly like [`Self::create`], except a creation is
    /// charged against the account's world-count quota and refused
    /// with [`ResolveError::TooManyWorlds`] when the account is
    /// already at its limit. Creating nothing new — the world
    /// already exists — is never refused by the quota; a `None`
    /// account skips the quota, as every pre-quota path does.
    ///
    /// # Errors
    ///
    /// See [`ResolveError`]; hubs without an opener cannot create worlds.
    pub async fn create_as(&self, name: &str, account: Option<&str>) -> Result<bool, ResolveError> {
        // A pinned view may create only its own world (#5728).
        if !self.pin_allows(name) {
            return Err(ResolveError::UnknownWorld);
        }
        validate_world_name(name).map_err(|_| ResolveError::InvalidName)?;
        let opener = self
            .inner
            .opener
            .as_ref()
            .ok_or(ResolveError::UnknownWorld)?;
        let existed = opener.exists(name)
            || self
                .inner
                .slots
                .lock()
                .is_ok_and(|slots| slots.contains_key(name));
        let permit = Arc::clone(&self.inner.sessions)
            .try_acquire_owned()
            .map_err(|_| ResolveError::Busy)?;
        let _lease = self.lease_with(name, true, permit, account).await?;
        Ok(!existed)
    }

    /// Charge `bytes` of storage to `account` against the hub's
    /// per-account storage quota (#1067, F12.10).
    ///
    /// Whole-charge refusal, mirroring the ledger: a charge past the
    /// limit charges nothing and reports the typed refusal, so a
    /// refused write leaves the account exactly as it was. A hub
    /// with no storage bound (`0`) admits every charge. This is the
    /// explicit entry point the write-path measurement slice will
    /// call once it measures a world's bytes; until then charges
    /// come only from callers that name their bytes.
    ///
    /// # Errors
    ///
    /// [`AccountStorageRefusal`] when the charge would take the
    /// account past its limit (or overflow).
    pub fn try_charge_storage_as(
        &self,
        account: &str,
        bytes: u64,
    ) -> Result<(), AccountStorageRefusal> {
        self.inner
            .account_storage
            .lock()
            .map_or(Ok(()), |mut storage| storage.try_charge(account, bytes))
    }

    /// Release `bytes` of storage from `account`'s quota (#1067,
    /// F12.10). Saturates at zero and drops empty accounts; a
    /// release for an account with no charges changes nothing.
    pub fn release_storage_as(&self, account: &str, bytes: u64) {
        if let Ok(mut storage) = self.inner.account_storage.lock() {
            storage.release(account, bytes);
        }
    }

    /// Storage bytes currently charged to `account` (#1067, F12.10).
    /// For reporting: the quota state through the same read as the
    /// charge path.
    #[must_use]
    pub fn storage_charged_by(&self, account: &str) -> u64 {
        self.inner
            .account_storage
            .lock()
            .map_or(0, |storage| storage.charged_by(account))
    }

    /// The hub's per-account storage limit in bytes (`0` =
    /// unbounded), from [`HubLimits::max_storage_bytes_per_account`].
    #[must_use]
    pub fn storage_limit_per_account(&self) -> u64 {
        self.inner
            .account_storage
            .lock()
            .map_or(0, |storage| storage.max_bytes())
    }

    /// The hub's shared per-account storage quota ledger (#1067, #8546).
    pub(crate) fn storage_quota(&self) -> Arc<StdMutex<AccountStorageQuota>> {
        Arc::clone(&self.inner.account_storage)
    }

    /// Worlds in storage plus any open ones, sorted by name. A
    /// pinned view lists only its own world (#5728): other worlds'
    /// names are not disclosed through it.
    #[must_use]
    pub fn list(&self) -> Vec<WorldInfo> {
        let mut names: std::collections::BTreeMap<String, (bool, usize)> = self
            .inner
            .opener
            .as_ref()
            .map(|opener| opener.list())
            .unwrap_or_default()
            .into_iter()
            .map(|name| (name, (false, 0)))
            .collect();
        if let Ok(slots) = self.inner.slots.lock() {
            for (name, slot) in slots.iter() {
                if slot.service.get().is_some() {
                    names.insert(name.clone(), (true, slot.leases.load(Ordering::Acquire)));
                }
            }
        }
        names
            .into_iter()
            .filter(|(name, _)| self.pin_allows(name))
            .map(|(name, (open, presence))| WorldInfo {
                name,
                open,
                presence,
            })
            .collect()
    }

    /// Shut down durable worlds that no session has used for `idle`. They
    /// reopen from their journal when next named. Returns how many closed.
    pub async fn evict_idle(&self, idle: Duration) -> usize {
        let Some(opener) = self.inner.opener.as_ref().filter(|o| o.durable()) else {
            return 0;
        };
        let victims: Vec<(String, WorldService)> = {
            let Ok(mut slots) = self.inner.slots.lock() else {
                return 0;
            };
            let names: Vec<String> = slots
                .iter()
                .filter(|(name, slot)| {
                    slot.service.get().is_some()
                        && slot.leases.load(Ordering::Acquire) == 0
                        && slot.idle_for() >= idle
                        && !opener.pinned(name)
                })
                .map(|(name, _)| name.clone())
                .collect();
            names
                .into_iter()
                .filter_map(|name| {
                    let slot = slots.remove(&name)?;
                    let service = slot.service.get().cloned()?;
                    Some((name, service))
                })
                .collect()
        };
        let closed = victims.len();
        for (name, service) in victims {
            let _ = service.world().shutdown().await;
            opener.closed(&name);
        }
        closed
    }

    /// Run [`Self::evict_idle`] every `period` until the hub is dropped.
    pub fn spawn_evictor(&self, period: Duration, idle: Duration) -> JoinHandle<()> {
        let weak: Weak<HubInner> = Arc::downgrade(&self.inner);
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(period);
            ticker.tick().await;
            loop {
                ticker.tick().await;
                let Some(inner) = weak.upgrade() else {
                    return;
                };
                let closed = Self { inner, pin: None }.evict_idle(idle).await;
                if closed > 0 {
                    tracing::info!("world hub: closed {closed} idle world(s)");
                }
            }
        })
    }

    /// Attempt the due outbox envelopes of every open world every `period`
    /// until the hub is dropped.
    pub fn spawn_outbox_flush(&self, period: Duration, endpoint: iroh::Endpoint) -> JoinHandle<()> {
        let weak: Weak<HubInner> = Arc::downgrade(&self.inner);
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(period);
            ticker.tick().await;
            loop {
                ticker.tick().await;
                let Some(inner) = weak.upgrade() else {
                    return;
                };
                Self { inner, pin: None }.flush_outboxes(&endpoint).await;
            }
        })
    }

    async fn flush_outboxes(&self, endpoint: &iroh::Endpoint) {
        let services: Vec<WorldService> = self
            .inner
            .slots
            .lock()
            .map(|slots| {
                slots
                    .values()
                    .filter_map(|slot| slot.service.get().cloned())
                    .collect()
            })
            .unwrap_or_default();
        let now = crate::time::unix_ms();
        for service in services {
            if let Err(error) = service.flush_outbox(endpoint, now).await {
                tracing::warn!("world hub: outbox flush failed: {error:#}");
            }
        }
    }

    /// The service of `name` when it is open in this hub, without
    /// opening it.
    #[must_use]
    pub fn open_service(&self, name: &str) -> Option<WorldService> {
        if !self.pin_allows(name) {
            return None;
        }
        self.inner
            .slots
            .lock()
            .ok()?
            .get(name)
            .and_then(|slot| slot.service.get().cloned())
    }

    /// Shut `name` down now, for an operator's stop (#10697): its slot
    /// leaves the hub at once, so the next session reopens it from
    /// storage, and sessions still holding it see the world drained.
    /// Unlike an idle close the opener is not told: the caller records
    /// the stop. Returns whether `name` was open; a world still opening
    /// is left alone.
    ///
    /// # Errors
    ///
    /// Fails when the world does not shut down cleanly.
    pub async fn close(&self, name: &str) -> Result<bool> {
        let service = {
            let Ok(mut slots) = self.inner.slots.lock() else {
                return Ok(false);
            };
            if slots
                .get(name)
                .is_none_or(|slot| slot.service.get().is_none())
            {
                return Ok(false);
            }
            slots
                .remove(name)
                .and_then(|slot| slot.service.get().cloned())
        };
        let Some(service) = service else {
            return Ok(false);
        };
        service.world().shutdown().await?;
        Ok(true)
    }

    /// Shut every open world down (process exit).
    pub async fn shutdown_all(&self) {
        let services: Vec<WorldService> = self
            .inner
            .slots
            .lock()
            .map(|mut slots| {
                slots
                    .drain()
                    .filter_map(|(_, slot)| slot.service.get().cloned())
                    .collect()
            })
            .unwrap_or_default();
        for service in services {
            let _ = service.world().shutdown().await;
        }
    }
}

#[cfg(any(test, feature = "test-utils"))]
#[allow(clippy::unwrap_used)]
pub mod testing {
    use super::*;
    use crate::world::{WorldCore, WorldHandle, WorldLimits};

    /// In-memory worlds; `known` simulates worlds that exist in storage.
    pub struct MemoryOpener {
        pub(crate) known: StdMutex<Vec<String>>,
        pub(crate) opens: AtomicUsize,
        pub(crate) durable: bool,
        /// Names the hub reported closed, in order.
        pub(crate) closed: StdMutex<Vec<String>>,
        /// Names an operator pinned always-live.
        pub(crate) pinned: StdMutex<Vec<String>>,
    }

    impl MemoryOpener {
        pub fn new(durable: bool) -> Arc<Self> {
            Arc::new(Self {
                known: StdMutex::new(Vec::new()),
                opens: AtomicUsize::new(0),
                durable,
                closed: StdMutex::new(Vec::new()),
                pinned: StdMutex::new(Vec::new()),
            })
        }
    }

    impl WorldOpener for MemoryOpener {
        fn open<'a>(&'a self, name: &'a str, create: bool) -> OpenFuture<'a> {
            Box::pin(async move {
                self.opens.fetch_add(1, Ordering::SeqCst);
                // Make concurrent first opens overlap.
                tokio::time::sleep(Duration::from_millis(20)).await;
                let mut known = self.known.lock().unwrap();
                if !known.iter().any(|n| n == name) {
                    if !create {
                        return Ok(None);
                    }
                    known.push(name.to_owned());
                }
                let world = WorldHandle::spawn(WorldCore::new(name, WorldLimits::default())?);
                Ok(Some(WorldService::new(world, Some("admin".to_owned()))))
            })
        }

        fn exists(&self, name: &str) -> bool {
            self.known.lock().unwrap().iter().any(|n| n == name)
        }

        fn list(&self) -> Vec<String> {
            self.known.lock().unwrap().clone()
        }

        fn durable(&self) -> bool {
            self.durable
        }

        fn closed(&self, name: &str) {
            self.closed.lock().unwrap().push(name.to_owned());
        }

        fn pinned(&self, name: &str) -> bool {
            self.pinned.lock().unwrap().iter().any(|n| n == name)
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::testing::MemoryOpener;
    use super::*;
    use crate::world::{Authority, WorldCore, WorldHandle, WorldLimits, WorldScopes};

    fn new_hub(opener: &Arc<MemoryOpener>, limits: HubLimits) -> WorldHub {
        let opener: Arc<dyn WorldOpener> = opener.clone();
        WorldHub::new(opener, Some("admin".to_owned()), "lobby", limits)
    }

    /// Oracle (PR #10840 CodeRabbit regression): worlds leased
    /// through a hub carry the hub's portal transport sink with no
    /// manual install - a mutually granted pair leased from the
    /// hub exchanges a portal message in production shape, where
    /// before this fix every production send refused for want of
    /// a sink.
    #[tokio::test]
    async fn hub_leased_worlds_exchange_portal_without_manual_sink() {
        let opener = MemoryOpener::new(false);
        let hub = new_hub(&opener, HubLimits::default());
        hub.create("world-a").await.unwrap();
        hub.create("world-b").await.unwrap();
        let a = hub.lease(Some("world-a"), None).await.unwrap();
        let b = hub.lease(Some("world-b"), None).await.unwrap();
        a.service()
            .world()
            .admin_set_portal_grant("world-b".to_owned(), true)
            .await
            .unwrap();
        b.service()
            .world()
            .admin_set_portal_grant("world-a".to_owned(), true)
            .await
            .unwrap();
        // No set_portal_delivery call anywhere: the hub lease
        // installed its sink on both worlds.
        a.service()
            .world()
            .send_portal_message("world-b".to_owned(), "hello via hub".to_owned())
            .await
            .unwrap();
    }

    /// Oracle (#20616): guest frames feed the overload controller at
    /// most one hotness sample per interval, so a burst of frames cannot
    /// fill the window with its own few milliseconds of traffic.
    #[tokio::test]
    async fn guest_frames_sample_overload_at_most_once_per_interval() {
        let opener = MemoryOpener::new(false);
        let hub = new_hub(&opener, HubLimits::default());
        hub.create("arena").await.unwrap();
        let _lease = hub.lease(Some("arena"), None).await.unwrap();
        for _ in 0..20 {
            let _ = hub.refresh_overload();
        }
        assert_eq!(hub.overload_report().hotness_samples, 1);
        // An explicit capacity read still samples every time.
        let _ = hub.capacity_metrics();
        assert_eq!(hub.overload_report().hotness_samples, 2);
    }

    /// Oracle (#5728): a pinned view resolves only its own world.
    /// Leasing or creating another world is `UnknownWorld` — with no
    /// opener call, so nothing is leased or created as a side
    /// effect — an unnamed lease lands on the pinned world (not the
    /// hub default), the listing shows only the pinned world, and
    /// the unpinned hub is unchanged.
    #[tokio::test]
    async fn pinned_view_resolves_only_its_world() {
        let opener = MemoryOpener::new(false);
        let hub = new_hub(&opener, HubLimits::default());
        hub.create("arena").await.unwrap();
        hub.create("vault").await.unwrap();
        let opens_before = opener.opens.load(Ordering::SeqCst);

        let view = hub.pinned_to("arena");
        assert_eq!(view.pinned_world(), Some("arena"));
        assert_eq!(view.default_world(), "arena");

        // Other worlds do not resolve, and refusing them opens nothing.
        assert_eq!(
            view.lease(Some("vault"), None).await.unwrap_err(),
            ResolveError::UnknownWorld
        );
        assert_eq!(
            view.lease(Some("vault"), Some("admin")).await.unwrap_err(),
            ResolveError::UnknownWorld
        );
        assert_eq!(
            view.create("vault").await.unwrap_err(),
            ResolveError::UnknownWorld
        );
        assert_eq!(opener.opens.load(Ordering::SeqCst), opens_before);

        // The pinned world resolves, named or unnamed.
        let lease = view.lease(Some("arena"), None).await.unwrap();
        drop(lease);
        let lease = view.lease(None, None).await.unwrap();
        drop(lease);

        // The listing discloses only the pinned world.
        let listed = view.list();
        let names: Vec<&str> = listed.iter().map(|info| info.name.as_str()).collect();
        assert_eq!(names, ["arena"]);

        // The unpinned hub still resolves and lists everything.
        assert_eq!(hub.default_world(), "lobby");
        let lease = hub.lease(Some("vault"), None).await.unwrap();
        drop(lease);
        let listed = hub.list();
        let names: Vec<&str> = listed.iter().map(|info| info.name.as_str()).collect();
        assert!(
            names.contains(&"arena") && names.contains(&"vault"),
            "{names:?}"
        );
    }

    #[test]
    fn cross_world_truth_table() {
        use CrossAccess::{Read, Write};
        use Isolation::{Isolated, Unisolated};
        for owner_write in [false, true] {
            // Reads ignore the target's write setting.
            assert!(cross_world_allowed(
                Read,
                Unisolated,
                Unisolated,
                owner_write
            ));
            assert!(!cross_world_allowed(
                Read,
                Unisolated,
                Isolated,
                owner_write
            ));
            assert!(!cross_world_allowed(
                Read,
                Isolated,
                Unisolated,
                owner_write
            ));
            assert!(!cross_world_allowed(Read, Isolated, Isolated, owner_write));
        }
        // A write needs the writer unisolated, the target unisolated, and its setting on.
        for (reader, owner, owner_write, expected) in [
            (Unisolated, Unisolated, true, true),
            (Unisolated, Unisolated, false, false),
            (Unisolated, Isolated, true, false),
            (Unisolated, Isolated, false, false),
            (Isolated, Unisolated, true, false),
            (Isolated, Unisolated, false, false),
            (Isolated, Isolated, true, false),
            (Isolated, Isolated, false, false),
        ] {
            assert_eq!(
                cross_world_allowed(Write, reader, owner, owner_write),
                expected,
                "write from {reader:?} into {owner:?} with write {owner_write}"
            );
        }
    }

    #[tokio::test]
    async fn authorize_read_follows_isolation() {
        let opener = MemoryOpener::new(false);
        let hub = new_hub(&opener, HubLimits::default());
        let arena = hub.lease(Some("arena"), Some("admin")).await.unwrap();
        let garden = hub.lease(Some("garden"), Some("admin")).await.unwrap();
        assert_eq!(arena.authorize_read(&arena).await, Ok(()));
        assert_eq!(
            arena.authorize_read(&garden).await,
            Err(ResolveError::UnknownWorld)
        );

        arena
            .service()
            .world()
            .set_isolation(Authority::Admin, Isolation::Unisolated)
            .await
            .unwrap();
        assert_eq!(
            arena.authorize_read(&garden).await,
            Err(ResolveError::UnknownWorld),
            "the owner must be unisolated too"
        );
        assert_eq!(
            garden.authorize_read(&arena).await,
            Err(ResolveError::UnknownWorld),
            "an isolated reader sees nothing"
        );

        garden
            .service()
            .world()
            .set_isolation(Authority::Admin, Isolation::Unisolated)
            .await
            .unwrap();
        assert_eq!(arena.authorize_read(&garden).await, Ok(()));
        assert_eq!(garden.authorize_read(&arena).await, Ok(()));

        arena
            .service()
            .world()
            .set_isolation(Authority::Admin, Isolation::Isolated)
            .await
            .unwrap();
        assert_eq!(
            garden.authorize_read(&arena).await,
            Err(ResolveError::UnknownWorld)
        );
    }

    #[test]
    fn names_are_one_safe_path_segment() {
        for ok in ["lobby", "a", "tic-tac_toe9", &"x".repeat(64)] {
            validate_world_name(ok).unwrap();
        }
        for bad in [
            "",
            ".",
            "..",
            "../evil",
            "a/b",
            "A",
            "sp ace",
            &"x".repeat(65),
        ] {
            assert!(validate_world_name(bad).is_err(), "{bad:?}");
        }
    }

    #[tokio::test]
    async fn only_an_admin_can_create_a_world() {
        let opener = MemoryOpener::new(false);
        let hub = new_hub(&opener, HubLimits::default());
        assert_eq!(
            hub.lease(Some("arena"), None).await.err(),
            Some(ResolveError::UnknownWorld)
        );
        assert_eq!(
            hub.lease(Some("arena"), Some("wrong")).await.err(),
            Some(ResolveError::UnknownWorld),
            "a bad token is no better than none, and says nothing more"
        );
        assert_eq!(opener.opens.load(Ordering::SeqCst), 0);
        let lease = hub.lease(Some("arena"), Some("admin")).await.unwrap();
        assert_eq!(lease.name(), "arena");
        drop(lease);
        // Once it exists, anyone may name it (a capability is still needed).
        hub.lease(Some("arena"), None).await.unwrap();
        assert_eq!(
            hub.lease(Some("../etc"), Some("admin")).await.err(),
            Some(ResolveError::InvalidName)
        );
    }

    #[tokio::test]
    async fn authorize_write_needs_the_target_setting() {
        let opener = MemoryOpener::new(false);
        let hub = new_hub(&opener, HubLimits::default());
        let arena = hub.lease(Some("arena"), Some("admin")).await.unwrap();
        let garden = hub.lease(Some("garden"), Some("admin")).await.unwrap();
        for world in [&arena, &garden] {
            world
                .service()
                .world()
                .set_isolation(Authority::Admin, Isolation::Unisolated)
                .await
                .unwrap();
        }
        assert_eq!(
            garden.authorize_write(&arena).await,
            Err(ResolveError::UnknownWorld),
            "the target's cross-world write is off by default"
        );
        arena
            .service()
            .world()
            .set_cross_world_write(Authority::Admin, true)
            .await
            .unwrap();
        assert_eq!(garden.authorize_write(&arena).await, Ok(()));
        assert_eq!(
            arena.authorize_write(&garden).await,
            Err(ResolveError::UnknownWorld),
            "garden's write setting is still off"
        );

        garden
            .service()
            .world()
            .set_isolation(Authority::Admin, Isolation::Isolated)
            .await
            .unwrap();
        assert_eq!(
            garden.authorize_write(&arena).await,
            Err(ResolveError::UnknownWorld),
            "an isolated writer writes nowhere"
        );
        garden
            .service()
            .world()
            .set_isolation(Authority::Admin, Isolation::Unisolated)
            .await
            .unwrap();
        arena
            .service()
            .world()
            .set_isolation(Authority::Admin, Isolation::Isolated)
            .await
            .unwrap();
        assert_eq!(
            garden.authorize_write(&arena).await,
            Err(ResolveError::UnknownWorld),
            "an isolated target takes no writes"
        );
    }

    #[tokio::test]
    async fn worlds_are_isolated_from_each_other() {
        let opener = MemoryOpener::new(false);
        let hub = new_hub(&opener, HubLimits::default());
        let a = hub.lease(Some("a"), Some("admin")).await.unwrap();
        let b = hub.lease(Some("b"), Some("admin")).await.unwrap();
        let (_, token_a) = a
            .service()
            .world()
            .issue("ann", WorldScopes::GUEST)
            .await
            .unwrap();
        assert!(
            a.service()
                .world()
                .participant_id(token_a.clone())
                .await
                .is_ok()
        );
        assert!(
            b.service()
                .world()
                .participant_id(token_a.clone())
                .await
                .is_err(),
            "a capability for world a means nothing in world b"
        );
        a.service()
            .world()
            .chat(token_a, "only in a")
            .await
            .unwrap();
        let (_, token_b) = b
            .service()
            .world()
            .issue("bea", WorldScopes::GUEST)
            .await
            .unwrap();
        assert_eq!(
            b.service().world().snapshot(token_b).await.unwrap().events,
            [] as [crate::world::WorldEvent; 0]
        );
    }

    #[tokio::test]
    async fn concurrent_first_sessions_share_one_open() {
        let opener = MemoryOpener::new(false);
        let hub = new_hub(&opener, HubLimits::default());
        let mut tasks = tokio::task::JoinSet::new();
        for _ in 0..16 {
            let hub = hub.clone();
            tasks.spawn(async move { hub.lease(Some("crowd"), Some("admin")).await.map(|_| ()) });
        }
        while let Some(result) = tasks.join_next().await {
            result.unwrap().unwrap();
        }
        assert_eq!(opener.opens.load(Ordering::SeqCst), 1, "single-flight open");
        assert_eq!(hub.open_count(), 1);
    }

    #[tokio::test]
    async fn the_session_ceiling_refuses_then_recovers() {
        let opener = MemoryOpener::new(false);
        let hub = new_hub(
            &opener,
            HubLimits {
                max_sessions: 2,
                ..HubLimits::default()
            },
        );
        let first = hub.lease(Some("a"), Some("admin")).await.unwrap();
        let _second = hub.lease(Some("a"), Some("admin")).await.unwrap();
        assert_eq!(
            hub.lease(Some("a"), Some("admin")).await.err(),
            Some(ResolveError::Busy)
        );
        drop(first);
        hub.lease(Some("a"), Some("admin")).await.unwrap();
    }

    #[tokio::test]
    async fn open_world_ceiling_refuses_when_nothing_is_evictable() {
        let opener = MemoryOpener::new(false);
        let hub = new_hub(
            &opener,
            HubLimits {
                max_open_worlds: 2,
                ..HubLimits::default()
            },
        );
        let _a = hub.lease(Some("a"), Some("admin")).await.unwrap();
        let _b = hub.lease(Some("b"), Some("admin")).await.unwrap();
        assert_eq!(
            hub.lease(Some("c"), Some("admin")).await.err(),
            Some(ResolveError::TooManyWorlds),
            "ephemeral worlds can never be evicted"
        );
        // Existing worlds are still reachable.
        hub.lease(Some("a"), None).await.unwrap();
    }

    #[tokio::test]
    async fn idle_durable_worlds_make_room_for_new_ones() {
        let opener = MemoryOpener::new(true);
        let hub = new_hub(
            &opener,
            HubLimits {
                max_open_worlds: 2,
                ..HubLimits::default()
            },
        );
        drop(hub.lease(Some("a"), Some("admin")).await.unwrap());
        let _b = hub.lease(Some("b"), Some("admin")).await.unwrap();
        // "a" is idle, "b" is leased: "c" evicts "a".
        let _c = hub.lease(Some("c"), Some("admin")).await.unwrap();
        assert_eq!(hub.open_count(), 2);
        let listed: Vec<_> = hub.list().into_iter().map(|w| (w.name, w.open)).collect();
        assert_eq!(
            listed,
            vec![
                ("a".to_owned(), false),
                ("b".to_owned(), true),
                ("c".to_owned(), true)
            ]
        );
        // The opener heard that "a" closed (#10693: a host records it asleep).
        assert_eq!(*opener.closed.lock().unwrap(), vec!["a".to_owned()]);
        // "a" still exists and reopens on demand (evicting nothing leased).
        drop(_b);
        hub.lease(Some("a"), None).await.unwrap();
    }

    #[tokio::test]
    async fn evict_idle_closes_only_unleased_durable_worlds() {
        let opener = MemoryOpener::new(true);
        let hub = new_hub(&opener, HubLimits::default());
        drop(hub.lease(Some("idle"), Some("admin")).await.unwrap());
        let busy = hub.lease(Some("busy"), Some("admin")).await.unwrap();
        tokio::time::sleep(Duration::from_millis(30)).await;
        assert_eq!(hub.evict_idle(Duration::from_millis(10)).await, 1);
        assert_eq!(hub.open_count(), 1);
        assert_eq!(*opener.closed.lock().unwrap(), vec!["idle".to_owned()]);
        assert!(
            busy.service().world().shutdown().await.is_ok(),
            "the leased world kept running"
        );

        let ephemeral = MemoryOpener::new(false);
        let hub = new_hub(&ephemeral, HubLimits::default());
        drop(hub.lease(Some("x"), Some("admin")).await.unwrap());
        assert_eq!(
            hub.evict_idle(Duration::ZERO).await,
            0,
            "never evicts ephemeral worlds"
        );
    }

    #[tokio::test]
    async fn an_idle_world_sleeps_after_its_window_and_not_before() {
        // #10694: the last client left; the world stays open until the
        // whole window has passed, then closes.
        let opener = MemoryOpener::new(true);
        let hub = new_hub(&opener, HubLimits::default());
        drop(hub.lease(Some("quiet"), Some("admin")).await.unwrap());
        assert_eq!(hub.evict_idle(Duration::from_secs(3600)).await, 0);
        assert_eq!(hub.open_count(), 1);
        assert!(opener.closed.lock().unwrap().is_empty());
        tokio::time::sleep(Duration::from_millis(30)).await;
        assert_eq!(hub.evict_idle(Duration::from_millis(10)).await, 1);
        assert_eq!(hub.open_count(), 0);
        assert_eq!(*opener.closed.lock().unwrap(), vec!["quiet".to_owned()]);
    }

    #[tokio::test]
    async fn pinned_worlds_are_never_closed_for_idleness_or_to_make_room() {
        let opener = MemoryOpener::new(true);
        opener.pinned.lock().unwrap().push("kept".to_owned());
        let hub = new_hub(
            &opener,
            HubLimits {
                max_open_worlds: 2,
                ..HubLimits::default()
            },
        );
        drop(hub.lease(Some("kept"), Some("admin")).await.unwrap());
        drop(hub.lease(Some("loose"), Some("admin")).await.unwrap());
        tokio::time::sleep(Duration::from_millis(30)).await;

        // "kept" is the longest idle, but "loose" makes room for "new".
        let new = hub.lease(Some("new"), Some("admin")).await.unwrap();
        assert_eq!(*opener.closed.lock().unwrap(), vec!["loose".to_owned()]);
        // With "new" leased and "kept" pinned there is no room left.
        assert_eq!(
            hub.lease(Some("more"), Some("admin")).await.err(),
            Some(ResolveError::TooManyWorlds)
        );
        drop(new);

        tokio::time::sleep(Duration::from_millis(30)).await;
        assert_eq!(hub.evict_idle(Duration::from_millis(10)).await, 1);
        assert_eq!(
            *opener.closed.lock().unwrap(),
            vec!["loose".to_owned(), "new".to_owned()]
        );
        let open: Vec<_> = hub
            .list()
            .into_iter()
            .filter(|w| w.open)
            .map(|w| w.name)
            .collect();
        assert_eq!(open, vec!["kept".to_owned()]);
    }

    #[tokio::test]
    async fn a_single_world_hub_serves_only_that_world() {
        let service = WorldService::new(
            WorldHandle::spawn(WorldCore::new("lobby", WorldLimits::default()).unwrap()),
            Some("admin".to_owned()),
        );
        let hub = WorldHub::single(service);
        hub.lease(None, None).await.unwrap();
        hub.lease(Some("lobby"), None).await.unwrap();
        assert_eq!(
            hub.lease(Some("other"), Some("admin")).await.err(),
            Some(ResolveError::UnknownWorld),
            "a single-world hub cannot create worlds"
        );
        assert!(hub.admin_ok("admin") && !hub.admin_ok("nope"));
    }

    #[tokio::test]
    async fn create_reports_whether_the_world_is_new() {
        let opener = MemoryOpener::new(false);
        let hub = new_hub(&opener, HubLimits::default());
        assert!(hub.create("fresh").await.unwrap());
        assert!(!hub.create("fresh").await.unwrap());
        assert_eq!(
            hub.create("../x").await.err(),
            Some(ResolveError::InvalidName)
        );
    }

    /// Oracle (#1067 F12.10 world-count slice): a hub with a
    /// per-account world limit refuses a new world for the account
    /// already at its limit — with the existing `TooManyWorlds`
    /// refusal, so every bridge path handles it like the global
    /// ceiling — while another account may still create, and
    /// reopening a world the account already holds never refuses.
    #[tokio::test]
    async fn a_per_account_world_limit_refuses_only_the_full_account() {
        let opener = MemoryOpener::new(false);
        let hub = new_hub(
            &opener,
            HubLimits {
                max_worlds_per_account: 1,
                ..HubLimits::default()
            },
        );
        assert!(hub.create_as("w1", Some("acct-a")).await.unwrap());
        assert_eq!(
            hub.create_as("w2", Some("acct-a")).await.err(),
            Some(ResolveError::TooManyWorlds)
        );
        // Another account is unaffected.
        assert!(hub.create_as("w2", Some("acct-b")).await.unwrap());
        // Reopening an already-held world is idempotent, not a new hold.
        assert!(!hub.create_as("w1", Some("acct-a")).await.unwrap());
        // An admin lease that would create a new world for the full
        // account is refused the same way; a lease of an existing
        // world is not.
        assert_eq!(
            hub.lease_as(Some("w3"), Some("admin"), Some("acct-a"))
                .await
                .err(),
            Some(ResolveError::TooManyWorlds)
        );
        hub.lease_as(Some("w1"), None, Some("acct-a"))
            .await
            .unwrap();
    }

    /// Oracle (#1067 F12.10 storage-plumbing slice): the hub owns a
    /// per-account storage ledger behind its configured byte limit.
    /// Charges accumulate per account, a charge past the limit is
    /// refused whole (nothing charged), the other account is
    /// unaffected, releases saturate, and a hub with no bound admits
    /// everything — including a charge larger than any real quota.
    #[test]
    fn storage_quota_plumbing_charges_per_account_with_whole_refusals() {
        let opener = MemoryOpener::new(false);
        let hub = new_hub(
            &opener,
            HubLimits {
                max_storage_bytes_per_account: 100,
                ..HubLimits::default()
            },
        );
        assert_eq!(hub.storage_limit_per_account(), 100);
        hub.try_charge_storage_as("acct-a", 60).unwrap();
        assert_eq!(hub.storage_charged_by("acct-a"), 60);
        let refusal = hub.try_charge_storage_as("acct-a", 41).unwrap_err();
        assert_eq!(refusal.charged_bytes, 60);
        assert_eq!(refusal.requested_bytes, 41);
        assert_eq!(
            hub.storage_charged_by("acct-a"),
            60,
            "a refused charge must be atomic"
        );
        // Another account is unaffected by the first account's charges.
        hub.try_charge_storage_as("acct-b", 100).unwrap();
        assert_eq!(hub.storage_charged_by("acct-b"), 100);
        // Releases saturate and drop empty accounts.
        hub.release_storage_as("acct-a", 60);
        assert_eq!(hub.storage_charged_by("acct-a"), 0);
        hub.try_charge_storage_as("acct-a", 100).unwrap();
        hub.release_storage_as("acct-a", 999);
        assert_eq!(hub.storage_charged_by("acct-a"), 0);

        // A hub with no bound admits everything.
        let open = new_hub(&opener, HubLimits::default());
        assert_eq!(open.storage_limit_per_account(), 0);
        open.try_charge_storage_as("acct-a", u64::MAX).unwrap();
        assert_eq!(open.storage_charged_by("acct-a"), u64::MAX);
    }

    /// A test opener with fixed stored-byte sizes per world (#1067
    /// F12.10 storage-measurement slice): opens behave exactly like
    /// [`MemoryOpener`], but `stored_bytes` reports the seeded sizes
    /// and names in `fail_open` fail the open — so the hub charges
    /// measured bytes without touching the filesystem.
    struct SizedOpener {
        inner: Arc<MemoryOpener>,
        sizes: std::collections::HashMap<String, u64>,
        fail_open: Vec<String>,
    }

    impl SizedOpener {
        fn sized(sizes: &[(&str, u64)], fail_open: &[&str]) -> Arc<Self> {
            Arc::new(Self {
                inner: MemoryOpener::new(true),
                sizes: sizes
                    .iter()
                    .map(|(name, bytes)| ((*name).to_owned(), *bytes))
                    .collect(),
                fail_open: fail_open.iter().map(|name| (*name).to_owned()).collect(),
            })
        }
    }

    impl WorldOpener for SizedOpener {
        fn open<'a>(&'a self, name: &'a str, create: bool) -> OpenFuture<'a> {
            Box::pin(async move {
                if self.fail_open.iter().any(|n| n == name) {
                    return Err(anyhow::anyhow!("test opener refuses {name}"));
                }
                self.inner.open(name, create).await
            })
        }

        fn exists(&self, name: &str) -> bool {
            self.inner.exists(name)
        }

        fn list(&self) -> Vec<String> {
            self.inner.list()
        }

        fn durable(&self) -> bool {
            self.inner.durable()
        }

        fn stored_bytes(&self, name: &str) -> Option<u64> {
            self.sizes.get(name).copied()
        }
    }

    /// Oracle (#1067 F12.10 storage-measurement slice): when a world
    /// is newly attributed to an account at the hub's open/create
    /// boundary, the hub charges the opener's measured bytes to that
    /// account's storage ledger. A charge that would cross the limit
    /// refuses the whole open with `StorageQuota` — no slot, no hold,
    /// no charge; a failed open rolls the charge back with the hold;
    /// other accounts are unaffected; an unconfigured hub admits all.
    #[tokio::test]
    async fn storage_quota_charges_measured_bytes_on_write_path() {
        let opener: Arc<dyn WorldOpener> = SizedOpener::sized(
            &[("w60", 60), ("w50", 50), ("wbig", 200), ("wfail", 30)],
            &["wfail"],
        );
        let hub = WorldHub::new(
            opener,
            Some("admin".to_owned()),
            "lobby",
            HubLimits {
                max_storage_bytes_per_account: 100,
                ..HubLimits::default()
            },
        );

        // First attribution charges the measured bytes.
        hub.lease_as(Some("w60"), Some("admin"), Some("acct-a"))
            .await
            .unwrap();
        assert_eq!(hub.storage_charged_by("acct-a"), 60);

        // Reopening an already-held world charges nothing more.
        hub.lease_as(Some("w60"), None, Some("acct-a"))
            .await
            .unwrap();
        assert_eq!(hub.storage_charged_by("acct-a"), 60);

        // Past the limit the whole open is refused: the error is the
        // storage variant with its explicit message, and the account
        // is exactly as it was — nothing charged, held, or slotted.
        let refused = hub
            .lease_as(Some("w50"), Some("admin"), Some("acct-a"))
            .await
            .unwrap_err();
        assert_eq!(refused, ResolveError::StorageQuota);
        assert_eq!(
            refused.message(),
            "account is at its storage quota; try again after freeing storage"
        );
        assert_eq!(hub.storage_charged_by("acct-a"), 60);

        // A failed open rolls the 30-byte charge back with the hold.
        let failed = hub
            .lease_as(Some("wfail"), Some("admin"), Some("acct-a"))
            .await
            .unwrap_err();
        assert_eq!(failed, ResolveError::Unavailable);
        assert_eq!(hub.storage_charged_by("acct-a"), 60);

        // Other accounts are unaffected; a charge larger than the
        // limit is refused even from zero.
        hub.lease_as(Some("w50"), Some("admin"), Some("acct-b"))
            .await
            .unwrap();
        assert_eq!(hub.storage_charged_by("acct-b"), 50);
        let refused = hub
            .lease_as(Some("wbig"), Some("admin"), Some("acct-c"))
            .await
            .unwrap_err();
        assert_eq!(refused, ResolveError::StorageQuota);
        assert_eq!(hub.storage_charged_by("acct-c"), 0);

        // An unconfigured hub admits everything.
        let opener: Arc<dyn WorldOpener> = SizedOpener::sized(&[("wbig", 200)], &[]);
        let open = WorldHub::new(
            opener,
            Some("admin".to_owned()),
            "lobby",
            HubLimits::default(),
        );
        open.lease_as(Some("wbig"), Some("admin"), Some("acct-a"))
            .await
            .unwrap();
        assert_eq!(open.storage_charged_by("acct-a"), 200);
    }

    #[test]
    fn directory_json_shape_names_loaded_not_open() {
        let worlds = vec![
            WorldInfo {
                name: "lobby".to_owned(),
                open: true,
                presence: 2,
            },
            WorldInfo {
                name: "attic".to_owned(),
                open: false,
                presence: 0,
            },
        ];
        let value = directory_json(&worlds, "lobby");
        assert_eq!(value["default"], serde_json::json!("lobby"));
        let list = value["worlds"].as_array().expect("worlds is a list");
        assert_eq!(list.len(), 2);
        assert_eq!(list[0]["name"], serde_json::json!("lobby"));
        assert_eq!(list[0]["loaded"], serde_json::json!(true));
        assert_eq!(list[0]["default"], serde_json::json!(true));
        assert_eq!(list[0]["presence"], serde_json::json!(2));
        assert_eq!(list[1]["presence"], serde_json::json!(0));
        assert_eq!(list[1]["name"], serde_json::json!("attic"));
        assert_eq!(list[1]["loaded"], serde_json::json!(false));
        assert_eq!(list[1]["default"], serde_json::json!(false));
        // The honest shape: no entry may claim an "open" field.
        for entry in list {
            assert!(entry.get("open").is_none(), "entry must not carry `open`");
            assert!(entry["name"].is_string());
            assert!(entry["loaded"].is_boolean());
            assert!(entry["default"].is_boolean());
            assert!(entry["presence"].is_u64());
        }
        // An empty directory is a default with no worlds.
        let value = directory_json(&[], "lobby");
        assert_eq!(value["worlds"], serde_json::json!([]));
    }

    /// An opener whose open never completes, so the lease future can only
    /// end by cancellation.
    struct PendingOpener;

    impl WorldOpener for PendingOpener {
        fn open<'a>(&'a self, _name: &'a str, _create: bool) -> OpenFuture<'a> {
            Box::pin(std::future::pending())
        }

        fn exists(&self, _name: &str) -> bool {
            true
        }

        fn list(&self) -> Vec<String> {
            Vec::new()
        }

        fn durable(&self) -> bool {
            false
        }
    }

    #[tokio::test]
    async fn cancelled_lease_releases_its_slot() {
        let opener: Arc<dyn WorldOpener> = Arc::new(PendingOpener);
        let hub = WorldHub::new(
            opener,
            Some("admin".to_owned()),
            "lobby",
            HubLimits::default(),
        );
        let lease = hub.lease(Some("arena"), Some("admin"));
        assert!(
            tokio::time::timeout(Duration::from_millis(50), lease)
                .await
                .is_err(),
            "the pending open should be cut off by the test deadline"
        );
        // The cancelled lease must not leak: its slot is gone, so the world
        // is neither stuck open nor un-evictable.
        assert_eq!(hub.open_count(), 0);
    }
}

/// [`ScheduleDelivery`] through a [`WorldHub`]: lease the target world
/// and ask its actor to accept the fire. Any failure — unknown world,
/// busy hub, closed actor, refusal — is `false`, which leaves the
/// source occurrence pending for a later retry.
struct HubScheduleDelivery {
    hub: WorldHub,
}

/// [`PortalDelivery`] through a [`WorldHub`]: read the peer's grant
/// book and deliver checked messages by leasing the target world.
/// Any failure to lease is `None` / `Unavailable`: for a book it
/// cannot read the sending handle answers `Unavailable` (a
/// transport failure - no book was read, so no policy refusal is
/// recorded), and a delivery that never arrives is likewise a
/// transport error.
struct HubPortalDelivery {
    hub: WorldHub,
}

impl PortalDelivery for HubPortalDelivery {
    fn peer_portal_grants<'a>(
        &'a self,
        world: &'a str,
    ) -> PortalDeliveryFuture<'a, Option<PortalGrants>> {
        Box::pin(async move {
            let lease = self.hub.lease(Some(world), None).await.ok()?;
            lease.service().world().portal_grants().await.ok()
        })
    }

    fn deliver_portal<'a>(
        &'a self,
        source: &'a str,
        target: &'a str,
        message: &'a str,
    ) -> PortalDeliveryFuture<'a, Result<(), PortalSendError>> {
        Box::pin(async move {
            let lease = self
                .hub
                .lease(Some(target), None)
                .await
                .map_err(|error| PortalSendError::Unavailable(format!("{error:?}")))?;
            lease
                .service()
                .world()
                .deliver_portal_message(source.to_owned(), message.to_owned())
                .await
        })
    }
}

impl ScheduleDelivery for HubScheduleDelivery {
    fn deliver_schedule<'a>(
        &'a self,
        source: &'a str,
        target: &'a str,
        id: &'a str,
        at_ms: u64,
        late: bool,
    ) -> ScheduleDeliveryFuture<'a> {
        Box::pin(async move {
            let Ok(lease) = self.hub.lease(Some(target), None).await else {
                return false;
            };
            lease
                .service()
                .world()
                .deliver_schedule(source.to_owned(), id.to_owned(), at_ms, late)
                .await
                .unwrap_or(false)
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod proptests {
    use super::*;
    use proptest::prelude::*;

    fn valid_world_name_strategy() -> impl Strategy<Value = String> {
        "[a-z0-9_-]{1,64}"
    }

    fn isolation_strategy() -> impl Strategy<Value = Isolation> {
        prop_oneof![Just(Isolation::Isolated), Just(Isolation::Unisolated)]
    }

    proptest! {
        #[test]
        fn prop_validate_world_name_accepts_valid_and_rejects_oversized_or_bad_chars(
            name in valid_world_name_strategy(),
            extra in 1usize..=32,
            bad_char in prop_oneof![
                Just('/'),
                Just('.'),
                Just(' '),
                Just('A'),
                Just('Z'),
                Just('\\'),
                Just(':'),
            ],
        ) {
            prop_assert!(validate_world_name(&name).is_ok());

            let oversized = "a".repeat(MAX_WORLD_NAME_BYTES + extra);
            prop_assert!(validate_world_name(&oversized).is_err());
            prop_assert!(validate_world_name("").is_err());
            prop_assert!(validate_world_name(".").is_err());
            prop_assert!(validate_world_name("..").is_err());

            let bad = format!("a{bad_char}b");
            prop_assert!(validate_world_name(&bad).is_err());
        }

        #[test]
        fn prop_caller_partition_matches_is_exact_when_partitioned(
            partition in prop::option::of("[a-z0-9-]{1,16}"),
            caller in prop::option::of("[a-z0-9-]{1,16}"),
        ) {
            let admitted = caller_partition_matches(partition.as_deref(), caller.as_deref());
            match partition.as_deref() {
                None => prop_assert!(admitted),
                Some(p) => prop_assert_eq!(admitted, caller.as_deref() == Some(p)),
            }
        }

        #[test]
        fn prop_cross_world_allowed_write_implies_read_and_requires_unisolated(
            reader in isolation_strategy(),
            owner in isolation_strategy(),
            owner_write in any::<bool>(),
        ) {
            let can_read = cross_world_allowed(CrossAccess::Read, reader, owner, owner_write);
            let can_write = cross_world_allowed(CrossAccess::Write, reader, owner, owner_write);
            let both_unisolated =
                matches!((reader, owner), (Isolation::Unisolated, Isolation::Unisolated));

            prop_assert_eq!(can_read, both_unisolated);
            prop_assert_eq!(can_write, both_unisolated && owner_write);
            if can_write {
                prop_assert!(can_read);
            }
        }

        #[test]
        fn prop_directory_json_preserves_counts_flags_and_default_marker(
            entries in prop::collection::vec(
                (valid_world_name_strategy(), any::<bool>(), 0usize..1000),
                0..=16,
            ),
            default_name in valid_world_name_strategy(),
        ) {
            let infos: Vec<WorldInfo> = entries
                .iter()
                .map(|(name, open, presence)| WorldInfo {
                    name: name.clone(),
                    open: *open,
                    presence: *presence,
                })
                .collect();
            let json = directory_json(&infos, &default_name);
            prop_assert_eq!(json["default"].as_str(), Some(default_name.as_str()));
            let arr = json["worlds"].as_array().unwrap();
            prop_assert_eq!(arr.len(), infos.len());
            for (item, info) in arr.iter().zip(infos.iter()) {
                prop_assert_eq!(item["name"].as_str(), Some(info.name.as_str()));
                prop_assert_eq!(item["loaded"].as_bool(), Some(info.open));
                prop_assert_eq!(item["default"].as_bool(), Some(info.name == default_name));
                prop_assert_eq!(item["presence"].as_u64(), Some(info.presence as u64));
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod graph_services_production_path_tests {
    use std::collections::{BTreeMap, BTreeSet};

    use super::*;
    use crate::world::{
        WorldCore, WorldEvent, WorldEventKind, WorldHandle, WorldLimits, WorldProgram, WorldScopes,
    };
    use crate::world_native::graph_services::{ActivityEntry, CachedHintEntry};
    use id_store::app_graph_sync::{
        FlagshipApp, ReplicaSnapshot, app_graph_id, apply_reconciled_to_index_and_bridge,
        parse_app_graph_records, reconcile_app_snapshots,
    };
    use id_store::graph_live_sub::GraphLiveSubBridge;
    use serde_json::{Value, json};

    struct GraphWantsProgram {
        triggered: bool,
        answered: BTreeSet<String>,
        results: Arc<StdMutex<BTreeMap<String, Value>>>,
    }

    impl GraphWantsProgram {
        fn new(results: Arc<StdMutex<BTreeMap<String, Value>>>) -> Self {
            Self {
                triggered: false,
                answered: BTreeSet::new(),
                results,
            }
        }
    }

    impl WorldProgram for GraphWantsProgram {
        fn update(&mut self, event: &WorldEvent) -> Result<()> {
            match &event.kind {
                WorldEventKind::Input { .. } => {
                    self.triggered = true;
                }
                WorldEventKind::System { event: text } => {
                    if let Ok(value) = serde_json::from_str::<Value>(text)
                        && let Some(id) = value.get("id").and_then(Value::as_str)
                    {
                        self.answered.insert(id.to_owned());
                        self.results
                            .lock()
                            .unwrap()
                            .insert(id.to_owned(), value);
                    }
                }
                _ => {}
            }
            Ok(())
        }

        fn wants(&mut self) -> Result<Option<String>> {
            if !self.triggered {
                return Ok(None);
            }
            let all = [
                json!({"id": "req-query", "cap": "graph.query", "args": {"app": "issue-board", "limit": 10}}),
                json!({"id": "req-hints", "cap": "hints.suggest", "args": {"prefix": "hub", "limit": 10}}),
                json!({"id": "req-activity", "cap": "activity.recent", "args": {"limit": 10}}),
                json!({"id": "req-atlas", "cap": "search.atlas", "args": {"query": "hub", "limit": 10}}),
            ];
            let pending: Vec<&Value> = all
                .iter()
                .filter(|req| {
                    !req["id"]
                        .as_str()
                        .is_some_and(|id| self.answered.contains(id))
                })
                .collect();
            if pending.is_empty() {
                return Ok(None);
            }
            Ok(Some(json!({"v": 1, "requests": pending}).to_string()))
        }

        fn snapshot(&mut self) -> Result<Option<String>> {
            Ok(Some("{}".to_owned()))
        }
    }

    fn seeded_world_dir_services(
        dir: &std::path::Path,
        ns: &str,
    ) -> Arc<OwnedGraphHostServices> {
        let mut services =
            OwnedGraphHostServices::for_world_dir(dir, ns).expect("for_world_dir");
        let issue_gid = app_graph_id(FlagshipApp::Issues, ns);
        let foreign_gid = app_graph_id(FlagshipApp::Issues, "foreign-world");
        let mut bridge = GraphLiveSubBridge::new(id_core::graph::live_sub::HostConfig {
            store_epoch: 1,
            retention: 64,
            ring_cap: 16,
        });
        for (idx, (gid, raw)) in [
            (
                issue_gid,
                "id.issue-board/v1:issue:ID-77\ttitle\t\"Hub Live Graph Issue\"\n",
            ),
            (
                foreign_gid,
                "id.issue-board/v1:issue:ID-99\ttitle\t\"Hub Foreign Secret\"\n",
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let triples = parse_app_graph_records(FlagshipApp::Issues, raw).expect("triples");
            let reconciled = reconcile_app_snapshots(
                FlagshipApp::Issues,
                &ReplicaSnapshot {
                    replica_id: "r1".to_owned(),
                    logical_clock: 1,
                    triples,
                },
                &ReplicaSnapshot {
                    replica_id: "r1".to_owned(),
                    logical_clock: 1,
                    triples: vec![],
                },
            );
            apply_reconciled_to_index_and_bridge(
                &services.index,
                &mut bridge,
                [idx as u8 + 1; 32],
                gid,
                1,
                &[],
                &reconciled,
            )
            .expect("apply");
        }
        services.cached.push(CachedHintEntry {
            ref_id: "issue:ID-77".to_owned(),
            label: "Hub Live Graph Issue".to_owned(),
            detail: Some("open".to_owned()),
            accessed_ms: 5_000,
            graph: Some(issue_gid),
        });
        services.activity.push(ActivityEntry {
            ts_ms: 4_500,
            app: "issue-board".to_owned(),
            ref_id: "issue:ID-77".to_owned(),
            device: Some("server".to_owned()),
            summary: "Hub indexed issue".to_owned(),
            graph: Some(issue_gid),
        });
        Arc::new(services)
    }

    fn build_graph_world_service(
        world_name: &str,
        results: Arc<StdMutex<BTreeMap<String, Value>>>,
    ) -> WorldService {
        let caps = [
            "graph.query",
            "hints.suggest",
            "activity.recent",
            "search.atlas",
        ];
        let mut limits = WorldLimits::default();
        for cap in caps {
            limits.server_caps.insert(cap.to_owned());
        }
        let mut core = WorldCore::new(world_name, limits).expect("world core");
        let cap_set: BTreeSet<String> = caps.into_iter().map(str::to_owned).collect();
        core.ledger.set_allowed(cap_set.clone());
        core.ledger.set_granted(cap_set);
        let handle = WorldHandle::spawn_with_program(core, Box::new(GraphWantsProgram::new(results)));
        WorldService::new(handle, None)
    }

    fn assert_all_four_graph_caps_succeeded(results: &StdMutex<BTreeMap<String, Value>>) {
        let map = results.lock().unwrap();
        for id in ["req-query", "req-hints", "req-activity", "req-atlas"] {
            let entry = map
                .get(id)
                .unwrap_or_else(|| panic!("missing capability response for {id}"));
            assert_eq!(
                entry["ok"],
                json!(true),
                "capability response {id} failed (expected ok: true, got {entry})"
            );
        }

        let query_rows = map["req-query"]["value"]["rows"].as_array().expect("rows");
        assert_eq!(query_rows.len(), 1);
        assert_eq!(query_rows[0]["subject"], "id.issue-board/v1:issue:ID-77");

        let hints = map["req-hints"]["value"]["hints"].as_array().expect("hints");
        assert!(
            hints.iter().any(|h| h["ref"] == "issue:ID-77"),
            "expected cached/graph hint for issue:ID-77, got {hints:?}"
        );
        assert!(
            !hints.iter().any(|h| h["ref"] == "issue:ID-99"),
            "foreign namespace issue must never leak into hints"
        );

        let events = map["req-activity"]["value"]["events"]
            .as_array()
            .expect("events");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0]["ref"], "issue:ID-77");

        assert_eq!(map["req-atlas"]["value"]["available"], json!(true));
        let hits = map["req-atlas"]["value"]["hits"].as_array().expect("hits");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0]["ref"], "issue:ID-77");
    }

    struct ProgramOpener {
        results: Arc<StdMutex<BTreeMap<String, Value>>>,
    }

    impl WorldOpener for ProgramOpener {
        fn open<'a>(&'a self, name: &'a str, _create: bool) -> OpenFuture<'a> {
            let results = Arc::clone(&self.results);
            let name = name.to_owned();
            Box::pin(async move { Ok(Some(build_graph_world_service(&name, results))) })
        }

        fn exists(&self, _name: &str) -> bool {
            true
        }

        fn list(&self) -> Vec<String> {
            vec!["opened-world".to_owned()]
        }

        fn durable(&self) -> bool {
            false
        }
    }

    #[tokio::test]
    async fn world_hub_single_and_opened_worlds_execute_live_graph_caps() {
        let dir = tempfile::tempdir().expect("tempdir");

        // Path 1: WorldHub::single(...).with_graph_services(...)
        let single_results = Arc::new(StdMutex::new(BTreeMap::new()));
        let single_services = seeded_world_dir_services(dir.path(), "single-world");
        let single_service = build_graph_world_service("single-world", Arc::clone(&single_results));
        let single_hub =
            WorldHub::single_named("single-world", single_service).with_graph_services(single_services);
        let single_lease = single_hub.lease(None, None).await.expect("lease single");
        let (_, join_cap) = single_lease
            .service()
            .world()
            .issue("alice", WorldScopes::GUEST)
            .await
            .expect("issue single");
        single_lease
            .service()
            .world()
            .input(join_cap, b"run-graph-caps".to_vec())
            .await
            .expect("input single");
        assert!(
            single_lease
                .service()
                .world()
                .program_healthy()
                .await
                .expect("healthy single")
        );
        assert_all_four_graph_caps_succeeded(&single_results);

        // Path 2: WorldHub::new(opener, ...).with_graph_services(...)
        let dir2 = tempfile::tempdir().expect("tempdir2");
        let opened_results = Arc::new(StdMutex::new(BTreeMap::new()));
        let opened_services = seeded_world_dir_services(dir2.path(), "opened-world");
        let opener = Arc::new(ProgramOpener {
            results: Arc::clone(&opened_results),
        });
        let hub = WorldHub::new(opener, None, "opened-world", HubLimits::default())
            .with_graph_services(opened_services);
        let opened_lease = hub.lease(Some("opened-world"), None).await.expect("lease opened");
        let (_, join_cap2) = opened_lease
            .service()
            .world()
            .issue("bob", WorldScopes::GUEST)
            .await
            .expect("issue opened");
        opened_lease
            .service()
            .world()
            .input(join_cap2, b"run-graph-caps".to_vec())
            .await
            .expect("input opened");
        assert!(
            opened_lease
                .service()
                .world()
                .program_healthy()
                .await
                .expect("healthy opened")
        );
        assert_all_four_graph_caps_succeeded(&opened_results);
    }

    #[tokio::test]
    async fn world_hub_concurrent_first_leases_await_graph_services_attachment() {
        let dir = tempfile::tempdir().expect("tempdir");
        let results = Arc::new(StdMutex::new(BTreeMap::new()));
        let services = seeded_world_dir_services(dir.path(), "opened-world");
        let opener = Arc::new(ProgramOpener {
            results: Arc::clone(&results),
        });
        let hub = WorldHub::new(opener, None, "opened-world", HubLimits::default())
            .with_graph_services(services);

        let (lease_a, lease_b) = tokio::join!(
            hub.lease(Some("opened-world"), None),
            hub.lease(Some("opened-world"), None),
        );
        let lease_a = lease_a.expect("lease_a");
        let lease_b = lease_b.expect("lease_b");
        let (_, join_cap) = lease_b
            .service()
            .world()
            .issue("carol", WorldScopes::GUEST)
            .await
            .expect("issue carol");
        lease_b
            .service()
            .world()
            .input(join_cap, b"run-graph-caps".to_vec())
            .await
            .expect("input carol");
        assert_all_four_graph_caps_succeeded(&results);
        drop(lease_a);
        drop(lease_b);
    }
}
