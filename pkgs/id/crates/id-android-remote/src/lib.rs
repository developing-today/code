//! Android remote-drive transport bridge for issue #1831.
//!
//! The bridge speaks the existing `/id-world/1` shell session protocol and
//! stays a client: it never starts a world host or listener.
//!
//! Exported submodules:
//! - [`android_input`]: native Android input conversion and bounded
//!   session queue.
//! - [`resume`]: bounded resume after a relay drop (`#26044`).
//! - [`text_input`]: typed text, keys, and the cell grid from the
//!   Android shell (`#29615`).
//! - [`styled`]: screen surface colors and bold for the Android shell
//!   (`#29663`).
//! - [`form`]: answering presented forms from the Android shell
//!   (`#29878`).
//! - [`chat`]: world chatroom panel frames and recent chat log for the
//!   Android shell (`#30232`).

/// Native Android input conversion and bounded session queue.
pub mod android_input;

/// Bounded resume after a relay drop (#26044).
pub mod resume;

/// Typed text, keys and the cell grid from the Android shell (#29615).
pub mod text_input;

/// Screen surface colors and bold for the Android shell (#29663).
pub mod styled;

/// Answering presented forms from the Android shell (#29878).
pub mod form;

/// World chat for the Android shell (#30232).
pub mod chat;

/// A joined world's records for the Android shell (#30665).
pub mod records;

/// A joined world's documents for the Android shell (#30953).
pub mod documents;

/// The phone as a capability provider, v1: `client.notify` (#31492).
pub mod provider;

/// Small blobs put into a joined world (#32029).
pub mod blobs;

/// A host's public world directory, read before joining (#32081).
pub mod directory;

/// Sharing a joined world with a friend (#32141).
pub mod share;

/// The phone answers `client.file.read` from a folder the user picks (#32203).
pub mod file_read;

pub use resume::{
    RESUME_BACKOFF, ResumeExhausted, SessionDropped, is_session_drop, resume_with_backoff,
};

use std::{net::SocketAddr, time::Duration};

use anyhow::{Context, Result, bail, ensure};
use id_core::world_presentation::{ScreenPatch, ScreenSurface, WorldSurface};
use id_worlds::{
    shell_contract::{Phase, ShellContract},
    world_net::{HostFrame, WorldClient},
    world_session::AndroidGestureOutput,
};
use iroh::endpoint::presets;
use iroh::{Endpoint, EndpointAddr, EndpointId, TransportAddr};
use serde::Serialize;
use serde_json::{Value, json};

/// The module the host reports active before the join, which the join
/// names so admission binds to it (#19253).
///
/// The bridge echoes what the host reported; it does not verify the
/// release signature itself (the web shell's release proof does that).
/// What it buys is that an install landing between `info` and `join`
/// refuses the join instead of attaching to a module never reported.
#[derive(Debug, Default, PartialEq, Eq)]
struct ActiveModule {
    module_hash: Option<String>,
    /// SHA-256 of the signed release manifest, present only for a
    /// module installed from a program bundle that carries one.
    release_identity: Option<String>,
}

impl ActiveModule {
    fn from_module_info(frame: &Value) -> Self {
        let module_hash = frame
            .get("active_module_hash")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let provenance = &frame["active_module_provenance"];
        let release_identity = (provenance["origin"] == "bundle")
            .then(|| provenance["build"]["release_manifest"].as_str())
            .flatten()
            .map(id_worlds::program_bundle::release_manifest_identity);
        Self {
            module_hash,
            release_identity,
        }
    }
}

/// Maximum time the initial join waits for a complete host view.
pub const INITIAL_VIEW_TIMEOUT: Duration = Duration::from_secs(30);

/// Click threshold in milliseconds for a relayed tap: a stationary
/// release held for less than this is classified a click. This is the
/// `GestureTranslator` click threshold from the input event model
/// design (Decision 2, `world_session::gesture::CLICK_THRESHOLD_MS`),
/// mirrored here because the translator itself is crate-private to
/// `id-worlds`; the wire frames below are exactly the frames it emits
/// for a tap (a `press` frame, then a `release` frame whose
/// `is_click` classification the app derives the click from).
pub const TAP_CLICK_THRESHOLD_MS: u64 = 250;

/// Build the accepted `pointer` frames one Android tap produces
/// (#1831 slice S3c): a primary-pointer `press` at the tapped surface
/// cell, then a `release` at the same cell carrying the measured
/// hold time, the primary button, and the click classification
/// (`held_duration_ms < TAP_CLICK_THRESHOLD_MS`, matching the
/// `GestureTranslator` tap mapping — a tap never moves, so the
/// translator's not-moved condition always holds).
///
/// Coordinates are surface cells, never device pixels: the shell
/// maps pixels to cells at its edge, per the design. The frames are
/// validated against the embedded shell contract by
/// [`RemoteWorldSession::send_tap`] before they reach the wire; the
/// shell contract is the oracle for their shape.
pub fn tap_pointer_frames(x: u16, y: u16, held_duration_ms: u64) -> Vec<Value> {
    vec![
        json!({
            "type": "pointer",
            "event": "press",
            "environment": "android",
            "pointer_id": 0,
            "x": x,
            "y": y,
        }),
        json!({
            "type": "pointer",
            "event": "release",
            "environment": "android",
            "pointer_id": 0,
            "x": x,
            "y": y,
            "button": "primary",
            "held_duration_ms": held_duration_ms,
            "is_click": held_duration_ms < TAP_CLICK_THRESHOLD_MS,
        }),
    ]
}

/// Validate one client frame against the embedded shell contract
/// in the joined phase (the only phase a joined session sends in),
/// returning its contract frame kind. The shell contract is the
/// oracle: a frame it rejects is never sent.
///
/// # Errors
///
/// Returns an error naming the contract violation for a malformed
/// or unaccepted frame.
pub fn check_client_frame(frame: &Value) -> Result<String> {
    let contract = ShellContract::embedded().map_err(anyhow::Error::msg)?;
    contract
        .check_client_frame(frame, Phase::Joined)
        .map(str::to_owned)
        .map_err(anyhow::Error::msg)
}

/// Bind a client endpoint with Iroh's standard relay and address lookup.
///
/// The endpoint receives a fresh ephemeral transport identity for this
/// proof-of-concept session; the user's join capability remains the only
/// world authorization.
pub async fn bind_public_client_endpoint() -> Result<Endpoint> {
    Endpoint::builder(presets::N0)
        .bind()
        .await
        .context("bind public Iroh client endpoint")
}

/// The newest host view received by the Android remote-drive client.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RemoteView {
    /// Durable world sequence reflected by this view.
    pub sequence: u64,
    /// Plain-text screen projection supplied by the host.
    pub data: String,
    /// Optional versioned screen or presentation surface from the host.
    pub surface: Option<Value>,
}

/// A host refusal of one input, not a failure of the session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteInputRefusal {
    /// The refused event, as named by the shared shell contract.
    pub event: String,
    /// The host's named refusal reason.
    pub reason: String,
}

impl std::fmt::Display for RemoteInputRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} refused: {}", self.event, self.reason)
    }
}

/// A contract-validated update the Android shell can display.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RemoteSessionUpdate {
    /// A new host view.
    View(RemoteView),
    /// One input was refused; the session remains usable.
    InputRefused(RemoteInputRefusal),
    /// The host's reply to a `form_result` the session sent (#29878).
    FormStatus(form::FormStatus),
    /// A committed world event (#30232), as the contract-checked `event`
    /// frame; the shell folds chat from it with [`chat::ChatLog`].
    Event(Value),
    /// The host's `records` reply to a query the session sent (#30665),
    /// as the contract-checked frame; [`records::records_page`] reads it.
    Records(Value),
    /// The host's `documents` reply to a listing the session sent
    /// (#30953); [`documents::documents_page`] reads it.
    Documents(Value),
    /// The host's `document` reply to a read the session sent (#30953);
    /// [`documents::document_text`] reads it.
    Document(Value),
    /// The host asks the phone to run a client provider (#31492), as the
    /// contract-checked `provider_request` frame;
    /// [`provider::NotifyProvider::answer`] answers it.
    ProviderRequest(Value),
    /// The host stored a blob the session put (#32029).
    BlobStored(blobs::BlobReceipt),
    /// The host minted a capability the session shared (#32141).
    Shared(share::SharedCapability),
}

/// Parse a server frame into a displayable session update.
///
/// # Errors
///
/// Returns the same contract and session errors as [`parse_view_frame`].
pub fn parse_session_update(frame: &Value) -> Result<Option<RemoteSessionUpdate>> {
    let contract = ShellContract::embedded().map_err(anyhow::Error::msg)?;
    let kind = contract
        .check_server_frame(frame)
        .map_err(anyhow::Error::msg)?;
    if kind == "input_refused" {
        return Ok(Some(RemoteSessionUpdate::InputRefused(
            RemoteInputRefusal {
                event: frame["event"]
                    .as_str()
                    .context("host refusal has no event")?
                    .to_owned(),
                reason: frame["reason"]
                    .as_str()
                    .context("host refusal has no reason")?
                    .to_owned(),
            },
        )));
    }
    if kind == "event" {
        return Ok(Some(RemoteSessionUpdate::Event(frame.clone())));
    }
    if kind == "records" {
        return Ok(Some(RemoteSessionUpdate::Records(frame.clone())));
    }
    if kind == "documents" {
        return Ok(Some(RemoteSessionUpdate::Documents(frame.clone())));
    }
    if kind == "document" {
        return Ok(Some(RemoteSessionUpdate::Document(frame.clone())));
    }
    if kind == "invite" {
        return Ok(Some(RemoteSessionUpdate::Shared(share::shared_capability(
            frame,
        )?)));
    }
    if kind == "blob_stored" {
        return Ok(Some(RemoteSessionUpdate::BlobStored(blobs::blob_receipt(
            frame,
        )?)));
    }
    if kind == "provider_request" {
        return Ok(Some(RemoteSessionUpdate::ProviderRequest(frame.clone())));
    }
    if kind == "error"
        && let Some(refusal) = nonfatal_error(frame)
    {
        return Ok(Some(RemoteSessionUpdate::InputRefused(refusal)));
    }
    if kind == "form_result_status" {
        return Ok(Some(RemoteSessionUpdate::FormStatus(
            form::FormStatus::from_frame(frame)?,
        )));
    }
    Ok(parse_view_frame_with_kind(frame, kind)?.map(RemoteSessionUpdate::View))
}

/// An `error` frame that refuses one request while the session goes on,
/// as the refusal the shell shows; `None` for an error that ends the
/// session.
///
/// - `rate_limited`: the participant's chat bucket refused a message
///   (#30232).
/// - `records_fetch_failed`: one records query failed (#30665).
/// - `documents_fetch_failed`, `document_fetch_failed`: one listing or
///   read failed (#30953).
/// - `blob_put_failed`: the world refused one blob (#32029).
/// - `delegation_failed`: the world refused one share (#32141).
/// - any error the host marks `retryable` (#30225), such as a saturated
///   host's `capacity_overload`: a later retry can succeed.
fn nonfatal_error(frame: &Value) -> Option<RemoteInputRefusal> {
    let code = frame.get("code").and_then(Value::as_str);
    let retryable = frame.get("retryable").and_then(Value::as_bool) == Some(true);
    let event = match code {
        Some("rate_limited") => "chat",
        Some("records_fetch_failed") => "records",
        Some("documents_fetch_failed") => "documents",
        Some("document_fetch_failed") => "document",
        Some("blob_put_failed") => "blob_put",
        Some("delegation_failed") => "share",
        _ if retryable => "request",
        _ => return None,
    };
    // A document refusal says why in the shell's own words ("document
    // not found"); the code alone tells the reader nothing more than the
    // event does (#30953).
    let message = frame
        .get("message")
        .and_then(Value::as_str)
        .filter(|message| {
            matches!(event, "documents" | "document" | "blob_put" | "share")
                && !message.trim().is_empty()
                && message.chars().count() <= 120
                && !message.chars().any(char::is_control)
        });
    Some(RemoteInputRefusal {
        event: event.to_owned(),
        reason: message.or(code).unwrap_or("retry_later").to_owned(),
    })
}

/// The value a recorded join frame carries in place of the real join
/// capability (#18570): a capability is a secret, so a recording made
/// for the shell conformance suite redacts it. The frame's shape —
/// the only thing the suite checks — is the one `join_world_session`
/// actually sent.
pub const RECORDED_CAPABILITY_PLACEHOLDER: &str = "recorded-capability";

/// A connected `/id-world/1` client stream that can read subsequent views.
///
/// Every frame the session sends or receives is recorded in shell
/// suite transcript shape (`{"from": "client"|"server", "frame": …}`),
/// so a session driven through [`join_world_session`] can be replayed
/// against the shell conformance suite (#18570). The recording is the
/// app's actual join and view path, not a hand-written transcript.
#[derive(Debug)]
pub struct RemoteWorldSession {
    client: WorldClient,
    recorded: Vec<Value>,
    /// The history position the session has applied (#31398): a
    /// snapshot's `current_sequence`, then each event's and view's
    /// `sequence`, whichever is highest.
    last_sequence: Option<u64>,
    /// The resume token the host issued with the last view, if any.
    resume_token: Option<String>,
    /// Whether the join resumed from a [`ResumePoint`] without a fresh
    /// snapshot (#31398).
    resumed: bool,
    /// The last full screen the session applied and its view revision
    /// (#31584): the base the host's next screen patch builds on.
    screen: Option<(u64, ScreenSurface)>,
    /// How many screen patches arrived as binary MessagePack frames
    /// (#32055).
    binary_patches: u64,
}

/// Where a dropped session left off (#31398): the last applied sequence
/// and the last view's resume token, presented by the rejoin as `after`
/// and `resume_token` so the host replays only the missed events.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResumePoint {
    /// The last world-event sequence the session applied.
    pub after: u64,
    /// The resume token of the last view, when the host issued one.
    pub resume_token: Option<String>,
    /// The screen the session held and its view revision (#31584), so a
    /// resumed join's catch-up patch has its base.
    pub screen: Option<(u64, ScreenSurface)>,
}

impl RemoteWorldSession {
    /// Wait for and return the next contract-validated host view.
    ///
    /// Non-view session frames are consumed while waiting. Connection closure
    /// and host refusals are explicit errors.
    /// Send one accepted `pointer` frame through this session.
    ///
    /// The frame is validated against the embedded shell contract
    /// first and refused locally when the contract rejects it, so a
    /// malformed producer frame never reaches the host. A host that
    /// cannot accept the event (for example an app that did not
    /// declare pointer input in its manifest) answers with an
    /// explicit `input_refused` frame — an input event is never
    /// silently dropped.
    ///
    /// # Errors
    ///
    /// Returns a contract error for an unaccepted frame, or a
    /// transport error when the stream is closed.
    pub async fn send_pointer_frame(&mut self, frame: &Value) -> Result<()> {
        let kind = check_client_frame(frame)?;
        if kind != "pointer" {
            bail!("only pointer frames are relayed here, got a {kind} frame");
        }
        self.client
            .send_json(frame)
            .await
            .context(SessionDropped::Send)?;
        self.record("client", frame);
        Ok(())
    }

    /// Send one typed-text, key or grid frame (#29615): a `paste`,
    /// `input` or `resize` frame built by [`text_input`], checked
    /// against the embedded shell contract again here.
    ///
    /// # Errors
    ///
    /// Returns a contract error for any other or unaccepted frame, or a
    /// [`SessionDropped::Send`] transport error when the stream is closed.
    pub async fn send_text_input_frame(&mut self, frame: &Value) -> Result<()> {
        let kind = check_client_frame(frame)?;
        if !matches!(kind.as_str(), "paste" | "input" | "resize") {
            bail!("only paste, input and resize frames are relayed here, got a {kind} frame");
        }
        self.client
            .send_json(frame)
            .await
            .context(SessionDropped::Send)?;
        self.record("client", frame);
        Ok(())
    }

    /// Send one frame the Android app queued: a typed-text, key or grid
    /// frame (as [`Self::send_text_input_frame`]), a form answer built
    /// by [`form::form_result_frame`] (#29878) or a chat line built by
    /// [`chat::chat_frame`] (#30232), checked against the
    /// embedded shell contract again here. Returns the frame's kind.
    ///
    /// # Errors
    ///
    /// Returns a contract error for any other or unaccepted frame, or a
    /// [`SessionDropped::Send`] transport error when the stream is closed.
    pub async fn send_queued_frame(&mut self, frame: &Value) -> Result<String> {
        let kind = check_client_frame(frame)?;
        if !matches!(
            kind.as_str(),
            "paste" | "input" | "resize" | "form_result" | "chat"
        ) {
            bail!(
                "only paste, input, resize, form_result and chat frames are relayed here, got a {kind} frame"
            );
        }
        self.client
            .send_json(frame)
            .await
            .context(SessionDropped::Send)?;
        self.record("client", frame);
        Ok(kind)
    }

    /// Share the joined world with a friend (#32141): the `attenuate` built
    /// by [`share::share_frame`]. The minted capability arrives as
    /// [`RemoteSessionUpdate::Shared`]; a refusal as an
    /// [`RemoteSessionUpdate::InputRefused`] for `share`, and the session
    /// stays up. The recording redacts the minted capability.
    ///
    /// # Errors
    ///
    /// When the name or lifetime is refused locally, or a
    /// [`SessionDropped::Send`] transport error when the stream is closed.
    pub async fn send_share(
        &mut self,
        kind: share::ShareKind,
        name: &str,
        hours: u64,
        now_ms: u64,
    ) -> Result<()> {
        let frame = share::share_frame(kind, name, hours, now_ms)?;
        self.client
            .send_json(&frame)
            .await
            .context(SessionDropped::Send)?;
        self.record("client", &frame);
        Ok(())
    }

    /// Put a small file into the joined world's blob store (#32029): the
    /// `blob_put` built by [`blobs::blob_put_frame`]. The host's receipt
    /// arrives as [`RemoteSessionUpdate::BlobStored`]; a refusal as an
    /// [`RemoteSessionUpdate::InputRefused`] for `blob_put`, and the
    /// session stays up.
    ///
    /// # Errors
    ///
    /// When the file is empty or too large, or a [`SessionDropped::Send`]
    /// transport error when the stream is closed.
    pub async fn send_blob_put(&mut self, bytes: &[u8]) -> Result<()> {
        let frame = blobs::blob_put_frame(bytes)?;
        self.client
            .send_json(&frame)
            .await
            .context(SessionDropped::Send)?;
        self.record("client", &frame);
        Ok(())
    }

    /// Ask the joined world for one page of its records (#30665): the
    /// `records` query built by [`records::records_frame`], with the
    /// session's join capability. The recording redacts the capability,
    /// as it does on `join`. The reply arrives from
    /// [`Self::next_update`] as [`RemoteSessionUpdate::Records`].
    ///
    /// # Errors
    ///
    /// A contract error for a malformed prefix or cursor, or a
    /// [`SessionDropped::Send`] transport error when the stream is closed.
    pub async fn send_records_query(
        &mut self,
        capability: &str,
        prefix: Option<&str>,
        after: Option<&str>,
    ) -> Result<()> {
        let frame = records::records_frame(capability, prefix, after)?;
        self.client
            .send_json(&frame)
            .await
            .context(SessionDropped::Send)?;
        self.record("client", &frame);
        Ok(())
    }

    /// List the joined world's public documents (#30953): a contract-checked
    /// `documents` frame for an optional name prefix and page cursor. The
    /// reply arrives as [`RemoteSessionUpdate::Documents`]; a refused
    /// listing as an [`RemoteSessionUpdate::InputRefused`] for
    /// `documents`, and the session stays up.
    ///
    /// # Errors
    ///
    /// When the frame cannot be built or the send fails.
    pub async fn send_documents_query(
        &mut self,
        capability: &str,
        prefix: Option<&str>,
        after: Option<&str>,
    ) -> Result<()> {
        let frame = documents::documents_frame(capability, prefix, after)?;
        self.client
            .send_json(&frame)
            .await
            .context(SessionDropped::Send)?;
        self.record("client", &frame);
        Ok(())
    }

    /// Send a contract-checked `provider_offer` or `provider_reply`
    /// (#31492), built by [`provider::offer_frame`] or
    /// [`provider::NotifyProvider::answer`].
    ///
    /// # Errors
    ///
    /// When the frame is neither kind, the contract rejects it, or the
    /// send fails.
    pub async fn send_provider_frame(&mut self, frame: &Value) -> Result<()> {
        let kind = check_client_frame(frame)?;
        ensure!(
            matches!(kind.as_str(), "provider_offer" | "provider_reply"),
            "{kind} is not a provider frame"
        );
        self.client
            .send_json(frame)
            .await
            .context(SessionDropped::Send)?;
        self.record("client", frame);
        Ok(())
    }

    /// The last world sequence the session has applied (#31492): what a
    /// `client.notify` hint's head is compared with.
    #[must_use]
    pub const fn last_sequence(&self) -> Option<u64> {
        self.last_sequence
    }

    /// Read one of the joined world's documents (#30953). The reply
    /// arrives as [`RemoteSessionUpdate::Document`]; a refused read as an
    /// [`RemoteSessionUpdate::InputRefused`] for `document`.
    ///
    /// # Errors
    ///
    /// When the frame cannot be built or the send fails.
    pub async fn send_document_read(&mut self, capability: &str, name: &str) -> Result<()> {
        let frame = documents::document_frame(capability, name)?;
        self.client
            .send_json(&frame)
            .await
            .context(SessionDropped::Send)?;
        self.record("client", &frame);
        Ok(())
    }

    /// Ask the host which module is active (`info`, answered by
    /// `module_info`), for the join to name it.
    async fn active_module(&mut self, capability: &str) -> Result<ActiveModule> {
        let info_frame = json!({ "type": "info", "capability": capability });
        self.client
            .send_json(&info_frame)
            .await
            .context("send world-session info")?;
        self.record("client", &info_frame);
        loop {
            let frame = self
                .client
                .recv_json()
                .await
                .context("receive world-session frame")?
                .context("world host closed before answering info")?;
            self.record("server", &frame);
            match frame.get("type").and_then(Value::as_str) {
                Some("module_info") => return Ok(ActiveModule::from_module_info(&frame)),
                Some("error") => bail!(
                    "world host refused the session: {}",
                    frame["message"].as_str().unwrap_or("unspecified error")
                ),
                _ => {}
            }
        }
    }

    /// Record one frame in suite transcript shape. A join or info
    /// frame's capability is redacted to
    /// [`RECORDED_CAPABILITY_PLACEHOLDER`]: recordings are committed
    /// artifacts and must not carry a secret.
    fn record(&mut self, from: &str, frame: &Value) {
        if from == "server" {
            self.track(frame);
        }
        let mut frame = frame.clone();
        if frame.get("capability").is_some()
            && matches!(
                frame.get("type").and_then(Value::as_str),
                // #32141: the host's `invite` reply carries the minted
                // capability, as secret as the session's own.
                Some("join" | "info" | "records" | "documents" | "document" | "invite")
            )
        {
            frame["capability"] = Value::String(RECORDED_CAPABILITY_PLACEHOLDER.to_owned());
        }
        self.recorded.push(json!({ "from": from, "frame": frame }));
    }

    /// Advance the history position from one received frame (#31398).
    fn track(&mut self, frame: &Value) {
        let sequence = match frame.get("type").and_then(Value::as_str) {
            Some("snapshot") => frame["snapshot"]["current_sequence"].as_u64(),
            Some("event") => frame["event"]["sequence"].as_u64(),
            Some("view") => {
                self.resume_token = frame["resume_token"].as_str().map(str::to_owned);
                frame["sequence"].as_u64()
            }
            _ => None,
        };
        if let Some(sequence) = sequence {
            self.last_sequence = Some(self.last_sequence.map_or(sequence, |at| at.max(sequence)));
        }
    }

    /// Where this session would resume from after a drop (#31398), or
    /// `None` before it has applied any history.
    #[must_use]
    pub fn resume_point(&self) -> Option<ResumePoint> {
        self.last_sequence.map(|after| ResumePoint {
            after,
            resume_token: self.resume_token.clone(),
            screen: self.screen.clone(),
        })
    }

    /// Whether this session's join resumed from a [`ResumePoint`] (#31398):
    /// the host replayed the missed events, contiguously, instead of
    /// sending a fresh snapshot. A shell keeps its chat and open form
    /// across a resumed join and starts afresh otherwise.
    #[must_use]
    pub const fn resumed(&self) -> bool {
        self.resumed
    }

    /// The frames this session has sent and received so far, in order,
    /// in shell suite transcript shape.
    #[must_use]
    pub fn recorded_frames(&self) -> &[Value] {
        &self.recorded
    }

    /// The recorded session as JSONL transcript text (one
    /// `{"from":…,"frame":…}` line per frame), the shape the shell
    /// conformance suite reads.
    #[must_use]
    pub fn recorded_session_jsonl(&self) -> String {
        let mut out = String::new();
        for line in &self.recorded {
            out.push_str(&line.to_string());
            out.push('\n');
        }
        out
    }

    /// Relay one Android tap at surface cell (`x`, `y`) through this
    /// session (#1831 slice S3c): the `press` + `release` frames
    /// from [`tap_pointer_frames`], in order.
    ///
    /// # Errors
    ///
    /// See [`Self::send_pointer_frame`].
    pub async fn send_tap(&mut self, x: u16, y: u16, held_duration_ms: u64) -> Result<()> {
        for frame in tap_pointer_frames(x, y, held_duration_ms) {
            self.send_pointer_frame(&frame).await?;
        }
        Ok(())
    }

    /// Relay the output of the Android gesture translator
    /// ([`id_worlds::world_session::AndroidGestures`]) through this session (#1831 slice S3d):
    /// every frame, in order, through [`Self::send_pointer_frame`].
    /// Gestures the v1 subset refuses producer-side are returned as
    /// `"<gesture> refused: <reason>"` lines for the shell to show,
    /// never sent and never silently dropped.
    ///
    /// # Errors
    ///
    /// See [`Self::send_pointer_frame`]; frames after a failed one are
    /// not sent.
    pub async fn send_gesture_outputs(
        &mut self,
        outputs: Vec<AndroidGestureOutput>,
    ) -> Result<Vec<String>> {
        let mut refusals = Vec::new();
        for output in outputs {
            match output {
                AndroidGestureOutput::Frame(frame) => self.send_pointer_frame(&frame).await?,
                AndroidGestureOutput::Refused { gesture, reason } => {
                    refusals.push(format!("{gesture} refused: {reason}"));
                }
            }
        }
        Ok(refusals)
    }

    /// Wait for the host's next view or explicit input refusal.
    ///
    /// Refusals are nonfatal and leave the session available for later
    /// updates. Unknown and malformed frames retain contract validation.
    pub async fn next_update(&mut self) -> Result<RemoteSessionUpdate> {
        loop {
            let frame = match self
                .client
                .recv_host_frame()
                .await
                .context(SessionDropped::Receive)?
                .context(SessionDropped::Closed)?
            {
                HostFrame::Json(frame) => frame,
                HostFrame::Binary(bytes) => self.binary_view(&bytes)?,
            };
            self.record("server", &frame);
            let frame = self.unpatch(frame)?;
            if let Some(update) = parse_session_update(&frame)? {
                return Ok(update);
            }
        }
    }

    /// The JSON patch view a binary screen-patch frame stands for
    /// (#32055): the same sequence, revisions, resume token and patch,
    /// with empty `data`, as the host would have sent without
    /// `screen_msgpack`. The recording keeps this frame, so a recorded
    /// session stays text.
    ///
    /// # Errors
    ///
    /// [`SessionDropped::Patch`] when the frame does not decode (an
    /// unknown codec version, a malformed or oversize payload); the resume
    /// token and the held screen are dropped first, so the rejoin asks for
    /// a full screen.
    fn binary_view(&mut self, bytes: &[u8]) -> Result<Value> {
        let Some(view) = binary_patch_view(bytes) else {
            self.resume_token = None;
            self.screen = None;
            return Err(
                anyhow::anyhow!("the host sent a screen patch the bridge cannot decode")
                    .context(SessionDropped::Patch),
            );
        };
        self.binary_patches = self.binary_patches.saturating_add(1);
        Ok(view)
    }

    /// How many screen patches the host sent as binary MessagePack frames
    /// (#32055).
    #[must_use]
    pub const fn binary_patches(&self) -> u64 {
        self.binary_patches
    }

    /// Turn a screen-patch view into the full view it stands for, and
    /// remember each full screen as the base for the next patch (#31584).
    /// Any other frame passes through unchanged. The recording keeps the
    /// frame the host sent.
    ///
    /// # Errors
    ///
    /// [`SessionDropped::Patch`] when a patch names a base the session
    /// does not hold or does not apply to it; the resume token is dropped
    /// first, so the rejoin asks for a full screen.
    fn unpatch(&mut self, frame: Value) -> Result<Value> {
        unpatch_view(&mut self.screen, frame).map_err(|()| {
            self.resume_token = None;
            anyhow::anyhow!("the host sent a screen patch on another base")
                .context(SessionDropped::Patch)
        })
    }

    /// Wait for the host's next view frame and decode it.
    ///
    /// Host input refusals are ignored for compatibility with existing
    /// view-only callers; Android shells should use [`Self::next_update`].
    pub async fn next_view(&mut self) -> Result<RemoteView> {
        loop {
            if let RemoteSessionUpdate::View(view) = self.next_update().await? {
                return Ok(view);
            }
        }
    }
}

/// The JSON patch view a binary screen-patch frame's payload stands for
/// (#32055), or `None` when it does not decode: id-core's
/// `screen_codec` reads version 1 and the compressed version 2, bounded by
/// the shared frame limit.
fn binary_patch_view(bytes: &[u8]) -> Option<Value> {
    let frame = id_core::screen_codec::decode_view_patch(bytes).ok()?;
    let mut view = json!({
        "type": "view",
        "sequence": frame.sequence,
        "data": "",
        "view_revision": frame.view_revision,
        "patch": serde_json::to_value(&frame.patch).ok()?,
    });
    if let Some(base) = frame.base_view_revision {
        view["base_view_revision"] = json!(base);
    }
    if let Some(token) = frame.resume_token {
        view["resume_token"] = Value::String(token);
    }
    Some(view)
}

/// The full view a screen-patch view stands for (#31584), given the
/// screen the session holds; any other frame passes through. A full
/// screen view becomes the held base; a patch whose base is not the held
/// revision, or that does not apply, is `Err(())` and clears the base.
fn unpatch_view(held: &mut Option<(u64, ScreenSurface)>, frame: Value) -> Result<Value, ()> {
    if frame.get("type").and_then(Value::as_str) != Some("view") {
        return Ok(frame);
    }
    let revision = frame["view_revision"].as_u64();
    let Some(patch) = frame.get("patch").filter(|patch| !patch.is_null()) else {
        *held = match (revision, frame.get("surface")) {
            (Some(revision), Some(surface)) => {
                match serde_json::from_value::<WorldSurface>(surface.clone()) {
                    Ok(WorldSurface::Screen(screen)) => Some((revision, screen)),
                    _ => None,
                }
            }
            _ => None,
        };
        return Ok(frame);
    };
    let base = frame["base_view_revision"].as_u64();
    let next = serde_json::from_value::<ScreenPatch>(patch.clone())
        .ok()
        .zip(held.as_ref().filter(|(at, _)| Some(*at) == base))
        .and_then(|(patch, (_, screen))| patch.apply(screen));
    let (Some(revision), Some(next)) = (revision, next) else {
        *held = None;
        return Err(());
    };
    let surface = WorldSurface::Screen(next.clone());
    let mut full = frame;
    full["data"] = Value::String(surface.text_projection());
    full["surface"] = serde_json::to_value(&surface).map_err(|_| ())?;
    if let Some(object) = full.as_object_mut() {
        object.remove("patch");
        object.remove("base_view_revision");
    }
    *held = Some((revision, next));
    Ok(full)
}

/// Parse and validate one server frame, returning a view when it carries one.
///
/// The shell contract is the oracle for frame kind and shape. Non-view
/// session frames are ignored; malformed frames are errors.
pub fn parse_view_frame(frame: &Value) -> Result<Option<RemoteView>> {
    let contract = ShellContract::embedded().map_err(anyhow::Error::msg)?;
    let kind = contract
        .check_server_frame(frame)
        .map_err(anyhow::Error::msg)?;
    parse_view_frame_with_kind(frame, kind)
}

fn parse_view_frame_with_kind(frame: &Value, kind: &str) -> Result<Option<RemoteView>> {
    match kind {
        "view" => {
            let sequence = frame
                .get("sequence")
                .and_then(Value::as_u64)
                .context("host sent a view without an unsigned sequence")?;
            let data = frame
                .get("data")
                .and_then(Value::as_str)
                .context("host sent a view without a text projection")?
                .to_owned();
            Ok(Some(RemoteView {
                sequence,
                data,
                surface: frame.get("surface").cloned(),
            }))
        }
        "error" => bail!(
            "world host refused the session: {}",
            frame["message"].as_str().unwrap_or("unspecified error")
        ),
        _ => Ok(None),
    }
}

/// Join an existing Iroh world session and return its first validated view.
///
/// The caller owns the endpoint/runtime and keeps the user-provided
/// capability in memory only. `addr` can be resolved by the endpoint's
/// configured Iroh address lookup or carry direct transport addresses.
///
/// # Errors
///
/// Returns a protocol, transport, refusal, malformed-view, or timeout error.
pub async fn connect_and_read_view(
    endpoint: &Endpoint,
    addr: EndpointAddr,
    world: Option<&str>,
    capability: &str,
) -> Result<RemoteView> {
    let (_session, view) = join_world_session(endpoint, addr, world, capability).await?;
    Ok(view)
}

/// Input affordances of the Android remote-drive shell, sent as the
/// join's `device_input` (#32177). The phone types with its soft
/// keyboard, taps and drags with touch, and sends any key byte through
/// the text box and the key row; it has no rotary encoder. This is
/// descriptive session metadata, not an authority grant: the host
/// checks a form presented during this session's input against it
/// instead of its own device manifest.
#[must_use]
pub fn device_input_manifest() -> Value {
    json!({
        "keys": 128,
        "encoder": false,
        "pointer": true,
        "text_entry": "keyboard",
    })
}

/// Join an existing Iroh world session and return its first view plus the
/// still-open stream for later views.
///
/// The caller owns the endpoint/runtime and keeps the user-provided
/// capability in memory only. `addr` can be resolved by the endpoint's
/// configured Iroh address lookup or carry direct transport addresses.
///
/// # Errors
///
/// Returns connection, protocol, refusal, malformed-frame, or timeout errors.
pub async fn join_world_session(
    endpoint: &Endpoint,
    addr: EndpointAddr,
    world: Option<&str>,
    capability: &str,
) -> Result<(RemoteWorldSession, RemoteView)> {
    join_world_session_from(endpoint, addr, world, capability, None).await
}

/// Join like [`join_world_session`], resuming from where a dropped
/// session left off (#31398). The join presents `resume.after` and its
/// resume token; the host replays the events after it, or sends a fresh
/// snapshot when that history is gone. [`RemoteWorldSession::resumed`]
/// says which happened.
///
/// # Errors
///
/// As for [`join_world_session`].
pub async fn join_world_session_from(
    endpoint: &Endpoint,
    addr: EndpointAddr,
    world: Option<&str>,
    capability: &str,
    resume: Option<&ResumePoint>,
) -> Result<(RemoteWorldSession, RemoteView)> {
    if capability.trim().is_empty() {
        bail!("join capability is empty");
    }
    let mut client = WorldClient::connect(endpoint, addr)
        .await
        .context("connect to world host")?;
    client = client.with_world(world.filter(|name| !name.trim().is_empty()));
    let mut session = RemoteWorldSession {
        client,
        recorded: Vec::new(),
        last_sequence: None,
        resume_token: None,
        resumed: false,
        // A resumed join's first view can be a catch-up patch on the
        // screen the dropped session held (#31584).
        screen: resume.and_then(|point| point.screen.clone()),
        binary_patches: 0,
    };
    // The host admits a join only for the module the client names
    // (#19253): it binds a verified release preflight to admission, so
    // a join that names no module is refused once one is active. The
    // bridge asks which module is active with `info` and joins that
    // one; if an install lands in between, the join is refused rather
    // than attached to a module the bridge never saw.
    let active = tokio::time::timeout(INITIAL_VIEW_TIMEOUT, session.active_module(capability))
        .await
        .context("timed out waiting for the host's module info")??;
    let mut join_frame = json!({
        "type": "join",
        "capability": capability,
        "after": resume.map(|point| point.after),
        // #31584: views arrive as cell-run patches when that is smaller;
        // #32055: as binary MessagePack frames, DEFLATE-compressed when
        // that is smaller still.
        "screen_patches": true,
        "screen_msgpack": true,
        "screen_compress": true,
        // #32177: what this presenter can enter, so a world's form is
        // gated on the phone's own inputs, not the host's.
        "device_input": device_input_manifest(),
    });
    if let Some(token) = resume.and_then(|point| point.resume_token.as_deref()) {
        join_frame["resume_token"] = Value::String(token.to_owned());
    }
    if let Some(hash) = active.module_hash {
        join_frame["expected_module_hash"] = Value::String(hash);
    }
    if let Some(identity) = active.release_identity {
        join_frame["expected_release_identity"] = Value::String(identity);
    }
    session
        .client
        .send_json(&join_frame)
        .await
        .context("send world-session join")?;
    session.record("client", &join_frame);
    let joined_at = session.recorded.len();
    let first_view = tokio::time::timeout(INITIAL_VIEW_TIMEOUT, session.next_view())
        .await
        .context("timed out waiting for the initial host view")??;
    session.resumed = resume
        .is_some_and(|point| resumed_contiguously(&session.recorded[joined_at..], point.after));
    Ok((session, first_view))
}

/// Whether the frames a join received up to its first view resumed from
/// `after` (#31398): no fresh snapshot, and the first replayed event, if
/// any, continues the history at `after + 1` (the TUI's divergence rule).
fn resumed_contiguously(received: &[Value], after: u64) -> bool {
    let frames = received
        .iter()
        .filter(|entry| entry["from"] == "server")
        .map(|entry| &entry["frame"]);
    let mut first_event = true;
    for frame in frames {
        match frame.get("type").and_then(Value::as_str) {
            Some("snapshot") => return false,
            Some("event") if first_event => {
                first_event = false;
                if frame["event"]["sequence"].as_u64() != after.checked_add(1) {
                    return false;
                }
            }
            _ => {}
        }
    }
    true
}

/// Parse an Iroh endpoint ID, compact node-ID/socket address, or serialized
/// `EndpointAddr` supplied by the UI.
///
/// # Errors
///
/// Returns an error for empty or malformed input.
pub fn parse_endpoint_addr(text: &str) -> Result<EndpointAddr> {
    let value = text.trim();
    if value.is_empty() {
        bail!("world address is empty");
    }
    if let Ok(addr) = serde_json::from_str::<EndpointAddr>(value) {
        return Ok(addr);
    }
    if let Some((node_id_text, socket_addr_text)) = value.split_once('@') {
        let endpoint_id: EndpointId = node_id_text
            .parse()
            .context("compact world address has an invalid endpoint ID")?;
        let socket_addr: SocketAddr = socket_addr_text
            .parse()
            .context("compact world address must include an IP socket address")?;
        return Ok(EndpointAddr::from_parts(
            endpoint_id,
            [TransportAddr::Ip(socket_addr)],
        ));
    }
    let endpoint_id: EndpointId = value.parse().context(
        "world address must be an endpoint ID, node-ID@IP:port, or serialized EndpointAddr",
    )?;
    Ok(EndpointAddr::from(endpoint_id))
}

// `host-jni-check` compiles the JNI surface on the host for CI; the
// library only loads it on Android.
#[cfg(any(target_os = "android", feature = "host-jni-check"))]
mod android_jni;

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

    use std::net::SocketAddr;

    use iroh::{EndpointAddr, EndpointId, TransportAddr};
    use serde_json::{Value, json};

    use super::{
        ActiveModule, RemoteView, TAP_CLICK_THRESHOLD_MS, check_client_frame, parse_endpoint_addr,
        parse_view_frame, tap_pointer_frames,
    };

    #[test]
    fn a_rate_limited_chat_is_a_refusal_and_events_pass_through() {
        // Oracle: shell-contract.v1.json error (revision 30) and event.
        let limited = json!({
            "type": "error", "message": "chat refused: slow down",
            "code": "rate_limited", "retryable": true,
        });
        assert_eq!(
            super::parse_session_update(&limited).expect("a refusal, not a failure"),
            Some(super::RemoteSessionUpdate::InputRefused(
                super::RemoteInputRefusal {
                    event: "chat".to_owned(),
                    reason: "rate_limited".to_owned(),
                }
            ))
        );
        let other = json!({"type": "error", "message": "capability expired"});
        assert!(super::parse_session_update(&other).is_err());
        let records_failed = json!({
            "type": "error", "message": "no records", "code": "records_fetch_failed",
        });
        assert_eq!(
            super::parse_session_update(&records_failed).unwrap(),
            Some(super::RemoteSessionUpdate::InputRefused(
                super::RemoteInputRefusal {
                    event: "records".to_owned(),
                    reason: "records_fetch_failed".to_owned(),
                }
            ))
        );
        let saturated = json!({
            "type": "error", "message": "host capacity is temporarily saturated",
            "code": "capacity_overload", "retryable": true,
        });
        assert_eq!(
            super::parse_session_update(&saturated).unwrap(),
            Some(super::RemoteSessionUpdate::InputRefused(
                super::RemoteInputRefusal {
                    event: "request".to_owned(),
                    reason: "capacity_overload".to_owned(),
                }
            ))
        );
        let missing = json!({
            "type": "error", "message": "document not found", "code": "document_fetch_failed",
        });
        assert_eq!(
            super::parse_session_update(&missing).unwrap(),
            Some(super::RemoteSessionUpdate::InputRefused(
                super::RemoteInputRefusal {
                    event: "document".to_owned(),
                    reason: "document not found".to_owned(),
                }
            ))
        );
        let unlisted = json!({
            "type": "error", "message": "bad\nwords", "code": "documents_fetch_failed",
        });
        assert_eq!(
            super::parse_session_update(&unlisted).unwrap(),
            Some(super::RemoteSessionUpdate::InputRefused(
                super::RemoteInputRefusal {
                    event: "documents".to_owned(),
                    reason: "documents_fetch_failed".to_owned(),
                }
            ))
        );
        let listing = json!({"type": "documents", "names": ["a.md"]});
        assert_eq!(
            super::parse_session_update(&listing).unwrap(),
            Some(super::RemoteSessionUpdate::Documents(listing.clone()))
        );
        let read = json!({"type": "document", "name": "a.md", "size": 1, "text": "a"});
        assert_eq!(
            super::parse_session_update(&read).unwrap(),
            Some(super::RemoteSessionUpdate::Document(read.clone()))
        );
        let reply = json!({"type": "records", "sequence": 2, "records": {"a": 1}});
        assert_eq!(
            super::parse_session_update(&reply).unwrap(),
            Some(super::RemoteSessionUpdate::Records(reply.clone()))
        );
        // A stored blob is a receipt; a refused one keeps the session up
        // and says why in the host's words (#32029).
        let hash = "0".repeat(64);
        let stored = json!({"type": "blob_stored", "hash": hash, "size": 5});
        assert_eq!(
            super::parse_session_update(&stored).unwrap(),
            Some(super::RemoteSessionUpdate::BlobStored(
                super::blobs::BlobReceipt { hash, size: 5 }
            ))
        );
        let refused = json!({
            "type": "error", "message": "missing capability blob.put", "code": "blob_put_failed",
        });
        assert_eq!(
            super::parse_session_update(&refused).unwrap(),
            Some(super::RemoteSessionUpdate::InputRefused(
                super::RemoteInputRefusal {
                    event: "blob_put".to_owned(),
                    reason: "missing capability blob.put".to_owned(),
                }
            ))
        );
        let event = json!({"type": "event", "event": {
            "sequence": 3, "participant_id": 1, "kind": {"kind": "chat", "data": "hi"},
        }});
        assert_eq!(
            super::parse_session_update(&event).expect("contract-valid event"),
            Some(super::RemoteSessionUpdate::Event(event.clone()))
        );
    }

    #[test]
    fn a_binary_patch_frame_reads_as_the_json_patch_view_it_stands_for() {
        use id_core::screen_codec::{
            ViewPatchFrame, encode_view_patch, encode_view_patch_compressed,
        };
        use id_core::world_presentation::{ScreenPatch, ScreenSurface, WorldSurface};
        let screen = |symbol: &str| -> ScreenSurface {
            let cells: Vec<Value> = (0..40)
                .map(|_| json!({"symbol": symbol, "fg": 0, "bg": 0, "bold": false, "columns": 1}))
                .collect();
            match serde_json::from_value::<WorldSurface>(json!({
                "kind": "screen", "version": 1, "width": 40, "height": 1, "cells": cells,
            }))
            .unwrap()
            {
                WorldSurface::Screen(screen) => screen,
                _ => unreachable!(),
            }
        };
        let patch = ScreenPatch::diff(&screen("a"), &screen("b")).unwrap();
        let frame = ViewPatchFrame {
            sequence: 4,
            view_revision: 2,
            base_view_revision: Some(1),
            resume_token: Some("t".to_owned()),
            patch: patch.clone(),
        };
        for bytes in [
            encode_view_patch(&frame).unwrap(),
            encode_view_patch_compressed(&frame).unwrap(),
        ] {
            let view = super::binary_patch_view(&bytes).unwrap();
            assert_eq!(
                view,
                json!({
                    "type": "view", "sequence": 4, "data": "", "view_revision": 2,
                    "base_view_revision": 1, "resume_token": "t",
                    "patch": serde_json::to_value(&patch).unwrap(),
                })
            );
            assert!(check_server_frame_ok(&view));
        }
        assert_eq!(super::binary_patch_view(b"not msgpack"), None);
        assert_eq!(super::binary_patch_view(&[]), None);
    }

    fn check_server_frame_ok(frame: &Value) -> bool {
        id_worlds::shell_contract::ShellContract::embedded()
            .unwrap()
            .check_server_frame(frame)
            .is_ok()
    }

    #[test]
    fn a_screen_patch_rebuilds_the_full_view_on_the_held_base() {
        use id_core::world_presentation::{ScreenPatch, ScreenSurface, WorldSurface};
        let cell =
            |symbol: &str| json!({"symbol": symbol, "fg": 0, "bg": 0, "bold": false, "columns": 1});
        let screen = |symbols: [&str; 4]| -> Value {
            json!({"kind": "screen", "version": 1, "width": 2, "height": 2,
                   "cells": symbols.iter().map(|s| cell(s)).collect::<Vec<_>>()})
        };
        let as_screen = |value: &Value| match serde_json::from_value::<WorldSurface>(value.clone())
        {
            Ok(WorldSurface::Screen(screen)) => screen,
            other => panic!("not a screen: {other:?}"),
        };
        let mut held: Option<(u64, ScreenSurface)> = None;
        let first = screen(["a", "b", "c", "d"]);
        let full = json!({"type": "view", "sequence": 1, "data": "ab\ncd", "surface": first,
                          "view_revision": 1});
        assert_eq!(super::unpatch_view(&mut held, full.clone()), Ok(full));
        assert_eq!(held.as_ref().map(|(at, _)| *at), Some(1));

        let second = screen(["a", "X", "c", "d"]);
        let patch = ScreenPatch::diff(&as_screen(&first), &as_screen(&second)).unwrap();
        let delta = json!({"type": "view", "sequence": 2, "data": "", "view_revision": 2,
                           "base_view_revision": 1, "patch": patch});
        let rebuilt = super::unpatch_view(&mut held, delta.clone()).unwrap();
        assert_eq!(rebuilt["surface"], second);
        assert_eq!(rebuilt["data"], "aX\ncd");
        assert!(rebuilt.get("patch").is_none());
        super::parse_session_update(&rebuilt).expect("the rebuilt view is contract-valid");

        // The same patch again names a base the session no longer holds.
        assert_eq!(super::unpatch_view(&mut held, delta), Err(()));
        assert!(held.is_none());
        let other = json!({"type": "event", "event": {"sequence": 3}});
        assert_eq!(super::unpatch_view(&mut held, other.clone()), Ok(other));
    }

    #[test]
    fn a_join_resumes_only_without_a_snapshot_and_contiguously() {
        let server = |frame: Value| json!({"from": "server", "frame": frame});
        let event =
            |sequence: u64| server(json!({"type": "event", "event": {"sequence": sequence}}));
        let view = server(json!({"type": "view", "sequence": 9}));
        assert!(super::resumed_contiguously(&[view.clone()], 9));
        assert!(super::resumed_contiguously(
            &[event(8), view.clone(), event(9)],
            7
        ));
        assert!(!super::resumed_contiguously(&[event(9), view.clone()], 7));
        let snapshot = server(json!({"type": "snapshot", "snapshot": {"current_sequence": 9}}));
        assert!(!super::resumed_contiguously(&[snapshot, view], 7));
        assert!(!super::resumed_contiguously(&[event(1)], u64::MAX));
    }

    #[test]
    fn a_form_result_status_is_a_form_status_update() {
        // Oracle: shell-contract.v1.json form_result_status (#29878).
        let status = json!({
            "type": "form_result_status", "form_id": "rsvp", "ok": false,
            "reason": "stale", "presentation_token": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
        });
        assert_eq!(
            super::parse_session_update(&status).expect("contract-valid update"),
            Some(super::RemoteSessionUpdate::FormStatus(
                super::form::FormStatus {
                    form_id: "rsvp".to_owned(),
                    ok: false,
                    reason: Some("stale".to_owned()),
                    presentation_token: Some("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb".to_owned()),
                }
            ))
        );
    }

    #[test]
    fn host_input_refusal_is_a_nonfatal_update_before_the_next_view() {
        // Oracle: shell-contract.v1.json input_refused + Android design
        // §4/§10.5: a refusal names the event/reason, never disappears.
        let refused = json!({
            "type": "input_refused", "event": "secondary_press",
            "environment": "android", "reason": "no_secondary_button",
        });
        let view = json!({
            "type": "view", "sequence": 7, "view_revision": 1,
            "data": "still connected",
        });
        let updates = [&refused, &view]
            .map(|frame| super::parse_session_update(frame).expect("contract-valid update"));
        assert_eq!(
            updates[0],
            Some(super::RemoteSessionUpdate::InputRefused(
                super::RemoteInputRefusal {
                    event: "secondary_press".to_owned(),
                    reason: "no_secondary_button".to_owned(),
                }
            ))
        );
        assert!(
            matches!(&updates[1], Some(super::RemoteSessionUpdate::View(view))
            if view.data == "still connected")
        );
        // View-only callers retain their old behavior; malformed and
        // unknown server frames remain contract errors.
        assert_eq!(parse_view_frame(&refused).unwrap(), None);
        let malformed = json!({
            "type": "input_refused", "event": "secondary_press",
            "reason": "not_a_contract_reason",
        });
        assert!(super::parse_session_update(&malformed).is_err());
        assert!(super::parse_session_update(&json!({"type": "future_frame"})).is_err());
    }

    #[test]
    fn active_module_names_the_release_only_for_a_signed_bundle() {
        // Oracle: #19253 / release-identity admission — the join names
        // SHA-256 of the exact signed manifest bytes, and only a bundle
        // install that carries a manifest has one.
        let artifact = ActiveModule::from_module_info(&json!({
            "type": "module_info",
            "active_module_hash": "ab",
            "active_module_provenance": {"origin": "artifact"},
        }));
        assert_eq!(artifact.module_hash.as_deref(), Some("ab"));
        assert_eq!(artifact.release_identity, None);

        let manifest = "signed manifest bytes";
        let bundle = ActiveModule::from_module_info(&json!({
            "type": "module_info",
            "active_module_hash": "cd",
            "active_module_provenance": {
                "origin": "bundle",
                "build": {"release_manifest": manifest},
            },
        }));
        assert_eq!(
            bundle.release_identity,
            Some(id_worlds::program_bundle::release_manifest_identity(
                manifest
            ))
        );

        let empty = ActiveModule::from_module_info(&json!({"type": "module_info"}));
        assert_eq!(empty, ActiveModule::default());
    }

    #[test]
    fn compact_node_and_socket_address_parses_to_direct_endpoint_address() {
        let node_id_text = "01".repeat(32);
        let node_id: EndpointId = node_id_text.parse().expect("valid endpoint ID");
        let socket_addr: SocketAddr = "127.0.0.1:40123".parse().expect("valid socket address");
        let expected = EndpointAddr::from_parts(node_id, [TransportAddr::Ip(socket_addr)]);

        assert_eq!(
            parse_endpoint_addr(&format!("{node_id_text}@{socket_addr}"))
                .expect("compact direct address parses"),
            expected
        );
    }

    #[test]
    fn shell_contract_view_frame_yields_the_host_text_projection() {
        let frame = json!({
            "type": "view",
            "sequence": 7,
            "view_revision": 1,
            "data": "tic-tac-toe: X to move",
        });
        let contract = id_worlds::shell_contract::ShellContract::embedded()
            .expect("embedded shell contract is valid");
        assert_eq!(
            contract
                .check_server_frame(&frame)
                .expect("view frame conforms to the shell contract"),
            "view"
        );

        assert_eq!(
            parse_view_frame(&frame).expect("valid host view parses"),
            Some(RemoteView {
                sequence: 7,
                data: "tic-tac-toe: X to move".to_owned(),
                surface: None,
            })
        );
    }

    #[test]
    fn tap_frames_are_accepted_pointer_frames_under_the_shell_contract() {
        // Oracle: the embedded shell contract (the accepted input
        // event model) — both frames of a tap must validate as
        // `pointer` frames before the bridge may send them.
        let frames = tap_pointer_frames(3, 2, 100);
        assert_eq!(frames.len(), 2, "a tap is exactly press + release");
        for frame in &frames {
            assert_eq!(
                check_client_frame(frame).expect("tap frame conforms to the shell contract"),
                "pointer"
            );
            assert_eq!(frame["environment"], "android");
            assert_eq!(frame["pointer_id"], 0);
            assert_eq!(frame["x"], 3);
            assert_eq!(frame["y"], 2);
        }
        assert_eq!(frames[0]["event"], "press");
        assert_eq!(frames[1]["event"], "release");
    }

    #[test]
    fn tap_release_classifies_click_like_the_gesture_translator() {
        // Oracle: the GestureTranslator tap mapping (design Decision
        // 2) — a stationary release held under the click threshold
        // is a click; at or past it, a deliberate slow press is not.
        let click = tap_pointer_frames(0, 0, TAP_CLICK_THRESHOLD_MS - 1);
        assert_eq!(click[1]["is_click"], true);
        assert_eq!(click[1]["button"], "primary");
        assert_eq!(click[1]["held_duration_ms"], TAP_CLICK_THRESHOLD_MS - 1);

        let slow_press = tap_pointer_frames(0, 0, TAP_CLICK_THRESHOLD_MS);
        assert_eq!(slow_press[1]["is_click"], false);
        assert_eq!(slow_press[1]["held_duration_ms"], TAP_CLICK_THRESHOLD_MS);
    }

    #[test]
    fn parse_session_update_handles_error_and_non_view_frames_in_single_pass() {
        let error_frame = json!({
            "type": "error",
            "message": "capability expired",
        });
        let err =
            super::parse_session_update(&error_frame).expect_err("error frame must return Err");
        assert!(err.to_string().contains("capability expired"));

        let module_info = json!({
            "type": "module_info",
            "active_module_hash": "deadbeef",
            "world_id": "w",
            "current_sequence": 0,
        });
        assert_eq!(
            super::parse_session_update(&module_info).expect("valid module_info frame"),
            None
        );
    }
}
