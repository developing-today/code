use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::time::Duration;

use iroh_blobs::api::{Store, TempTag};
use serde::{Deserialize, Serialize};
use tokio::sync::{Mutex, RwLock, Semaphore};

use crate::directory_auth::Signed;
use crate::multi_transport::{CarrierKind, WorldJoinPolicy};
use crate::world::{
    CapabilityBounds, FileScope, Isolation, MetricsSnapshot, SessionId, WorldEvent, WorldHandle,
    WorldMetrics, WorldPolicy, WorldSnapshot,
};
use crate::world_compile::Compiler;
use crate::world_hub::WorldInfo;

/// Largest Wasm world module that may be installed (16 MiB).
///
/// The definition lives in `id-core`'s `world_limits` since the Phase 1
/// crate split (#3447); re-exported here at its historical path.
pub use crate::world_limits::MAX_WORLD_MODULE_BYTES;

/// Largest raw upload chunk; hex + JSON framing remains below [`MAX_FRAME_BYTES`].
pub const MAX_WORLD_MODULE_CHUNK_BYTES: usize = 6 * 1024;

/// Longest accepted capability string, in bytes.
pub(crate) const MAX_CAPABILITY_BYTES: usize = 256;

/// Longest accepted resume token, in bytes. A longer token is not an error:
/// it simply cannot name a retained baseline, so the client gets a full view.
pub(crate) const MAX_RESUME_TOKEN_BYTES: usize = 64;

/// Longest accepted admin secret, in bytes.
pub const MAX_ADMIN_TOKEN_BYTES: usize = 256;
/// Sent with a capability ceiling change: unlike a profile, it takes effect now.
pub(crate) const CAPS_CEILING_NOTICE: &str =
    "ceiling saved; it applies immediately to new uses and active subscriptions";
/// Sent with a presentation policy change: it applies at once, to the
/// next render.
pub(crate) const PRESENTATION_POLICY_SAVED: &str =
    "presentation policy saved; it applies to the next render";
/// Sent with a presentation policy read.
pub(crate) const PRESENTATION_POLICY_CURRENT: &str = "current presentation policy";

/// Simultaneous bounded module uploads accepted by a world service.
pub(crate) const MAX_CONCURRENT_MODULE_UPLOADS: usize = 2;

/// One inbound unit from a transport.
#[derive(Debug)]
pub enum Inbound {
    /// A complete text frame no larger than [`MAX_FRAME_BYTES`].
    Text(String),
    /// A complete binary frame no larger than [`MAX_FRAME_BYTES`], on a
    /// transport that carries bytes. Client frames are text by protocol,
    /// so the driver fails a binary frame safely, exactly like
    /// [`Inbound::Unsupported`]; the variant exists so byte-capable
    /// transports can report the frame instead of discarding it.
    Bytes(Vec<u8>),
    /// A frame larger than [`MAX_FRAME_BYTES`] (its contents are discarded).
    Oversized,
    /// A frame that is not UTF-8 text.
    Unsupported,
    /// The peer is gone or the stream failed; the session must end.
    Closed,
}

/// Moves whole frames for one session.
///
/// `recv` must be cancel-safe: the driver races it against world events and a
/// cancelled call must not lose or split a frame.
pub trait SessionIo: Send {
    /// Next inbound frame.
    fn recv(&mut self) -> impl Future<Output = Inbound> + Send;
    /// Send one text frame. Returns `false` when the peer is gone.
    fn send(&mut self, frame: String) -> impl Future<Output = bool> + Send;
    /// Send shared text without requiring the transport to own the payload.
    /// Existing adapters keep the owned-string path. Override this method
    /// when writes can borrow the text until completion.
    fn send_shared(&mut self, frame: &str) -> impl Future<Output = bool> + Send {
        self.send(frame.to_owned())
    }
    /// Whether this transport can carry binary frames. Only a session
    /// on a byte-capable transport may negotiate binary screen patches
    /// (F12.11 phase 3); on any other transport the negotiation falls
    /// back to the JSON patch path.
    fn supports_bytes(&self) -> bool {
        false
    }
    /// Send one binary frame. Returns `false` when the peer is gone —
    /// and on transports that cannot carry bytes, which never send.
    fn send_bytes(&mut self, frame: Vec<u8>) -> impl Future<Output = bool> + Send {
        let _ = frame;
        std::future::ready(false)
    }
    /// Mark this session authorized after its application-level
    /// capability or admin credential has been validated.
    fn mark_authorized(&mut self) {}

    /// Install a revocation flag for sends belonging to a joined session.
    /// Transports with retrying outbound backpressure re-check it after waits.
    fn set_revocation_flag(&mut self, _revoked: Option<Arc<std::sync::atomic::AtomicBool>>) {}

    /// An authenticated account supplied by the server-side transport.
    /// This is billing context only; it never grants world authority and
    /// must not be derived from a client frame. Capability-only transports
    /// leave it unset.
    fn authenticated_caller_account(&self) -> Option<&str> {
        None
    }

    /// The authenticated caller's home jurisdiction, resolved by the
    /// server-side transport from its authoritative account record. This is
    /// a partition boundary only; it never grants world authority and must
    /// not be derived from a client frame, query parameter, or header.
    /// Capability-only transports leave it unset.
    fn authenticated_caller_jurisdiction(&self) -> Option<&str> {
        None
    }

    /// Identity-free outbound send counters for this connection, when the
    /// session runner provides them.
    fn outbound_metrics(&self) -> Option<std::sync::Arc<crate::world::SessionQueueMetrics>> {
        None
    }
}

/// Tunables for [`run_session_with`].
#[derive(Clone, Debug)]
pub struct SessionConfig {
    /// How long a peer may take to send its first frame.
    pub join_timeout: Duration,
    /// How long a joined session may go with no activity before the
    /// server ends it. The main loop re-arms this deadline on every
    /// iteration, so any inbound frame, world event, or view send
    /// counts as activity; only a session silent for the whole window
    /// is reaped — its presence clears and its hub permit is released.
    /// The default matches the SSH transport's inactivity timeout
    /// (`world_ssh::INACTIVITY_TIMEOUT`, 10 minutes), so both session
    /// transports reap idle peers on the same posture.
    pub idle_timeout: Duration,
    /// The server blob store documents are served from, when the
    /// transport holds one the world service does not (the SSH shell
    /// receives the store directly; D1-040 decision 7). Falls back to
    /// the world service's own blob store when `None`.
    pub documents_store: Option<Store>,
    /// The carrier this session arrives on, when the transport declares
    /// one (#18621). Paired with `join_policy`, it gates `join` frames:
    /// transports that cannot name their carrier (in-memory tests, the
    /// WebSocket front door) leave it `None` and are not gated.
    pub carrier: Option<CarrierKind>,
    /// The world's declared minimum-carrier join policy (#18621). When
    /// both this and `carrier` are set, a `join` below the minimum tier
    /// is refused with the policy's named reason, or admitted read-only
    /// when the policy allows read-only joins below the minimum.
    pub join_policy: Option<WorldJoinPolicy>,
}

impl Default for SessionConfig {
    fn default() -> Self {
        Self {
            join_timeout: Duration::from_secs(10),
            idle_timeout: Duration::from_mins(10),
            documents_store: None,
            carrier: None,
            join_policy: None,
        }
    }
}

/// A producer environment for pointer input (#1831 slice S2). Every
/// input rule in the model is stated per environment; there is no
/// environment-free event.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum InputEnvironment {
    Native,
    Web,
    Tui,
    Android,
}

/// A journaled pointer activation event (#1831 slice S2). The common
/// core is `press` / `release` / `cancel` / `drag_move` (the wire form
/// of a drag) / `scroll`, plus `long_press` where the producer has a
/// timing source; `secondary_press` is a per-environment extra.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PointerEvent {
    Press,
    Release,
    Cancel,
    DragMove,
    Scroll,
    LongPress,
    SecondaryPress,
}

/// An ephemeral pointer hover event (#1831 slice S2).
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum HoverEvent {
    HoverEnter,
    HoverLeave,
    HoverMove,
}

/// Which pointer button a frame concerns (#1831 slice S2).
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PointerButton {
    Primary,
    Secondary,
}

/// Why the host refused a pointer event (#1831 slice S2, the design's
/// refusal table). A refused event is answered explicitly with one of
/// these reasons — never silently dropped.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum InputRefusalReason {
    NoTimingSource,
    HoverUnsupported,
    ContextMenuNotClaimed,
    ReservedByBrowser,
    NoSecondaryButton,
    NotReportedByTerminal,
    ButtonIdentityUnavailable,
    NoTrackingMode,
    GestureNotInSubset,
    MultiTouchDeferred,
    NotDeclaredByApp,
    UnknownOrUnsupportedEvent,
}

/// One screen rectangle in cells, origin at the top-left — the region a
/// `screen_subscribe` frame names (contract revision 11, #6300 section
/// 4.2). Bounds are the transport's: the same 500x200 ceiling `resize`
/// accepts; the host clamps views to the presentation maximum itself.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) struct ScreenRegion {
    /// Leftmost column, zero-based.
    pub(crate) x: u16,
    /// Topmost row, zero-based.
    pub(crate) y: u16,
    /// Width in cells, at least 1.
    pub(crate) width: u16,
    /// Height in rows, at least 1.
    pub(crate) height: u16,
}

/// The semantic change kinds a `screen_subscribe` may name and a
/// `semantic_diff` may carry for world events (contract revision 11).
/// Region diffs use `region_changed` and are scoped by the subscription's
/// region instead, so that kind is not subscribable.
pub(crate) const SEMANTIC_EVENT_CLASSES: &[&str] = &[
    "chat_posted",
    "input_applied",
    "object_changed",
    "system_event",
    "program_changed",
];

/// Pre-flight agreement confirmation fields carried on `ClientFrame::Join`.
#[derive(Debug, Default)]
pub(crate) struct JoinPreflight {
    pub(crate) expected_agreement_digest: Option<String>,
    pub(crate) preflight_surface: Option<String>,
}

// Install frames are only produced/consumed with the `sandbox` feature.
#[cfg_attr(not(feature = "sandbox-exec"), allow(dead_code))]
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum ClientFrame {
    Join {
        capability: String,
        /// The module identity verified by the client before opening this
        /// session. Required whenever the world currently has an active
        /// module; the actor compares it at the snapshot/admission point.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_module_hash: Option<String>,
        /// SHA-256 identity of the exact signed release manifest. This binds
        /// the capability declaration and publisher to the same preflight.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_release_identity: Option<String>,
        /// Expected BLAKE3 `agreement_hash` synthesized during pre-flight
        /// (`IDEA-0536` / `IDEA-0579`). Checked fail-closed before snapshot or
        /// suffix replay when present.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_agreement_digest: Option<String>,
        /// Surface identifier used when synthesizing `expected_agreement_digest`
        /// (e.g. `cli_terminal`, `web_wasm`, `world_session`, `roc-world`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        preflight_surface: Option<String>,
        after: Option<u64>,
        /// Opt in to revisioned JSON screen patches. Omitted by v1 clients.
        #[serde(default)]
        screen_patches: bool,
        /// Opt in to negotiated binary screen patches (F12.11 phase 3,
        /// contract revision 12): when `screen_patches` is also set and
        /// the transport carries bytes, patch frames arrive as versioned
        /// MessagePack binary frames instead of JSON `view` frames.
        /// Anywhere else — no patch opt-in, a text-only transport — the
        /// session keeps the JSON patch path unchanged. Omitted by
        /// clients that predate the revision.
        #[serde(default)]
        screen_msgpack: bool,
        /// Opt in to compressed binary screen patches (F12.11 phase 4,
        /// contract revision 16): when `screen_msgpack` is also set,
        /// patch frames arrive as compressed version-2 MessagePack
        /// frames whenever compression makes the complete frame
        /// smaller, and as version-1 frames otherwise. Omitted by
        /// clients that predate the revision.
        #[serde(default)]
        screen_compress: bool,
        /// Resume token from this client's last applied view. A cursor, not a
        /// credential: the join capability above still authorizes the session,
        /// and an unknown, stale or foreign token simply gets a full view.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        resume_token: Option<String>,
        /// Opt in to the agent profile (contract revision 11, #6300
        /// section 4.2): the capability flag advertising that this shell
        /// consumes semantic diffs and may send `screen_subscribe`.
        /// Omitted by human shells; a host without the revision ignores
        /// it and serves full views at reduced fidelity, same authority.
        #[serde(default)]
        agent_profile: bool,
        /// Input affordances of this presenter. This is descriptive session
        /// metadata, not an authority grant; omitted by older clients.
        #[serde(default)]
        device_input: Option<serde_json::Value>,
    },
    /// Store a bounded content-addressed blob in the joined world. The
    /// session's join capability authorizes the existing `blob.put` effect;
    /// the host recomputes `hash` before writing the journal.
    BlobPut {
        hash: String,
        data_base64: String,
    },
    Info {
        capability: String,
    },
    /// Read-only pre-connect capability pre-flight query (`IDEA-0579`):
    /// returns the canonical `WorldPreflightManifest` without writing to the
    /// journal or closing the stream so the client may immediately `join`.
    PreflightQuery {
        capability: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        surface: Option<String>,
    },
    /// Read the world's host metrics (F11.7): the same snapshot
    /// `id world stats` prints under `metrics`.
    Metrics {
        capability: String,
    },
    /// Page through the world's structured records.
    Records {
        capability: String,
        /// Only keys starting with this prefix.
        prefix: Option<String>,
        /// Continue after this key (exclusive).
        after: Option<String>,
    },
    /// Read a bounded explicit selection with per-ID authorization outcomes.
    /// Values come back only for IDs the request-scoped check granted; denial
    /// and budget outcomes carry no value or metadata.
    SelectedRecords {
        capability: String,
        #[serde(rename = "requestId")]
        request_id: u64,
        /// Requested record IDs, unique and in the caller's priority order.
        ids: Vec<String>,
        /// Largest number of granted values the caller wants back.
        #[serde(rename = "maxObjects")]
        max_objects: usize,
        /// Largest encoded byte total the caller wants back.
        #[serde(rename = "maxBytes")]
        max_bytes: usize,
    },
    /// Ask for a read-only doc ticket to replicate the records peer-to-peer.
    RecordsTicket {
        capability: String,
    },
    /// Page the server blob store's public document names (D1-040).
    Documents {
        capability: String,
        /// Only names starting with this prefix.
        prefix: Option<String>,
        /// Continue after this name (exclusive).
        after: Option<String>,
    },
    /// Read one public document from the server blob store (D1-040).
    Document {
        capability: String,
        name: String,
    },
    DownloadModule {
        capability: String,
        module_hash: String,
    },
    /// Admin: download a stored module by hash, whether or not it is the
    /// active module. The participant download above serves only the active
    /// module; an admin reconciling a world to a manifest (#807) needs a
    /// module the host already holds - installed earlier and still in its
    /// blob store - by its hash, to install it under the manifest's seed.
    DownloadModuleAdmin {
        admin_token: String,
        module_hash: String,
    },
    /// Admin-only, one-shot, read-only update discovery for the active bundle.
    /// Offered records are verified and filtered to newer releases of its line;
    /// no payload fetch, policy change or install is performed.
    DiscoverUpdates {
        admin_token: Option<String>,
        offered: Vec<crate::program_bundle::BundleRecord>,
    },
    /// Admin-only, one-shot signed program bundle update for the active bundle
    /// (#8546). Auth precedes world lookup; never creates a world.
    ApplyUpdate {
        #[serde(default)]
        admin_token: Option<String>,
        bundle_hex: String,
        #[serde(default)]
        seed: Option<u64>,
        #[serde(default)]
        approved: bool,
    },
    /// Admin: export the bounded ordered history, including host events.
    EventHistoryAdmin {
        admin_token: String,
    },
    Invite {
        admin_token: String,
        display_name: String,
        /// Seconds until the invite stops working (default 7 days, at most 30).
        expires_in_secs: Option<u64>,
        /// Committed actions the invite may take; absent means no limit.
        uses: Option<u32>,
        /// Role preset (`spectator`, `observer`, `player`, `guest`, `delegator`,
        /// `builder`, `moderator`); absent means `guest`.
        #[serde(default)]
        role: Option<String>,
    },
    /// Public: list the worlds this server hosts, as the browsable
    /// directory (#812). No admin token: the reply carries directory
    /// metadata only — world names, loaded state, the default, and a
    /// per-world presence *count*. It never names who is present, and
    /// it neither creates nor opens any world. The admin `ListWorlds`
    /// frame remains for operators; this is the deliberate public
    /// boundary for the directory feed.
    Directory {},
    /// Admin: list the worlds this server hosts.
    ListWorlds {
        admin_token: String,
    },
    /// Admin: create the world named by the frame's `world` field.
    CreateWorld {
        admin_token: String,
    },
    /// Admin, or a signed request from a moderator: set the world's isolation.
    /// A signed request covers method `PUT`, path `/world/<name>/isolation`,
    /// and the isolation word as its body.
    SetIsolation {
        isolation: Isolation,
        admin_token: Option<String>,
        signed: Option<Signed>,
    },
    /// Admin, or a signed request from a moderator: let other unisolated
    /// worlds write here. A signed request covers `PUT
    /// /world/<name>/cross-world-write` with the body `on` or `off`.
    SetCrossWorldWrite {
        enabled: bool,
        admin_token: Option<String>,
        signed: Option<Signed>,
    },
    /// Admin: force cross-world writes on, overriding the world's own setting.
    ForceCrossWorldWrite {
        admin_token: String,
    },
    /// Admin, or a signed request from a moderator: set the file scope. Only
    /// the admin sets `write_override`. A signed request covers `PUT
    /// /world/<name>/file-scope` with the scope word as its body.
    SetFileScope {
        scope: FileScope,
        write_override: Option<bool>,
        admin_token: Option<String>,
        signed: Option<Signed>,
    },
    /// Admin, or a signed request from a holder of the `EDIT_LOCKS`
    /// power: set the world's admission lock for one verb (#21488). A
    /// signed request covers `PUT /world/<name>/locks/<verb>` with the
    /// lock as compact JSON for its body.
    SetWorldLock {
        verb: id_caps::admission_lock::Verb,
        /// A lock expression (`id_caps::admission_lock::LockExpr`), parsed
        /// by the handler so a malformed one gets a named refusal.
        lock: serde_json::Value,
        admin_token: Option<String>,
        signed: Option<Signed>,
    },
    /// Admin, or a signed `DELETE /world/<name>/locks/<verb>` from a
    /// holder of `EDIT_LOCKS`: clear the world's lock for one verb.
    ClearWorldLock {
        verb: id_caps::admission_lock::Verb,
        admin_token: Option<String>,
        signed: Option<Signed>,
    },
    /// Admin, or a signed `GET /world/<name>/locks` from a holder of
    /// `SEE_LOCKS`: list the world's admission locks.
    GetWorldLocks {
        admin_token: Option<String>,
        signed: Option<Signed>,
    },
    /// Admin, or a signed `GET /world/<name>/locks/<verb>/test/<subject>`
    /// from a holder of `SEE_LOCKS`: dry-run the world's lock for one verb
    /// against an account (#21488 slice 4b). `scopes` stands in for a
    /// presented chain's scopes, for `scope` atoms; the signed body is the
    /// scope names as a compact JSON array, or empty when none are given.
    TestWorldLock {
        verb: id_caps::admission_lock::Verb,
        subject: String,
        #[serde(default)]
        scopes: Option<Vec<String>>,
        admin_token: Option<String>,
        signed: Option<Signed>,
    },
    /// Admin, or a signed `PUT /world/<name>/tags/<subject>/<tag>` from a
    /// holder of `TAG` (`MUTE` for the `muted` tag): put a tag on an
    /// account.
    AddTag {
        subject: String,
        tag: String,
        admin_token: Option<String>,
        signed: Option<Signed>,
    },
    /// Admin, or a signed `DELETE /world/<name>/tags/<subject>/<tag>`
    /// under the same power as adding it: take a tag off an account.
    RemoveTag {
        subject: String,
        tag: String,
        admin_token: Option<String>,
        signed: Option<Signed>,
    },
    /// Admin: compile Roc sources and install the result.
    Compile {
        admin_token: String,
        files: Vec<CompileFile>,
        seed: Option<u64>,
        #[serde(default)]
        native: bool,
    },
    /// Admin: grant or revoke capabilities for this world.
    UpdateCaps {
        admin_token: String,
        grant: Vec<String>,
        revoke: Vec<String>,
    },
    /// Admin: replace this world's capability ceiling. It applies immediately;
    /// grants are kept, and an empty list allows no capability.
    SetCapsCeiling {
        admin_token: String,
        ceiling: Vec<String>,
    },
    /// Admin: pend one schedule (replacing any pending schedule with the
    /// same id), journaled before the reply. The manifest apply path's
    /// `ScheduleAt` step (#807).
    SetSchedule {
        admin_token: String,
        id: String,
        at_ms: u64,
    },
    /// Admin: cancel a pending schedule by id (a no-op when absent),
    /// journaled before the reply. The manifest apply path's
    /// `CancelSchedule` step (#807).
    CancelSchedule {
        admin_token: String,
        id: String,
    },
    /// Read the manifest-reconciliation state: the pending schedules, and
    /// the active install seed when the admin token is valid. A guest
    /// capability alone reads the schedules only — the seed never leaves
    /// the admin layer (#240).
    WorldState {
        admin_token: Option<String>,
        capability: Option<String>,
    },
    /// Admin: persist requested per-world runtime bounds. They do not change
    /// a running guest; they apply on its next install or process restart.
    SetExecutionProfile {
        admin_token: String,
        profile: crate::world_limits::WorldExecutionProfile,
    },
    /// Read the world's requested runtime bounds (needs either admin token or guest capability).
    ExecutionProfileInfo {
        admin_token: Option<String>,
        capability: Option<String>,
    },
    /// Admin: replace the world's presentation policy (design #5970 slice
    /// 2b). The policy is validated, journaled and applies at once.
    SetPresentationPolicy {
        admin_token: String,
        policy: id_core::presentation_policy::PresentationPolicy,
    },
    /// Read the world's presentation policy. It needs no token: the
    /// policy is public pre-join metadata (#5970 §5), so a client can
    /// see what a world allows before it joins.
    PresentationPolicyInfo {},
    /// Show this world's capability grants, wants and usage.
    Caps {
        capability: String,
    },
    Chat {
        text: String,
        /// Stale-decision token (contract revision 11, #6300 section
        /// 4.3): the screen revision this input was decided against.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        screen_revision: Option<u64>,
    },
    /// Submit an answer from a trusted form presenter on this joined session.
    /// The actor checks session authority, the pending form id, and its
    /// host-generated presentation token before accepting the values.
    FormResult {
        form_id: String,
        presentation_token: String,
        action: String,
        values: serde_json::Map<String, serde_json::Value>,
        /// Stable browser retry identity, persisted before the first send.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        attempt_id: Option<String>,
        /// Form definition revision pinned by the presentation token.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        revision: Option<u32>,
        /// Stale-decision token; see [`ClientFrame::Chat`].
        #[serde(default, skip_serializing_if = "Option::is_none")]
        screen_revision: Option<u64>,
    },
    /// Joined: mint a capability with a subset of this session's scopes. A
    /// delegation carries no use count.
    Attenuate {
        name: String,
        scopes: Vec<String>,
        /// Unix milliseconds at which the delegated capability stops working.
        expires_at: Option<u64>,
    },
    /// Joined as an account: delegate a subset of its scopes to one of its friends.
    DelegateToFriend {
        friend: String,
        name: String,
        scopes: Vec<String>,
        expires_at: Option<u64>,
    },
    Input {
        data_hex: String,
        /// Stale-decision token; see [`ClientFrame::Chat`].
        #[serde(default, skip_serializing_if = "Option::is_none")]
        screen_revision: Option<u64>,
    },
    /// Ephemeral dimensions for this connection's presentation only. Never journaled.
    Resize {
        width: u16,
        height: u16,
    },
    /// Explicit bounded clipboard text, delivered as one durable input event.
    Paste {
        text: String,
        /// Stale-decision token; see [`ClientFrame::Chat`].
        #[serde(default, skip_serializing_if = "Option::is_none")]
        screen_revision: Option<u64>,
    },
    /// Agent profile (contract revision 11, #6300 section 4.2): subscribe
    /// this session to a screen region and/or semantic event classes.
    /// Ephemeral like `Resize`: connection-local presentation context,
    /// never journaled and never seen by other sessions. At least one of
    /// the two fields must be present; an empty `event_classes` list
    /// means all classes, an absent one means no event diffs.
    ScreenSubscribe {
        /// Screen rectangle in cells, origin at the top-left.
        region: Option<ScreenRegion>,
        /// Semantic change kinds to receive as `semantic_diff` frames.
        event_classes: Option<Vec<String>>,
    },
    /// Pointer activation input (#1831 slice S2, input event model design):
    /// journaled and replayed like `Input`. Coordinates are cells in the
    /// target surface's grid — producers map device pixels to cells at the
    /// edge, so a frame never carries pixels. A drag arrives as a `press`,
    /// a sequence of `drag_move` frames, and a `release`.
    Pointer {
        event: PointerEvent,
        environment: InputEnvironment,
        /// Unique only within the producing connection; the host namespaces
        /// it with the connection's identity when journaling.
        pointer_id: u32,
        x: u16,
        y: u16,
        /// Which button a `secondary_press` / `release` concerns.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        button: Option<PointerButton>,
        /// Producer-measured hold time; `release` only. Carried so replay
        /// derives the same click semantic without a wall clock.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        held_duration_ms: Option<u64>,
        /// The producer's click classification; `release` only.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        is_click: Option<bool>,
        /// Cell delta; `scroll` only.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        dx: Option<i64>,
        /// Cell delta; `scroll` only.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        dy: Option<i64>,
        /// Stale-decision token; see [`ClientFrame::Chat`].
        #[serde(default, skip_serializing_if = "Option::is_none")]
        screen_revision: Option<u64>,
    },
    /// Pointer hover (#1831 slice S2): connection-local presentation
    /// context, ephemeral like `Resize` — never journaled and never seen
    /// by other sessions.
    Hover {
        event: HoverEvent,
        environment: InputEnvironment,
        pointer_id: u32,
        x: u16,
        y: u16,
    },
    InstallBegin {
        /// The admin secret, for the pre-join admin path. Joined builder
        /// sessions (design #835 phase 3) omit it and are authorized by
        /// their live capability instead; a joined frame that carries
        /// one is refused as mixed credentials.
        #[serde(default)]
        admin_token: Option<String>,
        total_bytes: usize,
        /// Expected BLAKE3 hash. Optional for browser uploads, whose `WebCrypto`
        /// API does not provide BLAKE3; the host still computes and returns it.
        module_hash: Option<String>,
        /// Optional Ed25519 signature over the domain-separated module digest.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        signature: Option<ModuleSignature>,
        seed: u64,
    },
    InstallChunk {
        offset: usize,
        data_hex: String,
    },
    InstallEnd,
    /// Joined moderator: revoke an active participant (design #835
    /// phase 3). The frame names only the target — the audit actor is
    /// derived from this session's live capability by the world actor,
    /// never from the frame.
    Revoke {
        participant_id: u64,
    },
    /// F13.7 step 2: the shell advertises the client-side providers
    /// it can serve for this session — only ones the local user has
    /// opted into. An offer enables nothing by itself: the host
    /// broker (step 3) may only request an offered provider, and
    /// only when world policy also allows it. A shell that never
    /// offers is a v1 shell for provider purposes and receives no
    /// `provider_request` frames.
    ProviderOffer {
        /// Provider names, each under the `client.` namespace.
        providers: Vec<String>,
    },
    /// F13.7 step 2: the shell's answer to one `provider_request`,
    /// correlated by the host-minted `nonce`. Exactly one of
    /// `result_hex` / `error` is meaningful, per `ok`. The reply is
    /// ephemeral: only the broker's accepted result event is
    /// journaled, never the reply itself.
    ProviderReply {
        /// The nonce from the request being answered, hex-encoded.
        nonce: String,
        /// Whether the local adapter executed the request.
        ok: bool,
        /// The bounded result bytes, hex-encoded, when `ok`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        result_hex: Option<String>,
        /// A stable refusal code when not `ok`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
}

impl ClientFrame {
    /// Whether this opening admin frame must verify admin credentials before
    /// looking up any world and must never auto-create a world (#8546).
    pub(crate) const fn is_prelookup_admin_no_create(&self) -> bool {
        matches!(
            self,
            Self::EventHistoryAdmin { .. }
                | Self::DiscoverUpdates { .. }
                | Self::ApplyUpdate { .. }
        )
    }
}

/// The admin secret a first frame carries, if it is an administrative one.
/// Most admin frames can create the world they name; history reads and update
/// frames cannot.
pub(crate) fn frame_admin_token(frame: &ClientFrame) -> Option<&str> {
    match frame {
        ClientFrame::Invite { admin_token, .. }
        | ClientFrame::Compile { admin_token, .. }
        | ClientFrame::CreateWorld { admin_token }
        | ClientFrame::ListWorlds { admin_token }
        | ClientFrame::EventHistoryAdmin { admin_token }
        | ClientFrame::SetExecutionProfile { admin_token, .. }
        | ClientFrame::SetPresentationPolicy { admin_token, .. } => Some(admin_token),
        // A joined builder's install_begin omits the token (design #835
        // phase 3); only a supplied one is an admin credential.
        ClientFrame::InstallBegin { admin_token, .. }
        | ClientFrame::DiscoverUpdates { admin_token, .. }
        | ClientFrame::ApplyUpdate { admin_token, .. } => admin_token.as_deref(),
        _ => None,
    }
}

/// Signer metadata supplied with an uploaded module. Public keys and
/// signatures are lower- or upper-case hexadecimal Ed25519 encodings. The
/// signed message is `b"developing-today/id-world-module/v1\\0"` followed by
/// the 32-byte BLAKE3 digest of the exact uploaded module bytes.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ModuleSignature {
    /// Hex-encoded Ed25519 verifying key of the module signer.
    pub public_key: String,
    /// Hex-encoded Ed25519 signature over the domain-separated module BLAKE3 digest.
    pub signature: String,
}

/// Status of one selected-ID authorization check.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SelectedRecordStatus {
    Granted,
    Missing,
    Denied,
    OverBudget,
}

/// Per-ID result; deliberately contains no denial metadata.
#[derive(Clone, Debug, Serialize)]
pub(crate) struct SelectedRecordOutcome {
    pub(crate) id: String,
    pub(crate) status: SelectedRecordStatus,
}

// Install frames are only produced/consumed with the `sandbox` feature.
#[cfg_attr(not(feature = "sandbox-exec"), allow(dead_code))]
#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum ServerFrame<'a> {
    Snapshot {
        snapshot: &'a WorldSnapshot,
        /// Confirmed BLAKE3 `agreement_hash` echoed back when the client
        /// joined with `expected_agreement_digest` (omitted when `None`).
        #[serde(skip_serializing_if = "Option::is_none")]
        agreement_digest: Option<&'a str>,
    },
    /// Read-only pre-flight manifest reply (`IDEA-0579`).
    PreflightManifest {
        manifest: serde_json::Value,
        manifest_digest: String,
        etag: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        agreement_digest: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        parity_card: Option<String>,
    },
    Event {
        event: &'a WorldEvent,
    },
    /// F13.7 step 2: the host broker asks the originating session's
    /// shell to execute one client-side provider. Sent only to a
    /// session that advertised the provider in `provider_offer`;
    /// shells that do not know this frame ignore it (the contract's
    /// additive-revision rule), and a reply is accepted only for the
    /// bound session and nonce (broker rules, step 3). Ephemeral:
    /// the pending request is never journaled.
    ProviderRequest {
        /// Host-minted correlation nonce, hex-encoded.
        nonce: &'a str,
        /// The provider name, under the `client.` namespace.
        provider: &'a str,
        /// The request arguments, per the provider's manifest schema.
        args: serde_json::Value,
        /// The broker's deadline for the reply, in milliseconds.
        deadline_ms: u64,
    },
    /// Acknowledges a deferred form answer; on field validation failure the
    /// fresh token lets the trusted presenter show the pending form again.
    FormResultStatus {
        form_id: &'a str,
        ok: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        attempt_id: Option<&'a str>,
        #[serde(skip_serializing_if = "Option::is_none")]
        revision: Option<u32>,
        #[serde(skip_serializing_if = "Option::is_none")]
        presentation_token: Option<&'a str>,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<&'a str>,
        #[serde(skip_serializing_if = "Option::is_none")]
        reason: Option<&'a str>,
    },
    /// Host-rendered presentation for the participant's adapter.
    View {
        sequence: u64,
        data: &'a str,
        /// Optional typed screen surface. Older clients can continue using `data`.
        #[serde(skip_serializing_if = "Option::is_none")]
        surface: Option<&'a crate::world_presentation::WorldSurface>,
        /// Monotonic within this session; independent of the world event cursor.
        view_revision: u64,
        /// Present only when `patch` applies to this exact prior view revision.
        #[serde(skip_serializing_if = "Option::is_none")]
        base_view_revision: Option<u64>,
        /// A negotiated screen delta. `data` is empty and `surface` omitted.
        #[serde(skip_serializing_if = "Option::is_none")]
        patch: Option<&'a crate::world_presentation::ScreenPatch>,
        /// Token naming `view_revision`, for a client that reconnects and asks
        /// to resume instead of taking a full view.
        #[serde(skip_serializing_if = "Option::is_none")]
        resume_token: Option<&'a str>,
    },
    /// Agent profile (contract revision 11, #6300 section 4.2): what
    /// changed, in world terms, scoped to this session's
    /// `screen_subscribe` subscription — never a repaint instruction.
    /// Ephemeral: a diff is derived presentation for one session, built
    /// from the durable event or the screens the session already holds.
    SemanticDiff {
        /// World sequence this diff follows.
        sequence: u64,
        /// Screen revision this diff was computed at.
        view_revision: u64,
        /// Screen revision the diff was computed against, when the host
        /// diffed two screens (region diffs); absent for event diffs.
        #[serde(skip_serializing_if = "Option::is_none")]
        base_view_revision: Option<u64>,
        /// The changes, each an object with a `kind` naming what happened
        /// (`chat_posted`, `region_changed`, ...).
        changes: Vec<serde_json::Value>,
        /// The subscribed region these changes are scoped to, for region
        /// diffs; absent for event diffs.
        #[serde(skip_serializing_if = "Option::is_none")]
        region: Option<ScreenRegion>,
    },
    /// Agent profile (contract revision 11): the session's now-active
    /// screen subscription, answering a `screen_subscribe` frame.
    ScreenSubscription {
        /// The subscribed region, echoed; absent for event-only
        /// subscriptions.
        region: Option<ScreenRegion>,
        /// The subscribed semantic event classes, echoed; absent for
        /// region-only subscriptions.
        event_classes: Option<Vec<String>>,
        /// The session's current screen revision at subscribe time —
        /// the revision a following input's stale-decision token is
        /// judged against.
        view_revision: u64,
    },
    ModuleInfo {
        world_id: String,
        active_module_hash: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        active_module_provenance: Option<crate::world::ModuleProvenance>,
        current_sequence: u64,
    },
    /// The world's host metrics snapshot (F11.7).
    Metrics {
        metrics: MetricsSnapshot,
    },
    /// One page of structured records, with the sequence they were read at.
    Records {
        sequence: u64,
        records: crate::world::Records,
        /// Present when more keys follow; pass as `after` to continue.
        next_after: Option<String>,
    },
    /// Request-scoped selected-record answer: a status per requested ID in
    /// request order, and values for granted IDs only. Denied, missing and
    /// over-budget IDs carry no value, denial reason, or metadata, and IDs the
    /// request did not name appear nowhere in the frame.
    SelectedRecords {
        #[serde(rename = "requestId")]
        request_id: u64,
        #[serde(skip_serializing_if = "Option::is_none")]
        sequence: Option<u64>,
        selection: Vec<SelectedRecordOutcome>,
        records: crate::world::Records,
    },
    /// A read-only iroh-docs ticket for the records document.
    RecordsTicket {
        ticket: String,
    },
    /// One page of public document names, in sorted order. No
    /// `sequence`: the listing is a point-in-time snapshot of the
    /// blob store's tag set, which has no sequence to report (D1-040).
    Documents {
        names: Vec<String>,
        /// Present when more names follow; pass as `after` to continue.
        next_after: Option<String>,
    },
    /// One public document: its UTF-8 text, byte size, and name.
    Document {
        name: String,
        size: u64,
        text: String,
    },
    /// A world-local blob was stored; the host-derived address is safe to
    /// use with this world's existing `blob.get` capability.
    BlobStored {
        hash: String,
        size: usize,
    },
    ModuleBegin {
        module_hash: String,
        total_bytes: usize,
    },
    ModuleChunk {
        offset: usize,
        data_hex: String,
    },
    ModuleEnd {
        module_hash: String,
    },
    /// Verified availability and indexed verification failures; never an apply.
    UpdatesDiscovered {
        candidates: Vec<crate::program_bundle::ProgramIdentity>,
        unverified: Vec<(usize, String)>,
    },
    /// A verified bundle update applied carrying running state (#8546).
    UpdateApplied {
        module_hash: String,
        sequence: u64,
        summary: crate::program_update::UpdateSummary,
    },
    /// `update_approval_required` (#8546): nothing changed; carries the fixed
    /// summary (including breached terms and signed changelog or fallback) to
    /// approve.
    UpdateApprovalRequired {
        summary: crate::program_update::UpdateSummary,
    },
    /// Starts an admin-only ordered event-history transfer.
    EventHistoryBegin {
        world_id: String,
        module_hash: Option<String>,
        current_sequence: u64,
        complete: bool,
        event_count: usize,
    },
    /// One sequenced or host-originated event in journal order.
    EventHistoryEvent {
        event: &'a WorldEvent,
    },
    Invite(&'a InviteResponse),
    /// The worlds this server hosts.
    Worlds {
        default: &'a str,
        worlds: Vec<WorldInfo>,
    },
    WorldCreated {
        world: &'a str,
        created: bool,
    },
    Isolation {
        world: &'a str,
        isolation: Isolation,
    },
    /// An admission lock was set (#21488).
    WorldLock {
        world: &'a str,
        verb: id_caps::admission_lock::Verb,
        version: u64,
    },
    /// An admission lock was cleared; `cleared` is `false` when the verb
    /// had none.
    WorldLockCleared {
        world: &'a str,
        verb: id_caps::admission_lock::Verb,
        cleared: bool,
    },
    /// The world's admission locks.
    WorldLocks {
        world: &'a str,
        locks: Vec<super::admission::WorldLockEntry>,
    },
    /// A lock dry run (#21488 slice 4b): whether the verb has a lock,
    /// whether it admits the account, and the atom that decided it.
    WorldLockTest {
        world: &'a str,
        verb: id_caps::admission_lock::Verb,
        subject: String,
        locked: bool,
        admitted: bool,
        deciding: Option<id_caps::admission_lock::LockExpr>,
    },
    /// A tag change: whether the account now carries the tag, and whether
    /// this frame changed it.
    Tag {
        world: &'a str,
        subject: String,
        tag: String,
        carried: bool,
        changed: bool,
    },
    /// The world's sharing and file settings after a change.
    Policy {
        world: &'a str,
        policy: WorldPolicy,
    },
    /// The world's capability report.
    Caps {
        report: crate::world_caps::CapsReport,
    },
    /// The requested profile and an explicit deferred-application notice.
    ExecutionProfile {
        update: crate::world::ExecutionProfileUpdate,
        message: &'static str,
    },
    /// The world's presentation policy, after a change or on request.
    PresentationPolicy {
        policy: id_core::presentation_policy::PresentationPolicy,
        message: &'static str,
    },
    /// The capability report after a ceiling change, and a notice that the
    /// change applied immediately.
    CapsCeiling {
        report: crate::world_caps::CapsReport,
        message: &'static str,
    },
    /// The pending schedules after a schedule change (id to fire time in
    /// unix milliseconds, as a JSON object).
    Schedules {
        schedules: BTreeMap<String, u64>,
    },
    /// The manifest-reconciliation state: pending schedules, plus the
    /// active install seed for admin readers only (`None` for capability
    /// readers, #240).
    WorldState {
        seed: Option<u64>,
        schedules: BTreeMap<String, u64>,
    },
    /// A compiled module was installed.
    Compiled {
        module_hash: String,
        sequence: u64,
        diagnostics: String,
    },
    UploadReady {
        chunk_bytes: usize,
    },
    ModuleInstalled {
        module_hash: &'a str,
        sequence: u64,
    },
    /// A joined moderator's revoke was carried out (`revoked: true`)
    /// or named an inactive/unknown target (`revoked: false`, a no-op
    /// that writes no journal record).
    Revoked {
        participant_id: u64,
        revoked: bool,
    },
    ProgramChanged {
        module_hash: &'a str,
        sequence: u64,
    },
    Error {
        message: &'a str,
        /// Stable error code for role/capability refusals (`actor_denied`,
        /// design #835 §5) and scoped request failures (`records_fetch_failed`).
        /// Omitted when an error has no code, preserving its wire shape.
        #[serde(skip_serializing_if = "Option::is_none")]
        code: Option<&'a str>,
        /// Whether the caller may retry this refusal after capacity recovers.
        #[serde(skip_serializing_if = "Option::is_none")]
        retryable: Option<bool>,
    },
    /// A pointer event the host refused (#1831 slice S2): the event the
    /// environment cannot produce, or that the target app did not
    /// declare in its manifest `interfaces.input`, is answered with the
    /// design's named reason — never silently dropped.
    InputRefused {
        event: &'a str,
        #[serde(skip_serializing_if = "Option::is_none")]
        environment: Option<InputEnvironment>,
        reason: InputRefusalReason,
    },
}

/// A freshly minted guest capability.
#[derive(Debug, Serialize)]
pub struct InviteResponse {
    /// Bearer capability; shown once, never logged.
    pub capability: String,
    /// The new participant's ID.
    pub participant_id: u64,
    /// The sanitized display name.
    pub display_name: String,
}

/// Why an invite was not issued.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InviteError {
    /// Invites are not enabled (no admin secret configured).
    Disabled,
    /// The supplied admin secret is missing or wrong.
    Unauthorized,
    /// The world refused another participant (full, or shut down).
    Unavailable,
    /// The requested lifetime or use limit is out of range.
    InvalidBounds(&'static str),
}

/// Lifetime of an invite when the admin names none.
pub const INVITE_DEFAULT_SECS: u64 = 7 * 24 * 60 * 60;
/// Longest lifetime an invite may be given.
pub const INVITE_MAX_SECS: u64 = 30 * 24 * 60 * 60;

/// Check an invite's requested lifetime and use limit. The host applies it to
/// every invite, and `id world invite` applies it before dialing.
///
/// # Errors
///
/// Returns the refusal reason for a lifetime outside 1 second to 30 days, or a
/// use limit below one.
pub fn check_invite_bounds(
    expires_in_secs: Option<u64>,
    uses: Option<u32>,
) -> Result<(), &'static str> {
    if expires_in_secs.is_some_and(|secs| secs == 0 || secs > INVITE_MAX_SECS) {
        return Err("invite lifetime must be from 1 second to 30 days");
    }
    if uses == Some(0) {
        return Err("uses must be at least 1");
    }
    Ok(())
}

pub(crate) fn invite_bounds(
    expires_in_secs: Option<u64>,
    uses: Option<u32>,
    now_ms: u64,
) -> Result<CapabilityBounds, &'static str> {
    check_invite_bounds(expires_in_secs, uses)?;
    let secs = expires_in_secs.unwrap_or(INVITE_DEFAULT_SECS);
    Ok(CapabilityBounds {
        expires_at: Some(now_ms.saturating_add(secs * 1000)),
        uses,
    })
}

/// Why an uploaded Wasm program was not installed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstallError {
    /// Module installation is unavailable in this service/build.
    Disabled,
    /// The supplied admin secret is missing or wrong.
    Unauthorized,
    /// Size or content hash validation failed.
    InvalidUpload,
    /// Raw artifacts are disabled by this world's source-only policy.
    RawModuleDisabled,
    /// Wasmtime rejected or could not instantiate the module.
    InvalidModule,
    /// The joined session's live capability does not authorize this
    /// install (design #835 phase 3): invalid, expired, revoked, or
    /// missing the `BUILDER` scope. Non-oracular by design — the wire
    /// code is `actor_denied` for every one of those causes.
    ActorDenied,
    /// The server has a module trust list and the artifact is unsigned,
    /// signed by an untrusted key, or has an invalid signature.
    UntrustedModule,
    /// The blob could not be pinned or the world actor refused activation.
    Unavailable,
    /// A program update (#8546) was refused because the running program's
    /// state did not carry into the replacement. The running program, its
    /// state and its install record are unchanged.
    StateNotCarried,
}

/// One source file in a compile request.
#[derive(Debug, Deserialize)]
#[cfg_attr(not(feature = "sandbox-exec"), allow(dead_code))]
pub(crate) struct CompileFile {
    pub(crate) name: String,
    pub(crate) content: String,
}

/// A world plus the secret that may mint guest capabilities for it.
#[derive(Clone)]
pub struct WorldService {
    pub(crate) world: WorldHandle,
    /// Optional read-only service selected for member joins on a hosted
    /// replica. Hub-level creation and admin-first frames remain on primary.
    pub(crate) member_read_replica: Option<Arc<WorldService>>,
    pub(crate) admin_token: Option<String>,
    pub(crate) blobs: Option<Store>,
    pub(crate) module_pin: Arc<Mutex<Option<TempTag>>>,
    pub(crate) module_hash: Arc<RwLock<Option<String>>>,
    pub(crate) module_provenance: Arc<RwLock<Option<crate::world::ModuleProvenance>>>,
    pub(crate) upload_slots: Arc<Semaphore>,
    pub(crate) module_dir: Option<crate::world_store::ModuleDir>,
    pub(crate) records: Option<Arc<crate::world_records::RecordsStore>>,
    pub(crate) compiler: Option<Arc<Compiler>>,
    pub(crate) native: bool,
    /// Raw artifact installs are refused; compiled source remains permitted.
    pub(crate) source_only: bool,
    /// Ed25519 public keys authorized to sign module artifacts. Empty keeps
    /// legacy behavior and accepts unsigned modules.
    pub(crate) trusted_module_keys: Vec<[u8; 32]>,
    pub(crate) runtime: crate::world_limits::RuntimeLimits,
    pub(crate) mail: Option<Arc<dyn crate::directory_mail::MailSink>>,
    pub(crate) outbox: Option<Arc<Mutex<crate::envelope_outbox::Outbox>>>,
    pub(crate) envelope_boundary_gate: Option<Arc<dyn id_sync::envelope_net::EnvelopeBoundaryGate>>,
    pub(crate) profile_operation: Arc<Mutex<()>>,
    /// The world's host metrics registry (F11.7), shared with the actor:
    /// the session layer records the frame bytes it sends into it.
    pub(crate) metrics: WorldMetrics,
    /// Monotonic, process-local IDs for live connections to this service.
    pub(crate) next_session_id: Arc<AtomicU64>,
    /// Bounded retained screens a reconnecting client may resume from, keyed
    /// by an opaque token bound to a participant, viewport and view revision.
    pub(crate) resume_baselines: Arc<Mutex<super::resume::BaselineCache>>,
    /// Shared per-account F12.10 storage quota ledger (#1067, #8546), attached
    /// via `WorldService::with_storage_quota` or inherited install-if-absent
    /// from a [`crate::world_hub::WorldHub`].
    pub(crate) storage_quota: Arc<
        std::sync::Mutex<Option<Arc<std::sync::Mutex<crate::account_charge::AccountStorageQuota>>>>,
    >,
    /// Optional default billing account for direct `WorldService::update_bundle`
    /// calls when no session caller account is supplied.
    pub(crate) storage_account: Option<String>,
    /// Optional tombstone set enforced on direct bundle sideloads and updates
    /// (#28216 item 3). Defaults to `None` for backward compatibility.
    pub(crate) tombstones:
        Arc<std::sync::RwLock<Option<crate::program_gallery_admission::TombstoneSet>>>,
}

impl std::fmt::Debug for WorldService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorldService")
            .field(
                "admin_token",
                &self.admin_token.as_ref().map(|_| "[REDACTED]"),
            )
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod proptests {
    use proptest::prelude::*;

    use super::*;

    fn arb_input_env() -> impl Strategy<Value = InputEnvironment> {
        prop_oneof![
            Just(InputEnvironment::Native),
            Just(InputEnvironment::Web),
            Just(InputEnvironment::Tui),
            Just(InputEnvironment::Android),
        ]
    }

    fn arb_pointer_event() -> impl Strategy<Value = PointerEvent> {
        prop_oneof![
            Just(PointerEvent::Press),
            Just(PointerEvent::Release),
            Just(PointerEvent::Cancel),
            Just(PointerEvent::DragMove),
            Just(PointerEvent::Scroll),
            Just(PointerEvent::LongPress),
            Just(PointerEvent::SecondaryPress),
        ]
    }

    fn arb_hover_event() -> impl Strategy<Value = HoverEvent> {
        prop_oneof![
            Just(HoverEvent::HoverEnter),
            Just(HoverEvent::HoverLeave),
            Just(HoverEvent::HoverMove),
        ]
    }

    fn arb_pointer_button() -> impl Strategy<Value = PointerButton> {
        prop_oneof![Just(PointerButton::Primary), Just(PointerButton::Secondary)]
    }

    fn arb_refusal_reason() -> impl Strategy<Value = InputRefusalReason> {
        prop_oneof![
            Just(InputRefusalReason::NoTimingSource),
            Just(InputRefusalReason::HoverUnsupported),
            Just(InputRefusalReason::ContextMenuNotClaimed),
            Just(InputRefusalReason::ReservedByBrowser),
            Just(InputRefusalReason::NoSecondaryButton),
            Just(InputRefusalReason::NotReportedByTerminal),
            Just(InputRefusalReason::ButtonIdentityUnavailable),
            Just(InputRefusalReason::NoTrackingMode),
            Just(InputRefusalReason::GestureNotInSubset),
            Just(InputRefusalReason::MultiTouchDeferred),
            Just(InputRefusalReason::NotDeclaredByApp),
            Just(InputRefusalReason::UnknownOrUnsupportedEvent),
        ]
    }

    proptest! {
        #[test]
        fn pointer_and_region_wire_types_roundtrip_json(
            env in arb_input_env(),
            pointer in arb_pointer_event(),
            hover in arb_hover_event(),
            button in arb_pointer_button(),
            refusal in arb_refusal_reason(),
            x in any::<u16>(),
            y in any::<u16>(),
            width in 1_u16..=500_u16,
            height in 1_u16..=200_u16,
            public_key in "[0-9a-f]{64}",
            signature in "[0-9a-f]{128}",
        ) {
            let env_s = serde_json::to_string(&env).unwrap();
            prop_assert_eq!(serde_json::from_str::<InputEnvironment>(&env_s).unwrap(), env);

            let ptr_s = serde_json::to_string(&pointer).unwrap();
            prop_assert_eq!(serde_json::from_str::<PointerEvent>(&ptr_s).unwrap(), pointer);

            let hov_s = serde_json::to_string(&hover).unwrap();
            prop_assert_eq!(serde_json::from_str::<HoverEvent>(&hov_s).unwrap(), hover);

            let btn_s = serde_json::to_string(&button).unwrap();
            prop_assert_eq!(serde_json::from_str::<PointerButton>(&btn_s).unwrap(), button);

            let ref_s = serde_json::to_string(&refusal).unwrap();
            prop_assert_eq!(serde_json::from_str::<InputRefusalReason>(&ref_s).unwrap(), refusal);

            let region = ScreenRegion { x, y, width, height };
            let reg_s = serde_json::to_string(&region).unwrap();
            prop_assert_eq!(serde_json::from_str::<ScreenRegion>(&reg_s).unwrap(), region);

            let sig = ModuleSignature { public_key: public_key.clone(), signature: signature.clone() };
            let sig_s = serde_json::to_string(&sig).unwrap();
            let sig_back: ModuleSignature = serde_json::from_str(&sig_s).unwrap();
            prop_assert_eq!(sig_back.public_key, public_key);
            prop_assert_eq!(sig_back.signature, signature);
        }

        #[test]
        fn admin_client_frames_preserve_token_and_prelookup_no_create_policy(
            token in "[A-Za-z0-9_-]{1,48}",
            opt_token in prop::option::of("[A-Za-z0-9_-]{1,48}"),
            bundle_hex in "[0-9a-f]{2,32}",
        ) {
            let create: ClientFrame = serde_json::from_value(serde_json::json!({
                "type": "create_world",
                "admin_token": token,
            })).unwrap();
            prop_assert!(!create.is_prelookup_admin_no_create());
            prop_assert_eq!(frame_admin_token(&create), Some(token.as_str()));

            let list: ClientFrame = serde_json::from_value(serde_json::json!({
                "type": "list_worlds",
                "admin_token": token,
            })).unwrap();
            prop_assert!(!list.is_prelookup_admin_no_create());
            prop_assert_eq!(frame_admin_token(&list), Some(token.as_str()));

            let history: ClientFrame = serde_json::from_value(serde_json::json!({
                "type": "event_history_admin",
                "admin_token": token,
            })).unwrap();
            prop_assert!(history.is_prelookup_admin_no_create());
            prop_assert_eq!(frame_admin_token(&history), Some(token.as_str()));

            let discover: ClientFrame = serde_json::from_value(serde_json::json!({
                "type": "discover_updates",
                "admin_token": opt_token,
                "offered": [],
            })).unwrap();
            prop_assert!(discover.is_prelookup_admin_no_create());
            prop_assert_eq!(frame_admin_token(&discover), opt_token.as_deref());

            let apply: ClientFrame = serde_json::from_value(serde_json::json!({
                "type": "apply_update",
                "admin_token": opt_token,
                "bundle_hex": bundle_hex,
            })).unwrap();
            prop_assert!(apply.is_prelookup_admin_no_create());
            prop_assert_eq!(frame_admin_token(&apply), opt_token.as_deref());

            let directory: ClientFrame = serde_json::from_value(serde_json::json!({
                "type": "directory",
            })).unwrap();
            prop_assert!(!directory.is_prelookup_admin_no_create());
            prop_assert_eq!(frame_admin_token(&directory), None);
        }

        #[test]
        fn semantic_event_classes_are_unique_snake_case_and_exclude_region_changed(_seed in 0_u8..4) {
            let mut seen = std::collections::BTreeSet::new();
            for &cls in SEMANTIC_EVENT_CLASSES {
                prop_assert!(!cls.is_empty());
                prop_assert!(cls.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));
                prop_assert_ne!(cls, "region_changed");
                prop_assert!(seen.insert(cls));
            }
            prop_assert_eq!(seen.len(), SEMANTIC_EVENT_CLASSES.len());
        }
    }
}
