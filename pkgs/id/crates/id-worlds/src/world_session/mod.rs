//! Transport-neutral world session driver.
//!
//! A *session* is one participant's connection to a [`WorldHandle`]. The
//! wire protocol is one JSON object per frame; this module owns that protocol
//! and nothing else. A transport (WebSocket, Iroh stream, an in-memory test
//! channel) only implements [`SessionIo`] to move whole text frames, so the
//! behavior cannot drift between transports.
//!
//! Client frames (`type` tag): `join {capability, after?}`,
//! `invite {admin_token, display_name}`, `attenuate {name, scopes}`, `chat {text}`, `input {data_hex}`.
//! The first frame must be `join` or `invite`. Server frames: `snapshot`,
//! `event`, `invite`, `error`.
//!
//! Authorization is the capability alone. A transport may know who the peer
//! is (an Iroh node ID); that never grants world authority.
//!
//! Session authority (#20629, decided): there is NO session coordinator.
//! Authority is strictly per-world: a session is resolved to exactly one
//! world before this driver runs (`run_world_session` serves one session
//! against its resolved world), and the join capability that authorizes it
//! is issued by, and only honored by, that world — a capability from one
//! world is refused in every other world. A multi-node session is therefore
//! one session per participating world, each under its own host's authority;
//! cross-world effects travel as explicit frames between authorities and
//! land only where the target world's own policy admits them (e.g. the
//! admin-gated `cross_world_write` setting on the target world). No host,
//! hub, or session layer may exercise one world's authority inside another,
//! which is what keeps hosted and p2p worlds indistinguishable to the
//! session layer: both present the same per-world capability contract.

use std::time::Duration;

use anyhow::Context as _;
use futures_lite::StreamExt as _;
use iroh_blobs::{
    BlobFormat,
    api::{Store, blobs::AddBytesOptions},
};
use rand::RngExt as _;
use serde::Serialize;
use tokio::sync::broadcast;

use crate::directory_auth::Signed;
use crate::world::{
    AuditRecord, Authority, CapabilityBounds, FileScope, Isolation, JoinCapability, Participant,
    SessionId, WorldHandle, WorldMetrics, WorldPolicy, WorldScopes, emit_audit_record,
    next_audit_correlation_id,
};
#[cfg(feature = "sandbox-exec")]
use crate::world_compile::CompileSpec;
use crate::world_hub::{WorldHub, WorldLease};
pub(crate) use id_core::json_unique::parse_json_without_duplicate_keys;

/// Bound the extra presentation latency while coalescing view-only redraws.
const VIEW_COALESCE_WINDOW: Duration = Duration::from_millis(5);

/// Re-exported so `crate::world_session::MAX_FRAME_BYTES` keeps working: the
/// limit now lives in [`crate::frames`] so the crate builds without the
/// `world` feature.
pub use crate::frames::MAX_FRAME_BYTES;

#[cfg(test)]
mod contract_tests;
mod resume;
#[cfg(test)]
mod tests;
/// Largest Wasm world module that may be installed (16 MiB).
mod types;

/// World-service constructors and module lifecycle (split from this module, #4717).
mod service;

/// Admission lock and account tag frames (#21488).
mod admission;
/// Session-layer admin audit (split from this module, #13057).
mod audit;
/// Document store API (split from this module, #8594).
mod documents;

/// Producer-side Android gesture translation (#1831 slice S3a), used by
/// the Android shell bridge through [`AndroidGestures`] (slice S3d).
mod gesture;
/// Bounded hex encoding (split from this module, #12671).
mod hex;
/// Module upload and install sessions (split from this module, #16255).
mod install;
/// Session core loop (split from this module, #8594).
mod session_core;

/// Read-only carrier join wrapper (split from this module, #19013).
mod read_only;
mod signing;
/// View state and view sending (split from this module, #8594).
mod view;
pub use gesture::{AndroidGestureOutput, AndroidGestures, TouchInput};
pub use hex::{decode_hex, encode_hex};
pub(crate) use install::{
    ACTOR_DENIED, download_module_admin_session, download_module_session, install_module_session,
    install_module_session_joined,
};
pub(crate) use read_only::ReadOnlyIo;

use audit::{admin_frame_name, audit_admin_frame};
pub(crate) use session_core::run_world_session;
pub(crate) use view::{
    PresenceGuard, ScreenSubscriptionState, ViewRevisionState, Viewport, normalize_paste, send_view,
};

pub(crate) use documents::{
    DocumentError, DocumentPageSelector, MAX_DOCUMENT_BYTES, MAX_DOCUMENT_LIST_BYTES,
    MAX_DOCUMENT_LIST_ITEMS, document_name_wire_size, document_names_page, document_session,
    documents_session, is_public_document_name, is_viewable_document_name, list_document_names,
    list_public_documents, read_document, read_public_document,
};

pub use types::MAX_ADMIN_TOKEN_BYTES;
pub(crate) use types::{
    CAPS_CEILING_NOTICE, ClientFrame, HoverEvent, InputEnvironment, InputRefusalReason,
    MAX_CAPABILITY_BYTES, MAX_CONCURRENT_MODULE_UPLOADS, MAX_RESUME_TOKEN_BYTES,
    PRESENTATION_POLICY_CURRENT, PRESENTATION_POLICY_SAVED, PointerButton, PointerEvent,
    SEMANTIC_EVENT_CLASSES, ScreenRegion, SelectedRecordOutcome, SelectedRecordStatus, ServerFrame,
    frame_admin_token, invite_bounds,
};
pub use types::{
    INVITE_DEFAULT_SECS, INVITE_MAX_SECS, Inbound, InstallError, InviteError, InviteResponse,
    MAX_WORLD_MODULE_BYTES, MAX_WORLD_MODULE_CHUNK_BYTES, ModuleSignature, SessionConfig,
    SessionIo, WorldService, check_invite_bounds,
};

pub(crate) use signing::verify_module_signature;
pub use signing::{module_hash, module_signing_message, secret_eq};

/// Run one session to completion with default settings.
pub async fn run_session<I: SessionIo>(hub: &WorldHub, io: &mut I) {
    run_session_with(hub, io, SessionConfig::default()).await;
}

const DEFAULT_SEND_TIMEOUT: Duration = Duration::from_secs(30);

/// Per-session deadlines. Once an outbound frame stalls or the peer
/// disappears, the wrapper treats the connection as closed so later
/// handlers cannot keep the world lease alive by sending again. A
/// joined session that stays silent for the whole idle window is
/// treated as closed too: transports with keepalives (iroh sends QUIC
/// PINGs by design) never surface an idle peer as a transport close,
/// so without this a silent peer would hold its hub permit and
/// presence forever. The idle deadline is re-armed on every `recv`
/// call, and the session loop calls `recv` again after any activity
/// (an inbound frame, a world event, a view send), so only a fully
/// silent window ends the session.
struct SendDeadlineIo<'a, I> {
    inner: &'a mut I,
    timeout: Duration,
    idle_timeout: Duration,
    closed: bool,
    outbound: std::sync::Arc<crate::world::SessionQueueMetrics>,
}

impl<I: SessionIo> SessionIo for SendDeadlineIo<'_, I> {
    fn recv(&mut self) -> impl std::future::Future<Output = Inbound> + Send {
        async move {
            if self.closed {
                return Inbound::Closed;
            }
            match tokio::time::timeout(self.idle_timeout, self.inner.recv()).await {
                Ok(inbound) => inbound,
                Err(_) => {
                    self.closed = true;
                    Inbound::Closed
                }
            }
        }
    }

    fn send(&mut self, frame: String) -> impl std::future::Future<Output = bool> + Send {
        async move {
            if self.closed {
                return false;
            }
            let sent = tokio::time::timeout(self.timeout, self.inner.send(frame))
                .await
                .unwrap_or(false);
            if !sent {
                self.closed = true;
            }
            sent
        }
    }

    fn supports_bytes(&self) -> bool {
        self.inner.supports_bytes()
    }

    fn outbound_metrics(&self) -> Option<std::sync::Arc<crate::world::SessionQueueMetrics>> {
        Some(self.outbound.clone())
    }

    fn send_bytes(&mut self, frame: Vec<u8>) -> impl std::future::Future<Output = bool> + Send {
        async move {
            if self.closed {
                return false;
            }
            let sent = tokio::time::timeout(self.timeout, self.inner.send_bytes(frame))
                .await
                .unwrap_or(false);
            if !sent {
                self.closed = true;
            }
            sent
        }
    }

    fn mark_authorized(&mut self) {
        if !self.closed {
            self.inner.mark_authorized();
        }
    }

    fn authenticated_caller_account(&self) -> Option<&str> {
        self.inner.authenticated_caller_account()
    }
}

/// Run one session to completion.
///
/// The first frame names the world (`"world": "<name>"`, default world if
/// absent), and the session holds a lease on it until it ends.
pub async fn run_session_with<I: SessionIo>(hub: &WorldHub, io: &mut I, config: SessionConfig) {
    run_session_with_send_deadline(hub, io, config, DEFAULT_SEND_TIMEOUT).await;
}

async fn run_session_with_send_deadline<I: SessionIo>(
    hub: &WorldHub,
    io: &mut I,
    config: SessionConfig,
    send_timeout: Duration,
) {
    let mut io = SendDeadlineIo {
        inner: io,
        timeout: send_timeout,
        idle_timeout: config.idle_timeout,
        closed: false,
        outbound: std::sync::Arc::new(crate::world::SessionQueueMetrics::default()),
    };
    run_session_inner(hub, &mut io, config).await;
}

async fn run_session_inner<I: SessionIo>(hub: &WorldHub, io: &mut I, config: SessionConfig) {
    let caller_account = io.authenticated_caller_account().map(str::to_owned);
    // Frames sent before a world lease exists belong to no world, so
    // their bytes go to a throwaway meter rather than being attributed
    // to a world that did not send them.
    let unattributed = WorldMetrics::default();
    let first = match tokio::time::timeout(config.join_timeout, io.recv()).await {
        Ok(Inbound::Text(text)) => text,
        Ok(Inbound::Oversized) => {
            let _ = send_error(&unattributed, io, "world frame is too large").await;
            return;
        }
        Ok(Inbound::Unsupported) | Ok(Inbound::Bytes(_)) => {
            let _ = send_error(&unattributed, io, "frames must be UTF-8 text").await;
            return;
        }
        Ok(Inbound::Closed) => return,
        Err(_) => {
            let _ = send_error(&unattributed, io, "timed out waiting for join").await;
            return;
        }
    };
    let Ok(mut value) = parse_json_without_duplicate_keys(&first) else {
        let _ = send_error(
            &unattributed,
            io,
            "first frame must be a valid join or invite request",
        )
        .await;
        return;
    };
    // `world` is a routing field, not part of any frame.
    let world = match value
        .as_object_mut()
        .and_then(|object| object.remove("world"))
    {
        None | Some(serde_json::Value::Null) => None,
        Some(serde_json::Value::String(name)) => Some(name),
        Some(_) => {
            let _ = send_error(&unattributed, io, "world must be a string").await;
            return;
        }
    };
    let Ok(frame) = serde_json::from_value::<ClientFrame>(value) else {
        let _ = send_error(
            &unattributed,
            io,
            "first frame must be a valid join or invite request",
        )
        .await;
        return;
    };
    // Carrier-tier join gate (#18621): when the transport declared its
    // carrier and the session carries the world's join policy, a `join`
    // arriving below the world's minimum tier is refused with the
    // policy's named reason, or admitted read-only when the policy
    // allows read-only joins below the minimum. The gate runs before
    // any world lease exists, so a refused join never opens the world.
    let mut read_only_join = false;
    if matches!(frame, ClientFrame::Join { .. })
        && let (Some(carrier), Some(policy)) = (config.carrier, config.join_policy)
    {
        match policy.authorize_join(carrier) {
            Ok(crate::multi_transport::JoinAccess::Full) => {}
            Ok(crate::multi_transport::JoinAccess::ReadOnly) => read_only_join = true,
            Err(error) => {
                let _ = send_error(&unattributed, io, &error.to_string()).await;
                return;
            }
        }
    }
    // Hub-level frames are about the server, not one world.
    match &frame {
        ClientFrame::Directory {} => {
            // The public directory (#812): names, loaded state, default,
            // and presence counts only — no admin token, no identities,
            // and listing never opens a world.
            let worlds = hub.list();
            let _ = send_json(
                &unattributed,
                io,
                &ServerFrame::Worlds {
                    default: hub.default_world(),
                    worlds,
                },
            )
            .await;
            return;
        }
        ClientFrame::ListWorlds { admin_token } => {
            if admin_token.len() > MAX_ADMIN_TOKEN_BYTES || !hub.admin_ok(admin_token) {
                audit_admin_frame("hub", "ListWorlds", "refused", serde_json::json!({}));
                let _ = send_error(&unattributed, io, "admin denied").await;
                return;
            }
            io.mark_authorized();
            let worlds = hub.list();
            let _ = send_json(
                &unattributed,
                io,
                &ServerFrame::Worlds {
                    default: hub.default_world(),
                    worlds,
                },
            )
            .await;
            audit_admin_frame("hub", "ListWorlds", "accepted", serde_json::json!({}));
            return;
        }
        ClientFrame::CreateWorld { admin_token } => {
            if admin_token.len() > MAX_ADMIN_TOKEN_BYTES || !hub.admin_ok(admin_token) {
                audit_admin_frame(
                    world.as_deref().unwrap_or("hub"),
                    "CreateWorld",
                    "refused",
                    serde_json::json!({}),
                );
                let _ = send_error(&unattributed, io, "admin denied").await;
                return;
            }
            io.mark_authorized();
            let name = world.as_deref().unwrap_or_else(|| hub.default_world());
            // #1067 F12.10: an admin creation through a session counts
            // against the caller's per-account world quota, exactly as a
            // direct `create_as` does; a `None` account skips the quota.
            match hub.create_as(name, caller_account.as_deref()).await {
                Ok(created) => {
                    let _ = send_json(
                        &unattributed,
                        io,
                        &ServerFrame::WorldCreated {
                            world: name,
                            created,
                        },
                    )
                    .await;
                    audit_admin_frame(
                        name,
                        "CreateWorld",
                        "accepted",
                        serde_json::json!({"created": created}),
                    );
                }
                Err(error) => {
                    audit_admin_frame(
                        name,
                        "CreateWorld",
                        "refused",
                        serde_json::json!({"error": error.message()}),
                    );
                    let _ = send_error(&unattributed, io, error.message()).await;
                }
            }
            return;
        }
        _ => {}
    }
    if frame.is_prelookup_admin_no_create()
        && !frame_admin_token(&frame)
            .is_some_and(|token| token.len() <= MAX_ADMIN_TOKEN_BYTES && hub.admin_ok(token))
    {
        audit_admin_frame(
            world.as_deref().unwrap_or("hub"),
            admin_frame_name(&frame),
            "refused",
            serde_json::json!({}),
        );
        let _ = send_error(&unattributed, io, "admin denied").await;
        return;
    }
    let admin = frame_admin_token(&frame).filter(|token| token.len() <= MAX_ADMIN_TOKEN_BYTES);
    let create_token = if frame.is_prelookup_admin_no_create() {
        None
    } else {
        admin
    };
    // #1067 F12.10: the lease that would create a world counts against
    // the caller's per-account world quota; a `None` account skips it,
    // as every pre-quota path does.
    let lease = match hub
        .lease_as(world.as_deref(), create_token, caller_account.as_deref())
        .await
    {
        Ok(lease) => lease,
        Err(error) => {
            let _ = send_error(&unattributed, io, error.message()).await;
            return;
        }
    };
    // Hosted replica placement is opt-in on the primary WorldService. The
    // hub resolves create/admin-first frames against the primary service;
    // a member `join` instead runs its session on the configured read-only
    // service so snapshots and later reads share the same verified cursor.
    let member_read_replica = if matches!(&frame, ClientFrame::Join { .. }) {
        lease.service().member_join_replica()
    } else {
        None
    };
    let service = member_read_replica
        .as_ref()
        .unwrap_or_else(|| lease.service());
    if let Some(outbound) = io.outbound_metrics() {
        service.frame_meter().register_session_outbound(&outbound);
    }
    if admin.is_some_and(|token| lease.service().authorize_admin(Some(token)).is_ok()) {
        io.mark_authorized();
    }
    if let ClientFrame::SetIsolation {
        isolation,
        admin_token,
        signed,
    } = &frame
    {
        match set_isolation_frame(
            hub,
            &lease,
            *isolation,
            admin_token.as_deref(),
            signed.as_ref(),
        )
        .await
        {
            Ok(isolation) => {
                io.mark_authorized();
                let _ = send_json(
                    lease.service().frame_meter(),
                    io,
                    &ServerFrame::Isolation {
                        world: lease.name(),
                        isolation,
                    },
                )
                .await;
            }
            Err(error) => {
                let _ = send_error(lease.service().frame_meter(), io, &format!("{error:#}")).await;
            }
        }
        return;
    }
    if admission::admission_session(hub, &lease, &frame, io).await {
        return;
    }
    if let Some(result) = policy_frame(hub, &lease, &frame).await {
        match result {
            Ok(policy) => {
                io.mark_authorized();
                let _ = send_json(
                    lease.service().frame_meter(),
                    io,
                    &ServerFrame::Policy {
                        world: lease.name(),
                        policy,
                    },
                )
                .await;
            }
            Err(error) => {
                let _ = send_error(lease.service().frame_meter(), io, &format!("{error:#}")).await;
            }
        }
        return;
    }
    if read_only_join {
        // A below-minimum carrier admitted read-only (#18621): the
        // wrapper answers every mutating frame with a named refusal and
        // never delivers it to the world.
        let mut io = ReadOnlyIo { inner: io };
        run_world_session(
            hub,
            service,
            &mut io,
            frame,
            lease.name(),
            config.documents_store.clone(),
            caller_account,
        )
        .await;
    } else {
        run_world_session(
            hub,
            service,
            io,
            frame,
            lease.name(),
            config.documents_store.clone(),
            caller_account,
        )
        .await;
    }
}

/// Apply an isolation change for the admin token, or for a signed request
/// whose account moderates the world.
pub(crate) async fn set_isolation_frame(
    hub: &WorldHub,
    lease: &WorldLease,
    isolation: Isolation,
    admin_token: Option<&str>,
    signed: Option<&Signed>,
) -> anyhow::Result<Isolation> {
    let target = format!("/world/{}/isolation", lease.name());
    let authority =
        moderation_authority(hub, lease, admin_token, signed, &target, isolation.as_str())?;
    lease
        .service()
        .world()
        .set_isolation(authority, isolation)
        .await
}

/// Handle a cross-world write or file scope frame; `None` for any other frame.
pub(crate) async fn policy_frame(
    hub: &WorldHub,
    lease: &WorldLease,
    frame: &ClientFrame,
) -> Option<anyhow::Result<WorldPolicy>> {
    Some(match frame {
        ClientFrame::SetCrossWorldWrite {
            enabled,
            admin_token,
            signed,
        } => {
            set_cross_world_write_frame(
                hub,
                lease,
                *enabled,
                admin_token.as_deref(),
                signed.as_ref(),
            )
            .await
        }
        ClientFrame::ForceCrossWorldWrite { admin_token } => {
            force_cross_world_write_frame(lease, admin_token).await
        }
        ClientFrame::SetFileScope {
            scope,
            write_override,
            admin_token,
            signed,
        } => {
            set_file_scope_frame(
                hub,
                lease,
                *scope,
                *write_override,
                admin_token.as_deref(),
                signed.as_ref(),
            )
            .await
        }
        _ => return None,
    })
}

pub(crate) async fn set_cross_world_write_frame(
    hub: &WorldHub,
    lease: &WorldLease,
    enabled: bool,
    admin_token: Option<&str>,
    signed: Option<&Signed>,
) -> anyhow::Result<WorldPolicy> {
    let target = format!("/world/{}/cross-world-write", lease.name());
    let body = if enabled { "on" } else { "off" };
    let authority = moderation_authority(hub, lease, admin_token, signed, &target, body)?;
    lease
        .service()
        .world()
        .set_cross_world_write(authority, enabled)
        .await
}

pub(crate) async fn force_cross_world_write_frame(
    lease: &WorldLease,
    admin_token: &str,
) -> anyhow::Result<WorldPolicy> {
    anyhow::ensure!(is_admin(lease, Some(admin_token)), "admin denied");
    lease
        .service()
        .world()
        .force_cross_world_write(Authority::Admin)
        .await
}

pub(crate) async fn set_file_scope_frame(
    hub: &WorldHub,
    lease: &WorldLease,
    scope: FileScope,
    write_override: Option<bool>,
    admin_token: Option<&str>,
    signed: Option<&Signed>,
) -> anyhow::Result<WorldPolicy> {
    let target = format!("/world/{}/file-scope", lease.name());
    let body = match scope {
        FileScope::Confined => "confined",
        FileScope::Unrestricted => "unrestricted",
    };
    let authority = moderation_authority(hub, lease, admin_token, signed, &target, body)?;
    lease
        .service()
        .world()
        .set_file_scope(authority, scope, write_override)
        .await
}

pub(crate) fn is_admin(lease: &WorldLease, admin_token: Option<&str>) -> bool {
    admin_token
        .filter(|token| token.len() <= MAX_ADMIN_TOKEN_BYTES)
        .is_some_and(|token| lease.service().authorize_admin(Some(token)).is_ok())
}

/// The admin when the token matches; otherwise a signed request's account,
/// which the world's moderator check then judges.
pub(crate) fn moderation_authority(
    hub: &WorldHub,
    lease: &WorldLease,
    admin_token: Option<&str>,
    signed: Option<&Signed>,
    target: &str,
    body: &str,
) -> anyhow::Result<Authority> {
    if is_admin(lease, admin_token) {
        return Ok(Authority::Admin);
    }
    let Some(signed) = signed else {
        anyhow::bail!("admin denied");
    };
    let key = hub.verify_signed(signed, "PUT", target, body.as_bytes())?;
    Ok(Authority::Signed(key))
}

/// Answer a `records_ticket` query.
async fn records_ticket_session<I: SessionIo>(
    service: &WorldService,
    io: &mut I,
) -> Result<(), &'static str> {
    match service.records_store() {
        Some(store) => match store.read_ticket().await {
            Ok(ticket) => {
                if send_json(
                    service.frame_meter(),
                    io,
                    &ServerFrame::RecordsTicket { ticket },
                )
                .await
                {
                    Ok(())
                } else {
                    Err("connection closed")
                }
            }
            Err(_) => Err("records ticket unavailable"),
        },
        None => Err("world keeps no structured records"),
    }
}

/// Compatibility alias for the provider manifest's shared records-page bound.
pub const MAX_RECORDS_PAGE_BYTES: usize = crate::world_caps::MAX_RECORDS_PAGE_BYTES;

/// Serve one bounded explicit selection (`selected_records`): a status for
/// every requested ID in request order, and values only for IDs the joined
/// capability authorized within the caller's declared object/byte limits.
///
/// An unauthorized request answers `denied` for every requested ID and
/// carries no values. The frame never contains an ID the request did not
/// name, and never carries a denial reason or any other metadata.
async fn selected_records_session<I: SessionIo>(
    meter: &WorldMetrics,
    world: &WorldHandle,
    io: &mut I,
    token: JoinCapability,
    ids: &[String],
    max_objects: usize,
    max_bytes: usize,
    request_id: u64,
) -> Result<(), &'static str> {
    if ids.is_empty() {
        return Err("selected records need at least one ID");
    }
    if ids.len() > crate::world_caps::MAX_SELECTED_RECORDS {
        return Err("selected record ID set is too large");
    }
    let unique: std::collections::HashSet<&String> = ids.iter().collect();
    if unique.len() != ids.len()
        || ids
            .iter()
            .any(|id| id.is_empty() || id.len() > crate::world_caps::MAX_SELECTED_RECORD_ID_BYTES)
    {
        return Err("selected record IDs must be unique and 1..256 UTF-8 bytes");
    }
    if max_objects > crate::world_caps::MAX_SELECTED_RECORDS
        || max_bytes > MAX_RECORDS_PAGE_BYTES
        || request_id > 9_007_199_254_740_991
    {
        return Err("selected records limits are too large");
    }

    // Never read the world state or disclose its sequence on denial.
    let authorized = world.participant_id(token).await.is_ok();
    let (sequence, records) = if authorized {
        let (sequence, records) = world.records();
        (Some(sequence), records)
    } else {
        (None, std::sync::Arc::new(crate::world::Records::new()))
    };
    let mut selection: Vec<_> = ids
        .iter()
        .map(|id| SelectedRecordOutcome {
            id: id.clone(),
            status: if authorized {
                SelectedRecordStatus::OverBudget
            } else {
                SelectedRecordStatus::Denied
            },
        })
        .collect();
    let mut granted = crate::world::Records::new();
    let mut ready_bytes = 0usize;
    if authorized {
        for (index, id) in ids.iter().enumerate() {
            let Some(value) = records.get(id.as_str()) else {
                selection[index].status = SelectedRecordStatus::Missing;
                continue;
            };
            // Client budgets count encoded VALUES, identically to both planners.
            // Independently cap the entire serialized frame, including escaped
            // IDs, status entries, keys and the response envelope.
            let size = serde_json::to_vec(value)
                .map_err(|_| "record encoding failed")?
                .len();
            if granted.len() >= max_objects || size > max_bytes.saturating_sub(ready_bytes) {
                continue;
            }
            granted.insert(id.clone(), value.clone());
            selection[index].status = SelectedRecordStatus::Granted;
            let encoded = serde_json::to_vec(&ServerFrame::SelectedRecords {
                request_id,
                sequence,
                selection: selection.clone(),
                records: granted.clone(),
            })
            .map_err(|_| "record encoding failed")?;
            if encoded.len() > MAX_RECORDS_PAGE_BYTES {
                granted.remove(id.as_str());
                selection[index].status = SelectedRecordStatus::OverBudget;
            } else {
                ready_bytes += size;
            }
        }
    }
    if !send_json(
        meter,
        io,
        &ServerFrame::SelectedRecords {
            request_id,
            sequence,
            selection,
            records: granted,
        },
    )
    .await
    {
        return Err("connection closed");
    }
    Ok(())
}

async fn records_session<I: SessionIo>(
    meter: &WorldMetrics,
    world: &WorldHandle,
    io: &mut I,
    token: JoinCapability,
    prefix: Option<&str>,
    after: Option<&str>,
) -> Result<(), &'static str> {
    if world.participant_id(token).await.is_err() {
        return Err("join denied");
    }
    let (sequence, records) = world.records();
    let mut page = crate::world::Records::new();
    let mut used = 0usize;
    let mut last_included: Option<String> = None;
    let mut more = false;
    for (key, value) in records.iter() {
        if let Some(prefix) = prefix
            && !key.starts_with(prefix)
        {
            continue;
        }
        if let Some(after) = after
            && key.as_str() <= after
        {
            continue;
        }
        let size = key.len() + serde_json::to_vec(value).map_or(0, |v| v.len()) + 8;
        if used + size > MAX_RECORDS_PAGE_BYTES {
            // `next_after` is exclusive on the client, so it must be the
            // last key *included* here; anything else would skip a record.
            if page.is_empty() {
                return Err("a record is too large to serve in one page");
            }
            more = true;
            break;
        }
        used += size;
        last_included = Some(key.clone());
        page.insert(key.clone(), value.clone());
    }
    let next_after = more.then_some(last_included).flatten();
    if !send_json(
        meter,
        io,
        &ServerFrame::Records {
            sequence,
            records: page,
            next_after,
        },
    )
    .await
    {
        return Err("connection closed");
    }
    Ok(())
}

async fn event_history_admin_session<I: SessionIo>(
    service: &WorldService,
    io: &mut I,
    admin_token: &str,
) -> Result<(), &'static str> {
    service
        .authorize_admin(Some(admin_token))
        .map_err(|_| "admin denied")?;
    let history = service
        .world()
        .admin_event_history()
        .await
        .map_err(|_| "admin history unavailable")?;
    if !send_json(
        service.frame_meter(),
        io,
        &ServerFrame::EventHistoryBegin {
            world_id: history.world_id,
            module_hash: history.module_hash,
            current_sequence: history.current_sequence,
            complete: history.complete,
            event_count: history.events.len(),
        },
    )
    .await
    {
        return Err("connection closed");
    }
    for event in &history.events {
        if !send_json(
            service.frame_meter(),
            io,
            &ServerFrame::EventHistoryEvent { event },
        )
        .await
        {
            return Err("event history exceeds the frame limit");
        }
    }

    let mut after: Option<String> = None;
    loop {
        let mut page = crate::world::Records::new();
        let mut used = 0usize;
        let mut last_included: Option<String> = None;
        let mut more = false;
        for (key, value) in &history.records {
            if after.as_deref().is_some_and(|after| key.as_str() <= after) {
                continue;
            }
            let size = key.len() + serde_json::to_vec(value).map_or(0, |bytes| bytes.len()) + 8;
            if used + size > MAX_RECORDS_PAGE_BYTES {
                if page.is_empty() {
                    return Err("a record is too large to serve in one page");
                }
                more = true;
                break;
            }
            used += size;
            last_included = Some(key.clone());
            page.insert(key.clone(), value.clone());
        }
        let next_after = more.then_some(last_included).flatten();
        if !send_json(
            service.frame_meter(),
            io,
            &ServerFrame::Records {
                sequence: history.current_sequence,
                records: page,
                next_after: next_after.clone(),
            },
        )
        .await
        {
            return Err("connection closed");
        }
        match next_after {
            Some(next) => after = Some(next),
            None => return Ok(()),
        }
    }
}

async fn joined<I: SessionIo>(
    hub: &WorldHub,
    service: &WorldService,
    io: &mut I,
    world_name: &str,
    token: JoinCapability,
    expected_module_hash: Option<String>,
    expected_release_identity: Option<String>,
    after: Option<u64>,
    screen_patches: bool,
    screen_msgpack: bool,
    screen_compress: bool,
    resume_token: Option<String>,
    agent_profile: bool,
    device_input: Option<serde_json::Value>,
    documents_store: Option<Store>,
    caller_account: Option<String>,
) {
    let world = service.world();
    let session_id = service.next_session_id();
    // Subscribe before taking the snapshot so no event can fall in the gap;
    // events at or below the cursor are skipped when delivered.
    let mut events = world.subscribe();
    let mut revocations = world.subscribe_revocations();
    let mut provider_requests = world.shared_provider_broker().subscribe_requests();
    let Ok(participant_id) = world
        .participant_id_for_module(
            token.clone(),
            expected_module_hash.clone(),
            expected_release_identity.clone(),
        )
        .await
    else {
        let _ = send_error(service.frame_meter(), io, "join denied").await;
        return;
    };
    let Ok(snapshot) = world
        .snapshot_for_module(
            token.clone(),
            expected_module_hash,
            expected_release_identity,
        )
        .await
    else {
        let _ = send_error(service.frame_meter(), io, "join denied").await;
        return;
    };
    io.mark_authorized();
    let mut cursor = snapshot.current_sequence;
    let mut viewport = None;
    let mut view_state = ViewRevisionState::default();
    view_state.participant = participant_id;
    // Agent profile (contract revision 11, #6300 section 4.2): the join
    // flag is the capability advertisement; it changes only what this
    // session is sent (semantic diffs for its subscription), never its
    // authority.
    view_state.agent_profile = agent_profile;
    // The token is a cursor for a later view send, never a bypass: the join
    // capability above already authorized this session. An oversized token
    // cannot name a retained baseline, so it is dropped here and the client
    // gets a full view.
    view_state.pending_resume = screen_patches
        .then_some(resume_token)
        .flatten()
        .filter(|token| token.len() <= MAX_RESUME_TOKEN_BYTES);
    // A retained baseline also records the viewport that produced it. Restore
    // that viewport before the first view consumes the one-shot resume token.
    if let Some(resume) = view_state.pending_resume.as_deref() {
        if let Some((width, height)) = service
            .resume_baselines
            .lock()
            .await
            .viewport_for(resume, participant_id)
        {
            viewport = Some(Viewport {
                width: usize::from(width),
                height: usize::from(height),
            });
        }
    }
    // Binary patch negotiation (F12.11 phase 3, contract revision 12):
    // the client offered MessagePack patches and the transport carries
    // bytes, so patch frames go out as binary frames. Anything less —
    // no offer, or a text-only transport — keeps the JSON patch path,
    // and a client that never opted in is unaffected either way.
    view_state.msgpack_patches = screen_patches && screen_msgpack && io.supports_bytes();
    // Compressed patches (F12.11 phase 4, contract revision 16) ride
    // the same negotiation: only a session that also offered
    // `screen_compress` receives version-2 compressed frames, and only
    // when compression makes the complete frame smaller.
    view_state.compress_patches = view_state.msgpack_patches && screen_compress;
    if let Some(after) = after {
        match world.events_after(token.clone(), after).await {
            Ok(page) if page.needs_snapshot => {
                let Ok(fresh) = world.snapshot(token.clone()).await else {
                    return;
                };
                cursor = fresh.current_sequence;
                if !send_json(
                    service.frame_meter(),
                    io,
                    &ServerFrame::Snapshot { snapshot: &fresh },
                )
                .await
                {
                    return;
                }
            }
            Ok(page) => {
                cursor = page.current_sequence;
                for event in &page.events {
                    if !send_json(service.frame_meter(), io, &ServerFrame::Event { event }).await {
                        return;
                    }
                    if !send_view(
                        service,
                        io,
                        &token,
                        event.sequence,
                        viewport,
                        &mut view_state,
                        screen_patches,
                        caller_account.as_deref(),
                    )
                    .await
                    {
                        return;
                    }
                }
            }
            Err(_) => {
                let _ = send_error(service.frame_meter(), io, "join denied").await;
                return;
            }
        }
    } else if !send_json(
        service.frame_meter(),
        io,
        &ServerFrame::Snapshot {
            snapshot: &snapshot,
        },
    )
    .await
    {
        return;
    }
    if !send_view(
        service,
        io,
        &token,
        cursor,
        viewport,
        &mut view_state,
        screen_patches,
        caller_account.as_deref(),
    )
    .await
    {
        return;
    }

    // Presence starts here and ends whenever this session does. Views are
    // re-sent whenever program state changes for another reason (host events
    // are not broadcast as events).
    world.presence(participant_id, true).await;
    let _guard = PresenceGuard {
        world: world.clone(),
        participant: participant_id,
    };
    let mut views = world.watch_views();
    let mut pending_view_deadline = None;
    let mut pending_view_sequence = cursor;

    loop {
        let view_deadline = pending_view_deadline;
        tokio::select! {
            () = async {
                match view_deadline {
                    Some(deadline) => tokio::time::sleep_until(deadline).await,
                    None => std::future::pending::<()>().await,
                }
            } => {
                pending_view_deadline = None;
                if !send_view(
                    service,
                    io,
                    &token,
                    pending_view_sequence,
                    viewport,
                    &mut view_state,
                    screen_patches,
                    caller_account.as_deref(),
                )
                .await
                {
                    break;
                }
            },
            inbound = io.recv() => match inbound {
                Inbound::Text(text) => {
                    if !handle_client_frame(
                        hub,
                        service,
                        io,
                        &token,
                        &text,
                        &mut viewport,
                        cursor,
                        session_id,
                        device_input.as_ref(),
                        &mut view_state,
                        screen_patches,
                        &mut pending_view_deadline,
                        world_name,
                        documents_store.as_ref(),
                        caller_account.as_deref(),
                    ).await {
                        break;
                    }
                }
                Inbound::Oversized => {
                    if !send_error(service.frame_meter(), io, "world frame is too large").await { break; }
                }
                Inbound::Unsupported | Inbound::Bytes(_) => {
                    if !send_error(service.frame_meter(), io, "frames must be UTF-8 text").await { break; }
                }
                Inbound::Closed => break,
            },
            event = events.recv() => match event {
                Ok(event) => {
                    if let crate::world::WorldEventKind::ProgramInstalled { ref module_hash, .. } = event.kind {
                        if event.sequence > cursor {
                            pending_view_deadline = None;
                            let _ = views.borrow_and_update();
                            let Ok(snapshot) = world.snapshot(token.clone()).await else { break };
                            if !send_json(service.frame_meter(), io, &ServerFrame::Snapshot { snapshot: &snapshot }).await {
                                break;
                            }
                            cursor = event.sequence;
                            if !send_json(service.frame_meter(), io, &ServerFrame::ProgramChanged {
                                module_hash,
                                sequence: cursor,
                            }).await {
                                break;
                            }
                            view_state.reset();
                            if !send_view(
                                service,
                                io,
                                &token,
                                cursor,
                                viewport,
                                &mut view_state,
                                screen_patches,
                                caller_account.as_deref(),
                            )
                            .await
                            {
                                break;
                            }
                        }
                        continue;
                    }
                    if event.sequence <= cursor {
                        continue;
                    }
                    // Projecting the event re-validates the capability on every
                    // delivery, which is what disconnects a revoked
                    // participant, and applies what this viewer may see now.
                    let Ok(projected) = world.project_event(token.clone(), event.clone()).await else {
                        break;
                    };
                    // A withheld event still moves the cursor past it.
                    cursor = event.sequence;
                    let Some(shown) = projected else {
                        continue;
                    };
                    if !send_json(service.frame_meter(), io, &ServerFrame::Event { event: &shown }).await {
                        break;
                    }
                    // Agent profile (contract revision 11, #6300 section
                    // 4.2): a subscribed agent session also receives the
                    // event as a semantic diff — what changed in world
                    // terms, scoped to its subscription's event classes.
                    if let Some((class, change)) = semantic_event_change(&shown) {
                        if view_state.wants_event_diff(class) {
                            let diff_frame = ServerFrame::SemanticDiff {
                                sequence: shown.sequence,
                                view_revision: view_state.current_revision().unwrap_or(0),
                                base_view_revision: None,
                                changes: vec![change],
                                region: None,
                            };
                            if !send_json(service.frame_meter(), io, &diff_frame).await {
                                break;
                            }
                        }
                    }
                    pending_view_sequence = cursor;
                    pending_view_deadline.get_or_insert_with(|| tokio::time::Instant::now() + VIEW_COALESCE_WINDOW);
                }
                Err(broadcast::error::RecvError::Lagged(_)) => {
                    pending_view_deadline = None;
                    let Ok(snapshot) = world.snapshot(token.clone()).await else { break };
                    let _ = views.borrow_and_update();
                    if !send_json(service.frame_meter(), io, &ServerFrame::Snapshot { snapshot: &snapshot }).await {
                        break;
                    }
                    cursor = snapshot.current_sequence;
                    view_state.reset();
                    if !send_view(
                        service,
                        io,
                        &token,
                        cursor,
                        viewport,
                        &mut view_state,
                        screen_patches,
                        caller_account.as_deref(),
                    )
                    .await
                    {
                        break;
                    }
                }
                Err(broadcast::error::RecvError::Closed) => break,
            },
            changed = views.changed() => match changed {
                Ok(()) => {
                    let sequence = *views.borrow_and_update();
                    pending_view_sequence = sequence;
                    pending_view_deadline.get_or_insert_with(|| tokio::time::Instant::now() + VIEW_COALESCE_WINDOW);
                }
                Err(_) => break,
            },
            provider_request = provider_requests.recv() => match provider_request {
                Ok(frame) if frame.session == session_id => {
                    // F13.7 step 3: this frame is bound to this
                    // session — the only session that may receive it.
                    if !send_json(
                        service.frame_meter(),
                        io,
                        &ServerFrame::ProviderRequest {
                            nonce: &frame.nonce,
                            provider: &frame.provider,
                            args: frame.args.clone(),
                            deadline_ms: frame.deadline_ms,
                        },
                    )
                    .await
                    {
                        break;
                    }
                }
                Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => {}
            },
            revoked = revocations.recv() => match revoked {
                Ok(revoked_id) if revoked_id == participant_id => {
                    let _ = send_error(service.frame_meter(), io, "world capability revoked").await;
                    break;
                }
                Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {},
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    }
    // F13.7 step 3: a session that ends takes its provider offers
    // with it, and any request still bound to it completes as
    // disconnected — never re-routed to another client.
    world.shared_provider_broker().remove_session(session_id);
}

const USES_REFUSED: &str = "a delegation may not carry `uses`: a delegated grant has no use count, and the host's limit still applies";

/// Whether a delegation frame names `uses` anywhere in it. The field was
/// removed from delegations, and serde would ignore it, minting an unbounded
/// grant from a client that still sends it. Any depth is refused, so no
/// position hides the field.
pub(crate) fn delegation_names_uses(value: &serde_json::Value) -> bool {
    let delegating = matches!(
        value.get("type").and_then(serde_json::Value::as_str),
        Some("attenuate" | "delegate_to_friend")
    );
    delegating && names_uses(value)
}

pub(crate) fn names_uses(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::Object(map) => map
            .iter()
            .any(|(key, inner)| key == "uses" || names_uses(inner)),
        serde_json::Value::Array(items) => items.iter().any(names_uses),
        _ => false,
    }
}

/// The semantic reading of one projected world event (contract revision
/// 11, #6300 section 4.2): its subscribable class and the change object a
/// `semantic_diff` carries for it. The change describes what happened in
/// world terms, never the raw payload — an input event's bytes and a
/// system event's JSON stay out of the diff, and a program install's
/// seed is not a change field at all.
fn semantic_event_change(
    event: &crate::world::WorldEvent,
) -> Option<(&'static str, serde_json::Value)> {
    use crate::world::WorldEventKind;
    let participant_id = event.participant_id;
    match &event.kind {
        WorldEventKind::Chat(text) => Some((
            "chat_posted",
            serde_json::json!({"kind": "chat_posted", "participant_id": participant_id, "text": text}),
        )),
        WorldEventKind::Input(_) => Some((
            "input_applied",
            serde_json::json!({"kind": "input_applied", "participant_id": participant_id}),
        )),
        WorldEventKind::EntityInput { entity_ref, .. } => Some((
            "object_changed",
            serde_json::json!({"kind": "object_changed", "participant_id": participant_id, "entity_ref": entity_ref}),
        )),
        WorldEventKind::System { .. } => Some((
            "system_event",
            serde_json::json!({"kind": "system_event", "participant_id": participant_id}),
        )),
        WorldEventKind::ProgramInstalled { module_hash, .. } => Some((
            "program_changed",
            serde_json::json!({"kind": "program_changed", "participant_id": participant_id, "module_hash": module_hash}),
        )),
        WorldEventKind::Notification { text } => Some((
            "notification",
            serde_json::json!({"kind": "notification", "participant_id": participant_id, "text": text}),
        )),
    }
}

/// Required scope for a guest operation that may dispatch user code.
fn guest_work_scope(frame: &ClientFrame) -> Option<WorldScopes> {
    match frame {
        ClientFrame::Chat { .. } => Some(WorldScopes::CHAT),
        ClientFrame::Input { .. } | ClientFrame::Paste { .. } | ClientFrame::Pointer { .. } => {
            Some(WorldScopes::INPUT)
        }
        // Form results have an additional live effect grant checked inside
        // the actor; they remain on that existing boundary until it has a
        // side-effect-free preflight for the grant as well as JOIN.
        _ => None,
    }
}

/// Handle one frame from a joined participant. Returns `false` to end the session.
async fn handle_client_frame<I: SessionIo>(
    hub: &WorldHub,
    service: &WorldService,
    io: &mut I,
    token: &JoinCapability,
    text: &str,
    viewport: &mut Option<Viewport>,
    sequence: u64,
    session_id: SessionId,
    device_input: Option<&serde_json::Value>,
    view_state: &mut ViewRevisionState,
    screen_patches: bool,
    pending_view_deadline: &mut Option<tokio::time::Instant>,
    world_name: &str,
    documents_store: Option<&Store>,
    caller_account: Option<&str>,
) -> bool {
    let world = service.world();
    let Ok(value) = parse_json_without_duplicate_keys(text) else {
        return send_error(service.frame_meter(), io, "invalid world frame").await;
    };
    if delegation_names_uses(&value) {
        return send_error(service.frame_meter(), io, USES_REFUSED).await;
    }
    let Ok(frame) = serde_json::from_value::<ClientFrame>(value) else {
        return send_error(service.frame_meter(), io, "invalid world frame").await;
    };
    // Stale-decision gate (contract revision 11, #6300 section 4.3): an
    // agent input frame carrying `screen_revision` is applied only while
    // that revision is still this session's current screen revision. A
    // stale input is rejected before any dispatch — nothing is journaled
    // and no authority is exercised — with a `stale_decision` error, and
    // the current view follows so the agent can re-decide against fresh
    // state. Frames without the token are decided as before.
    let decided_against = match &frame {
        ClientFrame::Input {
            screen_revision, ..
        }
        | ClientFrame::Chat {
            screen_revision, ..
        }
        | ClientFrame::Paste {
            screen_revision, ..
        }
        | ClientFrame::FormResult {
            screen_revision, ..
        }
        | ClientFrame::Pointer {
            screen_revision, ..
        } => *screen_revision,
        _ => None,
    };
    if let Some(decided) = decided_against {
        if view_state.current_revision() != Some(decided) {
            let current = view_state
                .current_revision()
                .map_or_else(|| "none".to_owned(), |revision| revision.to_string());
            let message = format!(
                "stale decision: input was decided against screen revision {decided}, current is {current}"
            );
            if !send_json(
                service.frame_meter(),
                io,
                &ServerFrame::Error {
                    message: &message,
                    code: Some("stale_decision"),
                    retryable: None,
                },
            )
            .await
            {
                return false;
            }
            return send_view(
                service,
                io,
                token,
                sequence,
                *viewport,
                view_state,
                screen_patches,
                caller_account,
            )
            .await;
        }
    }
    if let Some(required) = guest_work_scope(&frame) {
        if world.authorize(token.clone(), required).await.is_err() {
            return send_error(service.frame_meter(), io, "join denied").await;
        }
        if hub.refresh_overload().actions.refuse_new_guest_work {
            return send_json(
                service.frame_meter(),
                io,
                &ServerFrame::Error {
                    message: "host capacity is temporarily saturated; retry this guest operation",
                    code: Some("capacity_overload"),
                    retryable: Some(true),
                },
            )
            .await;
        }
    }
    let result = match frame {
        ClientFrame::ScreenSubscribe {
            region,
            event_classes,
        } => {
            // Agent profile (contract revision 11, #6300 section 4.2):
            // record this session's subscription and echo it back with
            // the current screen revision. The subscription is
            // connection-local presentation context — nothing journals.
            if !view_state.agent_profile {
                return send_error(
                    service.frame_meter(),
                    io,
                    "screen_subscribe needs the agent profile: join with agent_profile",
                )
                .await;
            }
            if let Some(region) = region {
                let in_bounds = region.width >= 1
                    && region.height >= 1
                    && region.x < 500
                    && region.y < 200
                    && region.x.saturating_add(region.width) <= 500
                    && region.y.saturating_add(region.height) <= 200;
                if !in_bounds {
                    return send_error(
                        service.frame_meter(),
                        io,
                        "subscription region must fit the 500x200 screen: x+width <= 500, y+height <= 200, width and height at least 1",
                    )
                    .await;
                }
            }
            if region.is_none() && event_classes.is_none() {
                return send_error(
                    service.frame_meter(),
                    io,
                    "screen_subscribe needs a region and/or event_classes",
                )
                .await;
            }
            if let Some(classes) = &event_classes {
                if let Some(unknown) = classes
                    .iter()
                    .find(|named| !SEMANTIC_EVENT_CLASSES.contains(&named.as_str()))
                {
                    return send_error(
                        service.frame_meter(),
                        io,
                        &format!("unknown semantic event class `{unknown}`"),
                    )
                    .await;
                }
            }
            view_state.subscription = Some(ScreenSubscriptionState {
                region,
                event_classes: event_classes.clone(),
            });
            return send_json(
                service.frame_meter(),
                io,
                &ServerFrame::ScreenSubscription {
                    region,
                    event_classes,
                    view_revision: view_state.current_revision().unwrap_or(0),
                },
            )
            .await;
        }
        ClientFrame::ProviderOffer { providers } => {
            // F13.7 step 3: record what this session's shell can
            // serve. An offer enables nothing by itself — the broker
            // still runs the full policy order for every request.
            world
                .shared_provider_broker()
                .register_offer(session_id, providers);
            return true;
        }
        ClientFrame::ProviderReply {
            nonce,
            ok,
            result_hex,
            error,
        } => {
            // F13.7 step 3: hand the reply to the broker, which
            // accepts exactly one reply per nonce, only from the
            // bound session. A bad reply is never a session error.
            let broker = world.shared_provider_broker();
            match result_hex {
                Some(hex) => match crate::world::hex_decode(&hex) {
                    Some(bytes) => {
                        let _ = broker.accept_reply(session_id, &nonce, ok, Some(bytes), error);
                    }
                    None => broker.note_malformed_reply(session_id, &nonce),
                },
                None => {
                    let _ = broker.accept_reply(session_id, &nonce, ok, None, error);
                }
            }
            return true;
        }
        ClientFrame::Attenuate {
            name,
            scopes,
            expires_at,
        } => {
            let Some(scopes) = WorldScopes::from_names(scopes.iter().map(String::as_str)) else {
                return send_error(service.frame_meter(), io, "unknown scope").await;
            };
            let bounds = CapabilityBounds {
                expires_at,
                uses: None,
            };
            let result = world.attenuate(token.clone(), scopes, bounds, name).await;
            return send_delegation(service.frame_meter(), io, result).await;
        }
        ClientFrame::DelegateToFriend {
            friend,
            name,
            scopes,
            expires_at,
        } => {
            let Some(scopes) = WorldScopes::from_names(scopes.iter().map(String::as_str)) else {
                return send_error(service.frame_meter(), io, "unknown scope").await;
            };
            let bounds = CapabilityBounds {
                expires_at,
                uses: None,
            };
            let result = world
                .delegate_to_friend(token.clone(), friend, scopes, bounds, name)
                .await;
            return send_delegation(service.frame_meter(), io, result).await;
        }
        ClientFrame::FormResult {
            form_id,
            presentation_token,
            action,
            values,
            ..
        } => {
            let result = id_core::world_presentation::FormResult {
                form_id: form_id.clone(),
                presentation_token,
                action,
                values,
            };
            match world
                .submit_form_result_for_session(
                    token.clone(),
                    session_id,
                    caller_account.map(str::to_owned),
                    result,
                )
                .await
            {
                Ok(crate::world::FormSubmissionStatus::Accepted) => {
                    return send_json(
                        service.frame_meter(),
                        io,
                        &ServerFrame::FormResultStatus {
                            form_id: &form_id,
                            ok: true,
                            presentation_token: None,
                            error: None,
                            reason: None,
                        },
                    )
                    .await;
                }
                Ok(crate::world::FormSubmissionStatus::Rejected { presentation_token }) => {
                    return send_json(
                        service.frame_meter(),
                        io,
                        &ServerFrame::FormResultStatus {
                            form_id: &form_id,
                            ok: false,
                            presentation_token: Some(&presentation_token),
                            error: Some("bad_args"),
                            reason: Some("field_invalid"),
                        },
                    )
                    .await;
                }
                Ok(crate::world::FormSubmissionStatus::Unavailable { error, reason }) => {
                    return send_json(
                        service.frame_meter(),
                        io,
                        &ServerFrame::FormResultStatus {
                            form_id: &form_id,
                            ok: false,
                            presentation_token: None,
                            error: Some(error),
                            reason: Some(reason),
                        },
                    )
                    .await;
                }
                Err(error) => {
                    let message = format!("{error:#}");
                    return send_error(service.frame_meter(), io, &message).await;
                }
            }
        }
        ClientFrame::Chat { text, .. } => match world.chat(token.clone(), text).await {
            // The participant's own chat bucket refused the message
            // (#20616): answer with the structured refusal so a client
            // can tell its own rate limit from a rejected event or a
            // host-wide overload, and when a retry can succeed.
            Err(error) if error.is::<crate::abuse::RefusalError>() => {
                return send_chat_refusal(service.frame_meter(), io, &error).await;
            }
            other => other,
        },
        ClientFrame::Resize { width, height } => {
            if width == 0 || height == 0 || width > 500 || height > 200 {
                return send_error(
                    service.frame_meter(),
                    io,
                    "viewport dimensions must be width 1..=500 and height 1..=200",
                )
                .await;
            }
            // The clamp to the presentation maximum (120x50) is intentional,
            // not a validation gap: F14.2 (.opencode/plans/phase-14-close-out.md)
            // accepts viewports up to the transport bound (500x200) and clamps
            // them to MAX_SCREEN_WIDTH x MAX_SCREEN_HEIGHT for presentation
            // (#942 verdict). Do not narrow the accepted range to 120x50.
            let clamped_width = usize::from(width).min(crate::world_presentation::MAX_SCREEN_WIDTH);
            let clamped_height =
                usize::from(height).min(crate::world_presentation::MAX_SCREEN_HEIGHT);
            *viewport = Some(Viewport {
                width: clamped_width,
                height: clamped_height,
            });
            // The immediate viewport-specific view includes the latest state,
            // so it supersedes any coalesced redraw already pending.
            *pending_view_deadline = None;
            view_state.reset();
            return send_view(
                service,
                io,
                token,
                sequence,
                *viewport,
                view_state,
                screen_patches,
                caller_account,
            )
            .await;
        }
        ClientFrame::Paste { text, .. } => {
            let Ok(bytes) = normalize_paste(&text) else {
                return send_error(
                    service.frame_meter(),
                    io,
                    "paste must be at most 4096 UTF-8 bytes and contain no control characters",
                )
                .await;
            };
            world
                .input_from_session(
                    token.clone(),
                    bytes,
                    session_id,
                    device_input.cloned(),
                    caller_account.map(str::to_owned),
                )
                .await
        }
        ClientFrame::Input { data_hex, .. } => match decode_hex(&data_hex) {
            Some(data) => {
                world
                    .input_from_session(
                        token.clone(),
                        data,
                        session_id,
                        device_input.cloned(),
                        caller_account.map(str::to_owned),
                    )
                    .await
            }
            None => {
                return send_error(service.frame_meter(), io, "input data must be hexadecimal")
                    .await;
            }
        },
        ClientFrame::Pointer {
            event,
            environment,
            pointer_id,
            x,
            y,
            button,
            held_duration_ms,
            is_click,
            dx,
            dy,
            // The stale-decision token was checked before dispatch; it
            // is not part of the journaled input.
            ..
        } => {
            // #1831 slice S2 (input event model design, Decision 3):
            // activation events are journaled and replayed like
            // keyboard `Input`, in sequence order — the frame's
            // canonical JSON goes through the same input path, which
            // also namespaces the connection-local pointer_id with
            // this session's identity. `secondary_press` is a
            // per-environment extra: Android has no secondary button
            // (long_press is its equivalent), so it is refused with
            // the design's named reason — never silently dropped.
            if event == PointerEvent::SecondaryPress && environment == InputEnvironment::Android {
                let _ = send_json(
                    service.frame_meter(),
                    io,
                    &ServerFrame::InputRefused {
                        event: "secondary_press",
                        environment: Some(environment),
                        reason: InputRefusalReason::NoSecondaryButton,
                    },
                )
                .await;
                return true;
            }
            let mut encoded = serde_json::json!({
                "type": "pointer",
                "event": event,
                "environment": environment,
                "pointer_id": pointer_id,
                "x": x,
                "y": y,
            });
            if let Some(button) = button {
                encoded["button"] = serde_json::json!(button);
            }
            if let Some(held_duration_ms) = held_duration_ms {
                encoded["held_duration_ms"] = serde_json::json!(held_duration_ms);
            }
            if let Some(is_click) = is_click {
                encoded["is_click"] = serde_json::json!(is_click);
            }
            if let Some(dx) = dx {
                encoded["dx"] = serde_json::json!(dx);
            }
            if let Some(dy) = dy {
                encoded["dy"] = serde_json::json!(dy);
            }
            match serde_json::to_vec(&encoded) {
                Ok(bytes) => {
                    world
                        .input_from_session(
                            token.clone(),
                            bytes,
                            session_id,
                            device_input.cloned(),
                            caller_account.map(str::to_owned),
                        )
                        .await
                }
                Err(_) => {
                    return send_error(
                        service.frame_meter(),
                        io,
                        "pointer frame could not be encoded",
                    )
                    .await;
                }
            }
        }
        ClientFrame::Hover {
            event, environment, ..
        } => {
            // #1831 slice S2, Decision 3: hover is ephemeral —
            // connection-local presentation context, never journaled
            // and never seen by other sessions. Android producers
            // cannot produce it (the design's extras table), so it is
            // refused there with the named reason; elsewhere it is
            // accepted, and its presentation consumer is later S2 work.
            if environment == InputEnvironment::Android {
                let event_name = match event {
                    HoverEvent::HoverEnter => "hover_enter",
                    HoverEvent::HoverLeave => "hover_leave",
                    HoverEvent::HoverMove => "hover_move",
                };
                let _ = send_json(
                    service.frame_meter(),
                    io,
                    &ServerFrame::InputRefused {
                        event: event_name,
                        environment: Some(environment),
                        reason: InputRefusalReason::HoverUnsupported,
                    },
                )
                .await;
            }
            return true;
        }
        ClientFrame::Records { prefix, after, .. } => {
            // Authorized by the session's own capability.
            if let Err(message) = records_session(
                service.frame_meter(),
                world,
                io,
                token.clone(),
                prefix.as_deref(),
                after.as_deref(),
            )
            .await
            {
                return send_error(service.frame_meter(), io, message).await;
            }
            return true;
        }
        ClientFrame::SelectedRecords {
            ids,
            max_objects,
            max_bytes,
            request_id,
            ..
        } => {
            if let Err(message) = selected_records_session(
                service.frame_meter(),
                world,
                io,
                token.clone(),
                &ids,
                max_objects,
                max_bytes,
                request_id,
            )
            .await
            {
                return send_error(service.frame_meter(), io, message).await;
            }
            return true;
        }
        ClientFrame::Documents { prefix, after, .. } => {
            // Authorized by the session's own capability, like `records`.
            let store = documents_store.or(service.blobs.as_ref());
            if let Err(message) = documents_session(
                service.frame_meter(),
                world,
                io,
                token.clone(),
                store,
                prefix.as_deref(),
                after.as_deref(),
            )
            .await
            {
                return send_error(service.frame_meter(), io, message).await;
            }
            return true;
        }
        ClientFrame::Document { name, .. } => {
            let store = documents_store.or(service.blobs.as_ref());
            if let Err(message) = document_session(
                service.frame_meter(),
                world,
                io,
                token.clone(),
                store,
                &name,
            )
            .await
            {
                return send_error(service.frame_meter(), io, message).await;
            }
            return true;
        }
        ClientFrame::SetExecutionProfile {
            admin_token,
            profile,
        } => {
            match service
                .set_execution_profile(Some(&admin_token), profile)
                .await
            {
                Ok(update) => {
                    let _ = send_json(service.frame_meter(),
                        io,
                        &ServerFrame::ExecutionProfile {
                            update,
                            message: "profile saved; it applies on the next program install or process restart, not to the running instance",
                        },
                    )
                    .await;
                    audit_admin_frame(
                        world_name,
                        "SetExecutionProfile",
                        "accepted",
                        serde_json::json!({}),
                    );
                }
                Err(error) => {
                    audit_admin_frame(
                        world_name,
                        "SetExecutionProfile",
                        "refused",
                        serde_json::json!({}),
                    );
                    return send_error(service.frame_meter(), io, &format!("{error:#}")).await;
                }
            }
            return true;
        }
        ClientFrame::ExecutionProfileInfo { .. } => {
            match service.world().execution_profile().await {
                Ok(profile) => {
                    let _ = send_json(
                        service.frame_meter(),
                        io,
                        &ServerFrame::ExecutionProfile {
                            update: crate::world::ExecutionProfileUpdate {
                                requested: profile,
                                applies_on_next_program_install_or_process_restart: false,
                            },
                            message: "current persisted execution profile",
                        },
                    )
                    .await;
                }
                Err(error) => {
                    return send_error(service.frame_meter(), io, &format!("{error:#}")).await;
                }
            }
            return true;
        }
        ClientFrame::SetPresentationPolicy {
            admin_token,
            policy,
        } => {
            match service
                .set_presentation_policy(Some(&admin_token), policy)
                .await
            {
                Ok(policy) => {
                    let _ = send_json(
                        service.frame_meter(),
                        io,
                        &ServerFrame::PresentationPolicy {
                            policy,
                            message: PRESENTATION_POLICY_SAVED,
                        },
                    )
                    .await;
                    audit_admin_frame(
                        world_name,
                        "SetPresentationPolicy",
                        "accepted",
                        serde_json::json!({}),
                    );
                }
                Err(error) => {
                    audit_admin_frame(
                        world_name,
                        "SetPresentationPolicy",
                        "refused",
                        serde_json::json!({}),
                    );
                    return send_error(service.frame_meter(), io, &format!("{error:#}")).await;
                }
            }
            return true;
        }
        ClientFrame::PresentationPolicyInfo {} => {
            match service.presentation_policy().await {
                Ok(policy) => {
                    let _ = send_json(
                        service.frame_meter(),
                        io,
                        &ServerFrame::PresentationPolicy {
                            policy,
                            message: PRESENTATION_POLICY_CURRENT,
                        },
                    )
                    .await;
                }
                Err(error) => {
                    return send_error(service.frame_meter(), io, &format!("{error:#}")).await;
                }
            }
            return true;
        }
        ClientFrame::RecordsTicket { .. } => {
            if let Err(message) = records_ticket_session(service, io).await {
                return send_error(service.frame_meter(), io, message).await;
            }
            return true;
        }
        // Authorized by the session's own capability, like `records`; the
        // shell contract lists `info` in the joined phase (`/stats`).
        ClientFrame::Info { .. } => {
            let Ok(snapshot) = world.snapshot(token.clone()).await else {
                return send_error(service.frame_meter(), io, "join denied").await;
            };
            return send_json(
                service.frame_meter(),
                io,
                &ServerFrame::ModuleInfo {
                    world_id: snapshot.world_id,
                    active_module_hash: snapshot.active_module_hash,
                    active_module_provenance: snapshot.active_module_provenance,
                    current_sequence: snapshot.current_sequence,
                },
            )
            .await;
        }
        // Like `info`, the joined phase may read the world's metrics with
        // the session's own capability — gated on a snapshot with the
        // session token first, so a revoked participant is refused here
        // even when this frame wins the race against the revocation
        // broadcast (#1506).
        ClientFrame::Metrics { .. } => {
            if world.snapshot(token.clone()).await.is_err() {
                return send_error(service.frame_meter(), io, "join denied").await;
            }
            match world.metrics().await {
                Ok(mut metrics) => {
                    metrics.host_capacity = Some(hub.capacity_metrics());
                    metrics.overload = Some(hub.overload_report());
                    return send_json(service.frame_meter(), io, &ServerFrame::Metrics { metrics })
                        .await;
                }
                Err(error) => {
                    return send_error(service.frame_meter(), io, &format!("{error:#}")).await;
                }
            }
        }
        ClientFrame::Caps { .. } => {
            // Same capability gate as the query phase (#1506): the
            // session token must still name a live participant.
            if world.participant_id(token.clone()).await.is_err() {
                return send_error(service.frame_meter(), io, "join denied").await;
            }
            match service.world().caps_report().await {
                Ok(report) => {
                    let _ =
                        send_json(service.frame_meter(), io, &ServerFrame::Caps { report }).await;
                }
                Err(_) => {
                    return send_error(service.frame_meter(), io, "capability report unavailable")
                        .await;
                }
            }
            return true;
        }
        ClientFrame::UpdateCaps {
            admin_token,
            grant,
            revoke,
        } => {
            match service.authorize_admin(Some(&admin_token)) {
                Ok(()) => match service.world().update_caps(grant, revoke).await {
                    Ok(report) => {
                        let _ = send_json(service.frame_meter(), io, &ServerFrame::Caps { report })
                            .await;
                    }
                    Err(error) => {
                        return send_error(service.frame_meter(), io, &format!("{error:#}")).await;
                    }
                },
                Err(_) => {
                    return send_error(service.frame_meter(), io, "admin denied").await;
                }
            }
            return true;
        }
        ClientFrame::SetCapsCeiling {
            admin_token,
            ceiling,
        } => {
            match service.set_caps_ceiling(Some(&admin_token), ceiling).await {
                Ok(report) => {
                    let _ = send_json(
                        service.frame_meter(),
                        io,
                        &ServerFrame::CapsCeiling {
                            report,
                            message: CAPS_CEILING_NOTICE,
                        },
                    )
                    .await;
                }
                Err(error) => {
                    return send_error(service.frame_meter(), io, &format!("{error:#}")).await;
                }
            }
            return true;
        }
        ClientFrame::SetSchedule {
            admin_token,
            id,
            at_ms,
        } => {
            match service.set_schedule(Some(&admin_token), id, at_ms).await {
                Ok(schedules) => {
                    let _ = send_json(
                        service.frame_meter(),
                        io,
                        &ServerFrame::Schedules { schedules },
                    )
                    .await;
                }
                Err(error) => {
                    return send_error(service.frame_meter(), io, &format!("{error:#}")).await;
                }
            }
            return true;
        }
        ClientFrame::CancelSchedule { admin_token, id } => {
            match service.cancel_schedule(Some(&admin_token), id).await {
                Ok(schedules) => {
                    let _ = send_json(
                        service.frame_meter(),
                        io,
                        &ServerFrame::Schedules { schedules },
                    )
                    .await;
                }
                Err(error) => {
                    return send_error(service.frame_meter(), io, &format!("{error:#}")).await;
                }
            }
            return true;
        }
        ClientFrame::WorldState { admin_token, .. } => {
            let admin_ok = admin_token
                .as_deref()
                .is_some_and(|token| service.authorize_admin(Some(token)).is_ok());
            // The session's own capability authorizes the read, like `info`;
            // only a valid admin token in the frame unlocks the seed (#240).
            match world.manifest_state().await {
                Ok((seed, schedules)) => {
                    return send_json(
                        service.frame_meter(),
                        io,
                        &ServerFrame::WorldState {
                            seed: admin_ok.then_some(seed),
                            schedules,
                        },
                    )
                    .await;
                }
                Err(error) => {
                    return send_error(service.frame_meter(), io, &format!("{error:#}")).await;
                }
            }
        }
        ClientFrame::InstallBegin {
            admin_token,
            total_bytes,
            module_hash,
            signature,
            seed,
        } => {
            // A joined session installs on its capability's authority
            // (design #835 phase 3). An admin token here is mixed
            // credentials — the frame must choose one authority — and
            // is refused before any scope check, so the refusal cannot
            // be read as a statement about either credential.
            if admin_token.is_some() {
                audit_admin_frame(world_name, "InstallBegin", "refused", serde_json::json!({}));
                return send_error(
                    service.frame_meter(),
                    io,
                    "install_begin in a joined session must omit the admin token",
                )
                .await;
            }
            return install_module_session_joined(
                service,
                io,
                token,
                total_bytes,
                module_hash.as_deref(),
                signature.as_ref(),
                seed,
            )
            .await;
        }
        ClientFrame::InstallChunk { .. } | ClientFrame::InstallEnd => {
            return send_error(service.frame_meter(), io, "no module upload in progress").await;
        }
        ClientFrame::Revoke { participant_id } => {
            // The early scope check classifies a certain denial with
            // the stable wire code; `revoke_authorized` re-checks
            // inside the actor at the effect boundary and derives the
            // audit actor from the capability, never from this frame.
            // A denial the command itself returns — the capability
            // expired, or a revocation landed, after the early check —
            // is classified from the command's own error and carries
            // the same code.
            if world
                .authorize(token.clone(), WorldScopes::MODERATOR)
                .await
                .is_err()
            {
                return send_error_with_code(
                    service.frame_meter(),
                    io,
                    Some(ACTOR_DENIED),
                    "revoke denied",
                )
                .await;
            }
            match world.revoke_authorized(token.clone(), participant_id).await {
                Ok(revoked) => {
                    return send_json(
                        service.frame_meter(),
                        io,
                        &ServerFrame::Revoked {
                            participant_id,
                            revoked,
                        },
                    )
                    .await;
                }
                Err(error) if crate::world::is_capability_denied(&error) => {
                    return send_error_with_code(
                        service.frame_meter(),
                        io,
                        Some(ACTOR_DENIED),
                        "revoke denied",
                    )
                    .await;
                }
                Err(error) => {
                    // The in-memory revocation stands (fail-closed);
                    // what failed is the audited success, so the reply
                    // is a failure, never a `Revoked` frame.
                    return send_error(
                        service.frame_meter(),
                        io,
                        &format!("revoke failed: {error:#}"),
                    )
                    .await;
                }
            }
        }
        ClientFrame::Hover { .. } => {
            // #1831 slice S2: hover is ephemeral presentation context,
            // like resize without a consumer — the host has no hover
            // consumer yet, so it is accepted and dropped by design:
            // never journaled, never answered.
            return true;
        }
        ClientFrame::Pointer {
            event, environment, ..
        } => {
            // #1831 slice S2 landed the pointer contract frames
            // (revision 10) ahead of the host's pointer routing, which
            // left these matches non-exhaustive and the crate not
            // compiling. Until the manifest-declared routing lands, a
            // pointer event is refused explicitly with the design's
            // `input_refused` answer — an input event is never silently
            // dropped (contract `features.input_events`).
            let event_name = match event {
                PointerEvent::Press => "press",
                PointerEvent::Release => "release",
                PointerEvent::Cancel => "cancel",
                PointerEvent::DragMove => "drag_move",
                PointerEvent::Scroll => "scroll",
                PointerEvent::LongPress => "long_press",
                PointerEvent::SecondaryPress => "secondary_press",
            };
            return send_json(
                service.frame_meter(),
                io,
                &ServerFrame::InputRefused {
                    event: event_name,
                    environment: Some(environment),
                    reason: InputRefusalReason::UnknownOrUnsupportedEvent,
                },
            )
            .await;
        }
        ClientFrame::Join { .. }
        | ClientFrame::Invite { .. }
        | ClientFrame::Directory { .. }
        | ClientFrame::ListWorlds { .. }
        | ClientFrame::CreateWorld { .. }
        | ClientFrame::SetIsolation { .. }
        | ClientFrame::SetCrossWorldWrite { .. }
        | ClientFrame::ForceCrossWorldWrite { .. }
        | ClientFrame::SetFileScope { .. }
        | ClientFrame::SetWorldLock { .. }
        | ClientFrame::ClearWorldLock { .. }
        | ClientFrame::GetWorldLocks { .. }
        | ClientFrame::TestWorldLock { .. }
        | ClientFrame::AddTag { .. }
        | ClientFrame::RemoveTag { .. }
        | ClientFrame::Compile { .. }
        | ClientFrame::DownloadModule { .. }
        | ClientFrame::DownloadModuleAdmin { .. }
        | ClientFrame::EventHistoryAdmin { .. }
        | ClientFrame::DiscoverUpdates { .. }
        | ClientFrame::ApplyUpdate { .. } => {
            if frame_admin_token(&frame).is_some() {
                audit_admin_frame(
                    world_name,
                    admin_frame_name(&frame),
                    "refused",
                    serde_json::json!({"reason": "already_joined"}),
                );
            }
            return send_error(service.frame_meter(), io, "already joined").await;
        }
    };
    // Accepted events reach everyone, including the sender, through the
    // broadcast branch, so only rejections are answered directly. A
    // read-only replica names its mode: the refusal is the replica, not the
    // spectator's capability.
    if result.is_ok() {
        return true;
    }
    if service.world().is_read_only() {
        return send_error(
            service.frame_meter(),
            io,
            "world is read-only (replica); local mutations are refused",
        )
        .await;
    }
    send_error(service.frame_meter(), io, "world event rejected").await
}

/// Serialize and send one server frame, metering its bytes into the
/// world's host metrics (F11.7 frame bytes).
async fn send_json<I: SessionIo>(meter: &WorldMetrics, io: &mut I, frame: &impl Serialize) -> bool {
    match serde_json::to_string(frame) {
        Ok(encoded) if encoded.len() <= MAX_FRAME_BYTES => {
            let bytes = encoded.len() as u64;
            let session_queue = io.outbound_metrics();
            let session_ticket = session_queue.as_ref().map(|metrics| metrics.enqueue(bytes));
            let world_queue = meter.outbound_metrics();
            let world_ticket = world_queue.enqueue(bytes);
            let sent = io.send(encoded).await;
            if sent {
                meter.add_frame_bytes(bytes);
                world_queue.deliver(world_ticket);
                if let (Some(metrics), Some(ticket)) = (session_queue, session_ticket) {
                    metrics.deliver(ticket);
                }
            } else {
                world_queue.refuse(world_ticket);
                if let (Some(metrics), Some(ticket)) = (session_queue, session_ticket) {
                    metrics.refuse(ticket);
                }
            }
            sent
        }
        _ => false,
    }
}

/// Send one already-encoded binary frame, metered like [`send_json`].
async fn send_binary<I: SessionIo>(meter: &WorldMetrics, io: &mut I, frame: Vec<u8>) -> bool {
    if frame.len() > MAX_FRAME_BYTES {
        return false;
    }
    let bytes = frame.len() as u64;
    let session_queue = io.outbound_metrics();
    let session_ticket = session_queue.as_ref().map(|metrics| metrics.enqueue(bytes));
    let world_queue = meter.outbound_metrics();
    let world_ticket = world_queue.enqueue(bytes);
    let sent = io.send_bytes(frame).await;
    if sent {
        meter.add_frame_bytes(bytes);
        world_queue.deliver(world_ticket);
        if let (Some(metrics), Some(ticket)) = (session_queue, session_ticket) {
            metrics.deliver(ticket);
        }
    } else {
        world_queue.refuse(world_ticket);
        if let (Some(metrics), Some(ticket)) = (session_queue, session_ticket) {
            metrics.refuse(ticket);
        }
    }
    sent
}

/// Answer a chat the participant's abuse bucket refused (#20616) with
/// code `rate_limited`, the refusal's reason and retry delay in the
/// message, and `retryable` set when the refusal offers a retry.
async fn send_chat_refusal<I: SessionIo>(
    meter: &WorldMetrics,
    io: &mut I,
    error: &anyhow::Error,
) -> bool {
    let retryable = error
        .downcast_ref::<crate::abuse::RefusalError>()
        .map(|refusal| refusal.0.retry_after_ms.is_some());
    let message = format!("chat {error}");
    send_json(
        meter,
        io,
        &ServerFrame::Error {
            message: &message,
            code: Some("rate_limited"),
            retryable,
        },
    )
    .await
}

async fn send_error<I: SessionIo>(meter: &WorldMetrics, io: &mut I, message: &str) -> bool {
    send_error_with_code(meter, io, None, message).await
}

/// An error frame carrying a stable denial `code` (design #835 §5).
/// Existing errors pass `None`, so their serialized shape is unchanged.
async fn send_error_with_code<I: SessionIo>(
    meter: &WorldMetrics,
    io: &mut I,
    code: Option<&str>,
    message: &str,
) -> bool {
    send_json(
        meter,
        io,
        &ServerFrame::Error {
            message,
            code,
            retryable: None,
        },
    )
    .await
}

async fn send_delegation<I: SessionIo>(
    meter: &WorldMetrics,
    io: &mut I,
    result: anyhow::Result<(Participant, JoinCapability)>,
) -> bool {
    match result {
        Ok((participant, capability)) => {
            let delegated = InviteResponse {
                capability: capability.expose().to_owned(),
                participant_id: participant.id,
                display_name: participant.display_name,
            };
            send_json(meter, io, &ServerFrame::Invite(&delegated)).await
        }
        Err(_) => send_error(meter, io, "delegation denied").await,
    }
}

pub(crate) fn enqueue_all(
    queue: &mut crate::envelope_outbox::Outbox,
    outbound: Vec<crate::directory_view::Outbound>,
) -> anyhow::Result<Vec<String>> {
    queue.enqueue_many(
        outbound
            .into_iter()
            .map(|crate::directory_view::Outbound { target, payload }| (target, payload))
            .collect(),
    )
}

pub(crate) fn withdraw_all(queue: &mut crate::envelope_outbox::Outbox, keys: &[String]) {
    for key in keys {
        if let Err(withdrawn) = queue.withdraw(key) {
            tracing::error!("{key} stays queued though its change was refused: {withdrawn:#}");
        }
    }
}
