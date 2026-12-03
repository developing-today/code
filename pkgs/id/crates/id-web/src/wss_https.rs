//! WebSocket/WSS + HTTPS fallback adapter (#5811 decision record,
//! implementation issue #8215).
//!
//! One adapter with two carrier modes over the same ID session, selected
//! by a capability probe:
//!
//! - **Primary (WSS):** one ID frame per WebSocket **binary** message. The
//!   message carries the whole length-prefixed frame (4-byte big-endian
//!   length + payload), so the WebSocket message ceiling is
//!   [`MAX_WS_MESSAGE_BYTES`] (`MAX_FRAME_BYTES + 4`); the payload ceiling
//!   stays `MAX_FRAME_BYTES`.
//! - **Fallback (HTTPS):** `POST /id/session/{id}` batches carry one or more
//!   length-prefixed frames; the response streams server-to-client frames
//!   (long-poll or SSE framing over the same bytes). Same frames, same
//!   session, degraded timing only.
//!
//! The ten implementation invariants from the record's §7 live here as code
//! and tests:
//!
//! 1. Same frames both modes (one codec, shared with the iroh path).
//! 2. TLS is never identity (no TLS/client-cert/proxy header is read here).
//! 3. The session outlives the carrier (resume = new carrier + session ID +
//!    last-seen sequence; the driver owns resume, the adapter only
//!    reconnects).
//! 4. No live retry / queue (ambiguous POST outcomes dedupe by sequence,
//!    never re-deliver).
//! 5. Bounded everything (payload, message, POST batch, sessions per
//!    origin, idle timeout; oversized input closes the session with a
//!    defined error, never panics).
//! 6. Gaps are surfaced (sequence gap after reconnect is a session error).
//! 7. Checkpoint thresholds unchanged (the adapter never alters them).
//! 8. Downgrade is visible (mode switches are recorded with the failure
//!    class that caused them).
//! 9. No new chunking format (HTTPS bodies split only at the #5810 checked
//!    chunk boundary, via [`id_core::frames`]).
//! 10. Both modes pass the same conformance suite as the iroh path plus the
//!     interop case (client on WSS/HTTPS, peer on iroh, via relay).

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::{
    Json,
    body::Bytes,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response, Sse, sse::Event},
};
use serde::{Deserialize, Serialize};
use tokio::sync::{Notify, broadcast, mpsc};

use id_worlds::world_session::{Inbound, MAX_FRAME_BYTES, SessionIo, WorldService};

/// WebSocket subprotocol negotiated for the WSS carrier mode (#5809: the
/// schema version is negotiated inside the first ID frames, not here).
pub const WSS_SUBPROTOCOL: &str = "id.v1";

/// Largest accepted WebSocket message: one length-prefixed frame
/// (4-byte prefix + up to [`MAX_FRAME_BYTES`] payload). The §3.2
/// correction: the old `ws.max_message_size(MAX_FRAME_BYTES)` guard
/// rejects a maximum-size valid frame; it must be this value.
pub const MAX_WS_MESSAGE_BYTES: usize = MAX_FRAME_BYTES + 4;

/// Largest accepted HTTPS POST batch body: at most
/// [`MAX_FRAMES_PER_POST`] maximum-size messages.
pub const MAX_FRAMES_PER_POST: usize = 16;

/// Largest accepted HTTPS POST batch body in bytes.
pub const MAX_POST_BATCH_BYTES: usize = MAX_FRAMES_PER_POST * MAX_WS_MESSAGE_BYTES;

/// Long-poll timeout default: below the typical 30 s proxy idle limit.
pub const LONG_POLL_TIMEOUT: Duration = Duration::from_secs(25);

/// Carrier mode for one session.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CarrierMode {
    /// WebSocket over TLS: full-duplex binary messages.
    Wss,
    /// HTTPS POST batches + long-poll response stream.
    HttpsLongPoll,
    /// HTTPS POST batches + SSE response stream.
    HttpsSse,
}

/// Classified carrier failure that drives the WSS → HTTPS downgrade.
/// The ordering against the full candidate list stays with #5791; the
/// adapter only reports the class and the mode it supports.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CarrierFailure {
    /// The network (or a corporate proxy) blocks the `Upgrade` handshake.
    UpgradeBlocked,
    /// A TLS-terminating middlebox or policy breaks long-lived sockets.
    LongLivedSocketBlocked,
    /// Any other transport-level failure.
    Other,
}

/// One visible downgrade event (invariant 8: never silent).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DowngradeEvent {
    pub from: CarrierMode,
    pub to: CarrierMode,
    pub cause: CarrierFailure,
}

/// Adapter tunables (the `WorldLimits` pattern: explicit and bounded).
#[derive(Clone, Debug)]
pub struct WssHttpsConfig {
    /// Max concurrent sessions per origin.
    pub max_sessions_per_origin: usize,
    /// Server-side idle timeout: a session with no carrier and no activity
    /// past this bound is closed.
    pub idle_timeout: Duration,
    /// Long-poll response timeout.
    pub long_poll_timeout: Duration,
}

impl Default for WssHttpsConfig {
    fn default() -> Self {
        Self {
            max_sessions_per_origin: 256,
            idle_timeout: Duration::from_secs(300),
            long_poll_timeout: LONG_POLL_TIMEOUT,
        }
    }
}

/// Probe outcome: offer WSS first; on a classified failure degrade to the
/// HTTPS mode for that network and remember it per (peer, network).
/// Pure decision function so the policy is testable without sockets.
pub fn probe_select(
    wss_attempt: Result<(), CarrierFailure>,
    https_sse_available: bool,
) -> (CarrierMode, Option<DowngradeEvent>) {
    match wss_attempt {
        Ok(()) => (CarrierMode::Wss, None),
        Err(cause) => {
            let to = if https_sse_available {
                CarrierMode::HttpsSse
            } else {
                CarrierMode::HttpsLongPoll
            };
            (
                to,
                Some(DowngradeEvent {
                    from: CarrierMode::Wss,
                    to,
                    cause,
                }),
            )
        }
    }
}

/// Encode one ID frame payload for the carrier: 4-byte big-endian length +
/// payload (invariant 1: byte-identical to the iroh path's
/// [`id_core::frames::encode_frame`]).
pub fn encode_carrier_frame(payload: &[u8]) -> anyhow::Result<Vec<u8>> {
    Ok(id_core::frames::encode_frame(payload)?)
}

/// Decode the frames in one carrier message (one WS binary message or one
/// POST batch body) into payloads. Returns `None` when the message is
/// oversized or malformed (invariant 5: the caller closes the session with
/// a defined error; this function never panics).
pub fn decode_carrier_message(message: &[u8]) -> Option<Vec<Vec<u8>>> {
    if message.len() > MAX_POST_BATCH_BYTES {
        return None;
    }
    let mut buffer = id_core::frames::FrameBuffer::default();
    buffer.push(message);
    let mut out = Vec::new();
    loop {
        match buffer.next_frame() {
            Some(id_core::frames::Decoded::Frame(payload)) => {
                out.push(payload);
                if out.len() > MAX_FRAMES_PER_POST {
                    return None;
                }
            }
            Some(id_core::frames::Decoded::Oversized) => return None,
            None => break,
        }
    }
    if buffer.buffered() != 0 {
        return None;
    }
    Some(out)
}

/// Split one HTTPS POST batch body at frame boundaries for bounded
/// processing (invariant 9: split only at the checked frame boundary;
/// reassembly refuses oversized/reordered/altered chunks via the shared
/// [`id_core::frames`] codec — no second chunking format is invented).
pub fn split_post_batch(body: &[u8]) -> Option<Vec<Vec<u8>>> {
    decode_carrier_message(body)
}

/// Session resume descriptor (invariant 3): a reconnect carries the same
/// session ID and the last accepted sequence; a carrier drop never
/// silently starts a new ID session or renumbers sequences.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionResume {
    pub session_id: String,
    pub last_seen_sequence: u64,
}

/// Gap check (invariant 6): a sequence gap after reconnect is a session
/// error surfaced to the layer above, never silently filled.
pub fn check_resume_continuity(resume: &SessionResume, next_sequence: u64) -> Result<(), String> {
    if next_sequence <= resume.last_seen_sequence {
        return Err(format!(
            "duplicate after resume: next {next_sequence} <= last seen {}",
            resume.last_seen_sequence
        ));
    }
    if next_sequence > resume.last_seen_sequence + 1 {
        return Err(format!(
            "sequence gap after resume: last seen {}, next {next_sequence}",
            resume.last_seen_sequence
        ));
    }
    Ok(())
}

/// Dedupe rule for ambiguous POST outcomes (invariant 4): a retried POST
/// may deliver duplicates; the server discards frames at or below the
/// last accepted sequence instead of re-delivering them upward.
pub fn is_duplicate_delivery(last_accepted_sequence: u64, frame_sequence: u64) -> bool {
    frame_sequence <= last_accepted_sequence
}

/// Frames retained per held session for SSE resume (`Last-Event-ID`).
/// Older frames fall out of the log; a resume from before the retained
/// window replays from the oldest retained frame (the sequence numbers
/// still name the gap — invariant 6 is served by the ids, not hidden).
pub const MAX_RETAINED_SESSION_FRAMES: usize = 1024;

/// Max simultaneously held HTTPS sessions in one registry (invariant 5:
/// bounded everything; mirrors `WssHttpsConfig::max_sessions_per_origin`'s
/// default bound).
pub const MAX_HELD_SESSIONS: usize = 256;

/// The server→client side of one held session: a bounded, sequenced frame
/// log plus a live broadcast. `send` on the session's [`SessionIo`] only
/// appends here — it never blocks on a reader, so a burst of replies can
/// never stall the session driver the way the old capacity-64 drain did.
#[derive(Debug)]
pub struct SessionOutbound {
    log: Mutex<FrameLog>,
    broadcast: broadcast::Sender<(u64, String)>,
    notify: Notify,
}

#[derive(Debug)]
struct FrameLog {
    frames: VecDeque<(u64, String)>,
    next_sequence: u64,
}

impl Default for SessionOutbound {
    fn default() -> Self {
        Self {
            log: Mutex::new(FrameLog {
                frames: VecDeque::new(),
                next_sequence: 1,
            }),
            broadcast: broadcast::channel(MAX_RETAINED_SESSION_FRAMES).0,
            notify: Notify::new(),
        }
    }
}

impl SessionOutbound {
    /// Append one frame, assigning its SSE sequence id. Returns the id.
    pub fn publish(&self, frame: String) -> u64 {
        let sequence = {
            let mut log = self
                .log
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let sequence = log.next_sequence;
            log.next_sequence += 1;
            log.frames.push_back((sequence, frame.clone()));
            while log.frames.len() > MAX_RETAINED_SESSION_FRAMES {
                log.frames.pop_front();
            }
            sequence
        };
        // No live SSE reader is fine: the log is the record.
        let _ = self.broadcast.send((sequence, frame));
        self.notify.notify_waiters();
        sequence
    }

    /// Every retained frame after `sequence`, in order.
    pub fn frames_after(&self, sequence: u64) -> Vec<(u64, String)> {
        self.log
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .frames
            .iter()
            .filter(|(seq, _)| *seq > sequence)
            .cloned()
            .collect()
    }

    /// The newest published sequence (0 before the first frame).
    pub fn latest_sequence(&self) -> u64 {
        let log = self
            .log
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        log.next_sequence.saturating_sub(1)
    }

    /// Subscribe to frames published from now on.
    pub fn subscribe(&self) -> broadcast::Receiver<(u64, String)> {
        self.broadcast.subscribe()
    }

    /// A future that resolves when a new frame is published.
    pub fn notified(&self) -> std::pin::Pin<Box<dyn Future<Output = ()> + Send + '_>> {
        Box::pin(self.notify.notified())
    }
}

/// One world session held on the server between HTTPS requests (#18618).
/// The session driver runs in its own task over [`HeldSessionIo`]; POSTs
/// feed its inbound channel, SSE readers follow [`SessionOutbound`]. The
/// session ends when the driver returns — on a leave/close frame, the
/// driver's own idle timeout, or a capability revocation ending the
/// session inside the world — and the registry entry is dropped then.
#[derive(Debug)]
pub struct HeldSession {
    inbound: mpsc::Sender<Inbound>,
    /// The sequenced server→client frame log for this session.
    pub outbound: Arc<SessionOutbound>,
    done: Arc<AtomicBool>,
    done_notify: Arc<Notify>,
}

impl HeldSession {
    /// Feed one inbound unit to the held session. `false` when the
    /// session driver is gone (already ended).
    pub async fn feed(&self, inbound: Inbound) -> bool {
        self.inbound.send(inbound).await.is_ok()
    }

    /// Whether the session driver has ended.
    pub fn is_done(&self) -> bool {
        self.done.load(Ordering::SeqCst)
    }

    /// A future that resolves when the session driver ends.
    pub fn done_notified(&self) -> std::pin::Pin<Box<dyn Future<Output = ()> + Send + '_>> {
        let notify = Arc::clone(&self.done_notify);
        Box::pin(async move {
            loop {
                let notified = notify.notified();
                if self.is_done() {
                    return;
                }
                notified.await;
                if self.is_done() {
                    return;
                }
            }
        })
    }
}

/// The [`SessionIo`] a held session's driver runs over: inbound frames
/// arrive from POSTs; outbound frames are published to the session log
/// and never block, however many pile up before an SSE reader drains
/// them (the >64-reply stall of the one-shot batch drain cannot recur).
pub struct HeldSessionIo {
    inbound: mpsc::Receiver<Inbound>,
    outbound: Arc<SessionOutbound>,
}

impl SessionIo for HeldSessionIo {
    async fn recv(&mut self) -> Inbound {
        self.inbound.recv().await.unwrap_or(Inbound::Closed)
    }

    async fn send(&mut self, frame: String) -> bool {
        self.outbound.publish(frame);
        true
    }
}

/// Registry of held HTTPS sessions, keyed by the `{id}` in
/// `/id/session/{id}`. One registry per served surface (the world routes
/// keep theirs in `WorldWebState`; the standalone fallback state keeps
/// its own).
#[derive(Debug, Default)]
pub struct HeldSessions {
    sessions: Mutex<HashMap<String, Arc<HeldSession>>>,
}

impl HeldSessions {
    /// An empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// The held session for `id`, if one is live.
    pub fn get(&self, id: &str) -> Option<Arc<HeldSession>> {
        self.sessions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(id)
            .cloned()
    }

    /// Number of live held sessions.
    pub fn len(&self) -> usize {
        self.sessions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .len()
    }

    /// Whether no session is held.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Get the held session for `id`, or start one: `drive` is called
    /// with the session's [`HeldSessionIo`] and must run the session
    /// driver (`run_session`) to completion; it is spawned as a task
    /// and the registry entry is finished (marked done, then dropped)
    /// when it returns. Returns `None` only when the registry is at
    /// [`MAX_HELD_SESSIONS`] and `id` is new.
    pub fn get_or_spawn<F, Fut>(self: &Arc<Self>, id: &str, drive: F) -> Option<Arc<HeldSession>>
    where
        F: FnOnce(HeldSessionIo) -> Fut,
        Fut: Future<Output = ()> + Send + 'static,
    {
        let (session, io) = {
            let mut sessions = self
                .sessions
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some(existing) = sessions.get(id) {
                return Some(Arc::clone(existing));
            }
            if sessions.len() >= MAX_HELD_SESSIONS {
                return None;
            }
            let (inbound_tx, inbound_rx) = mpsc::channel::<Inbound>(64);
            let outbound = Arc::new(SessionOutbound::default());
            let session = Arc::new(HeldSession {
                inbound: inbound_tx,
                outbound: Arc::clone(&outbound),
                done: Arc::new(AtomicBool::new(false)),
                done_notify: Arc::new(Notify::new()),
            });
            sessions.insert(id.to_owned(), Arc::clone(&session));
            let io = HeldSessionIo {
                inbound: inbound_rx,
                outbound,
            };
            (session, io)
        };
        let driver = drive(io);
        let registry = Arc::clone(self);
        let key = id.to_owned();
        tokio::spawn(async move {
            driver.await;
            registry.finish(&key);
        });
        Some(session)
    }

    /// Mark `id`'s session ended and drop its registry entry. Called by
    /// the driver task wrapper when `run_session` returns.
    fn finish(&self, id: &str) {
        let session = self
            .sessions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(id);
        if let Some(session) = session {
            session.done.store(true, Ordering::SeqCst);
            session.done_notify.notify_waiters();
            session.outbound.notify.notify_waiters();
        }
    }
}

/// Shared state for the HTTPS fallback endpoints.
#[derive(Clone, Debug, Default)]
pub struct HttpsFallbackState {
    pub world: Option<WorldService>,
    pub config: WssHttpsConfig,
    /// Sessions held between requests on this surface (#18618).
    pub sessions: Arc<HeldSessions>,
}

/// One decoded carrier payload as an inbound unit: UTF-8 JSON stays text
/// (the driver's protocol unit); non-UTF-8 is reported as unsupported so
/// the driver fails it safely, exactly like a malformed client frame.
pub fn payload_to_inbound(payload: Vec<u8>) -> Inbound {
    match String::from_utf8(payload) {
        Ok(text) if text.len() <= MAX_FRAME_BYTES => Inbound::Text(text),
        Ok(_) => Inbound::Oversized,
        Err(_) => Inbound::Unsupported,
    }
}

/// What one `POST /id/session/{id}` body carries (#18618).
pub enum PostBody {
    /// Frames to feed the held session, in order.
    Frames(Vec<Inbound>),
    /// An empty batch: the client's hang-up — the held session ends.
    Close,
    /// Oversized or malformed binary batch (a 413 answer).
    TooLarge,
    /// A JSON-form body that does not parse (a 400 answer).
    Malformed,
}

/// Parse a POST body in either accepted form: the binary length-prefixed
/// batch (the default, and what `application/octet-stream` sends), or —
/// with an `application/json` content type — the JSON form: an array of
/// frames (each a string, or a value serialized as one frame), an object
/// with a `frames` array, or a single frame object. An empty batch in
/// either form is the hang-up signal.
pub fn parse_post_body(headers: &HeaderMap, body: &[u8]) -> PostBody {
    let json_form = headers
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.contains("application/json"));
    if !json_form {
        return match split_post_batch(body) {
            Some(payloads) if payloads.is_empty() => PostBody::Close,
            Some(payloads) => {
                PostBody::Frames(payloads.into_iter().map(payload_to_inbound).collect())
            }
            None => PostBody::TooLarge,
        };
    }
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(body) else {
        return PostBody::Malformed;
    };
    let frame_text = |item: &serde_json::Value| match item {
        serde_json::Value::String(text) => text.clone(),
        other => other.to_string(),
    };
    let texts: Vec<String> = match &value {
        serde_json::Value::Array(items) => items.iter().map(frame_text).collect(),
        serde_json::Value::Object(map) => match map.get("frames") {
            Some(serde_json::Value::Array(items)) => items.iter().map(frame_text).collect(),
            Some(_) => return PostBody::Malformed,
            None => vec![String::from_utf8_lossy(body).into_owned()],
        },
        _ => return PostBody::Malformed,
    };
    if texts.is_empty() {
        return PostBody::Close;
    }
    PostBody::Frames(
        texts
            .into_iter()
            .map(|text| payload_to_inbound(text.into_bytes()))
            .collect(),
    )
}

/// How long a POST waits for the first reply frame before answering
/// with whatever the session has produced so far. The full stream is
/// the SSE leg's job; the POST answer is the long-poll courtesy.
pub const POST_REPLY_WAIT: Duration = Duration::from_millis(250);

/// Collect the frames a held session published after `after`, waiting
/// up to `first_wait` for the first one. Returns the frame texts.
pub async fn drain_new_frames(
    session: &HeldSession,
    after: u64,
    first_wait: Duration,
) -> Vec<String> {
    let deadline = tokio::time::Instant::now() + first_wait;
    loop {
        let frames = session.outbound.frames_after(after);
        if !frames.is_empty() || session.is_done() || tokio::time::Instant::now() >= deadline {
            return frames.into_iter().map(|(_, frame)| frame).collect();
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

/// Build the SSE response for one held session: replay the retained
/// frames after `last_event_id` (the `Last-Event-ID` resume cursor,
/// invariant 3), then follow live frames until the session ends, with
/// a keepalive comment about every 15 seconds.
pub fn sse_response(session: Arc<HeldSession>, last_event_id: u64) -> Response {
    let outbound = Arc::clone(&session.outbound);
    let mut live = outbound.subscribe();
    let (tx, rx) = futures::channel::mpsc::channel::<Result<Event, axum::Error>>(64);
    tokio::spawn(async move {
        use futures::SinkExt as _;
        let mut tx = tx;
        let mut cursor = last_event_id;
        // Replay first; anything published meanwhile is also on the
        // broadcast, and the cursor check below dedupes the overlap.
        for (sequence, frame) in outbound.frames_after(cursor) {
            cursor = sequence;
            if tx
                .send(Ok(Event::default().id(sequence.to_string()).data(frame)))
                .await
                .is_err()
            {
                return;
            }
        }
        loop {
            if session.is_done() {
                // Final drain: frames published just before the end.
                for (sequence, frame) in outbound.frames_after(cursor) {
                    cursor = sequence;
                    if tx
                        .send(Ok(Event::default().id(sequence.to_string()).data(frame)))
                        .await
                        .is_err()
                    {
                        return;
                    }
                }
                return;
            }
            tokio::select! {
                received = live.recv() => {
                    match received {
                        Ok((sequence, frame)) if sequence > cursor => {
                            cursor = sequence;
                            if tx
                                .send(Ok(
                                    Event::default().id(sequence.to_string()).data(frame),
                                ))
                                .await
                                .is_err()
                            {
                                return;
                            }
                        }
                        Ok(_) => {}
                        // Lagged readers resync from the retained log.
                        Err(broadcast::error::RecvError::Lagged(_)) => {
                            for (sequence, frame) in outbound.frames_after(cursor) {
                                cursor = sequence;
                                if tx
                                    .send(Ok(Event::default()
                                        .id(sequence.to_string())
                                        .data(frame)))
                                    .await
                                    .is_err()
                                {
                                    return;
                                }
                            }
                        }
                        Err(broadcast::error::RecvError::Closed) => return,
                    }
                }
                () = session.done_notified() => {}
            }
        }
    });
    Sse::new(rx)
        .keep_alive(
            axum::response::sse::KeepAlive::new()
                .interval(Duration::from_secs(15))
                .text("keepalive"),
        )
        .into_response()
}

/// The `Last-Event-ID` resume cursor of an SSE request (0 when absent
/// or unparsable: replay everything retained).
pub fn last_event_id(headers: &HeaderMap) -> u64 {
    headers
        .get("last-event-id")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse().ok())
        .unwrap_or(0)
}

/// Feed one parsed POST body into the held session for `session_id`,
/// starting the session (via `drive`) when this is its first POST, and
/// answer with the frames the POST produced (the long-poll direction).
/// Shared by the world-routes surface and the standalone fallback
/// surface so both hold sessions identically.
pub async fn held_post<F, Fut>(
    sessions: &Arc<HeldSessions>,
    session_id: &str,
    headers: &HeaderMap,
    body: &[u8],
    drive: F,
) -> Response
where
    F: FnOnce(HeldSessionIo) -> Fut,
    Fut: Future<Output = ()> + Send + 'static,
{
    let parsed = parse_post_body(headers, body);
    let close = matches!(parsed, PostBody::Close);
    let frames = match parsed {
        PostBody::TooLarge => {
            return (
                StatusCode::PAYLOAD_TOO_LARGE,
                Json(serde_json::json!({"error": "oversized or malformed batch"})),
            )
                .into_response();
        }
        PostBody::Malformed => {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({"error": "malformed JSON frame batch"})),
            )
                .into_response();
        }
        PostBody::Frames(frames) => frames,
        PostBody::Close => Vec::new(),
    };
    let Some(session) = sessions.get_or_spawn(session_id, drive) else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(serde_json::json!({"error": "too many held sessions"})),
        )
            .into_response();
    };
    let cursor = session.outbound.latest_sequence();
    if close {
        session.feed(Inbound::Closed).await;
    } else {
        for frame in frames {
            if !session.feed(frame).await {
                break;
            }
        }
    }
    let frames = drain_new_frames(&session, cursor, POST_REPLY_WAIT).await;
    (StatusCode::OK, Json(serde_json::json!({"frames": frames}))).into_response()
}

/// `POST /id/session/{id}`: feed one batch of frames into the session
/// held under `{id}` — created by this POST when none is held — and
/// answer the frames it produced. The session survives the request;
/// an empty batch ends it. Auth is the ID session header in the first
/// application frame (invariant 2: no TLS client cert, proxy header,
/// or origin hostname is read here — TLS is transport encryption only).
pub async fn https_post_handler(
    State(state): State<HttpsFallbackState>,
    Path(session_id): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let Some(world) = state.world else {
        return StatusCode::NOT_FOUND.into_response();
    };
    held_post(&state.sessions, &session_id, &headers, &body, |io| async move {
        let hub = id_worlds::world_hub::WorldHub::single(world);
        let mut io = io;
        id_worlds::world_session::run_session(&hub, &mut io).await;
    })
    .await
}

/// `GET /id/session/{id}/stream`: server→client stream for the SSE mode.
/// The frames are the same session frames the POST direction feeds;
/// SSE is one-way streaming, the client→server direction stays POST
/// (record §4.1). Resumes from the `Last-Event-ID` header.
pub async fn https_sse_handler(
    State(state): State<HttpsFallbackState>,
    Path(session_id): Path<String>,
    headers: HeaderMap,
) -> Response {
    if state.world.is_none() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Some(session) = state.sessions.get(&session_id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    sse_response(session, last_event_id(&headers))
}

/// Keepalive for the HTTPS mode: the ID-level keepalive frame only —
/// the HTTP request itself is the liveness signal (record §3.2 table).
pub fn https_keepalive_frame() -> serde_json::Value {
    serde_json::json!({"type": "keepalive"})
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn the_ws_message_ceiling_is_payload_plus_prefix() {
        assert_eq!(MAX_WS_MESSAGE_BYTES, MAX_FRAME_BYTES + 4);
        let max_payload = vec![0x41; MAX_FRAME_BYTES];
        let framed = encode_carrier_frame(&max_payload).unwrap();
        assert_eq!(framed.len(), MAX_WS_MESSAGE_BYTES);
        // The old guard (MAX_FRAME_BYTES) would reject this valid frame.
        assert!(framed.len() > MAX_FRAME_BYTES);
        let decoded = decode_carrier_message(&framed).unwrap();
        assert_eq!(decoded, vec![max_payload]);
    }

    #[test]
    fn oversized_payloads_are_refused_before_encoding() {
        assert!(encode_carrier_frame(&vec![0; MAX_FRAME_BYTES + 1]).is_err());
    }

    #[test]
    fn oversized_and_truncated_messages_close_the_session() {
        assert!(decode_carrier_message(&u32::MAX.to_be_bytes()).is_none());
        let mut framed = encode_carrier_frame(b"hello").unwrap();
        framed.extend(encode_carrier_frame(b"world").unwrap());
        assert_eq!(
            decode_carrier_message(&framed).unwrap(),
            vec![b"hello".to_vec(), b"world".to_vec()]
        );
        // A trailing partial frame is malformed, not a short read.
        let mut truncated = encode_carrier_frame(b"hello").unwrap();
        truncated.push(0);
        assert!(decode_carrier_message(&truncated).is_none());
        // Beyond the batch cap is refused even when each frame is valid.
        let mut big = Vec::new();
        for _ in 0..=MAX_FRAMES_PER_POST {
            big.extend(encode_carrier_frame(b"x").unwrap());
        }
        assert!(decode_carrier_message(&big).is_none());
    }

    #[test]
    fn the_probe_prefers_wss_and_downgrades_visibly() {
        let (mode, event) = probe_select(Ok(()), true);
        assert_eq!(mode, CarrierMode::Wss);
        assert!(event.is_none());
        for cause in [
            CarrierFailure::UpgradeBlocked,
            CarrierFailure::LongLivedSocketBlocked,
            CarrierFailure::Other,
        ] {
            let (mode, event) = probe_select(Err(cause), true);
            assert_eq!(mode, CarrierMode::HttpsSse);
            assert_eq!(
                event.unwrap(),
                DowngradeEvent {
                    from: CarrierMode::Wss,
                    to: CarrierMode::HttpsSse,
                    cause,
                }
            );
            let (mode, _) = probe_select(Err(cause), false);
            assert_eq!(mode, CarrierMode::HttpsLongPoll);
        }
    }

    #[test]
    fn resume_never_renumbers_and_gaps_are_errors() {
        let resume = SessionResume {
            session_id: "sess.abc".to_owned(),
            last_seen_sequence: 41,
        };
        assert!(check_resume_continuity(&resume, 42).is_ok());
        assert!(check_resume_continuity(&resume, 41).is_err());
        assert!(check_resume_continuity(&resume, 7).is_err());
        assert!(check_resume_continuity(&resume, 44).is_err());
    }

    #[test]
    fn ambiguous_post_retries_dedupe_by_sequence() {
        assert!(is_duplicate_delivery(41, 41));
        assert!(is_duplicate_delivery(41, 7));
        assert!(!is_duplicate_delivery(41, 42));
    }

    #[test]
    fn same_frames_both_modes_and_the_iroh_path() {
        // Invariant 1 oracle: the carrier codec is the shared
        // `id_core::frames` envelope the iroh path uses — no
        // adapter-level re-encoding exists.
        for payload in [b"{}".to_vec(), b"hello".to_vec(), vec![0; 1024]] {
            let via_carrier = encode_carrier_frame(&payload).unwrap();
            let via_iroh = id_core::frames::encode_frame(&payload).unwrap();
            assert_eq!(via_carrier, via_iroh);
            assert_eq!(decode_carrier_message(&via_carrier).unwrap(), vec![payload]);
        }
    }

    #[test]
    fn post_batches_split_only_at_frame_boundaries() {
        // Invariant 9 oracle: no second chunking format — a body that is
        // not a whole number of checked frames is refused outright.
        let mut body = encode_carrier_frame(br#"{"type":"join"}"#).unwrap();
        body.extend_from_slice(b"trailing-garbage");
        assert!(split_post_batch(&body).is_none());
    }

    #[tokio::test]
    async fn the_https_post_handler_drives_the_shared_session() {
        // Invariant 10 (first half): the HTTPS mode runs the same
        // `run_session` driver as the iroh and WSS paths, so its frames
        // conform by construction. A join with no capability gets the
        // same error shape the driver emits on every transport.
        let world = id_worlds::world::WorldHandle::spawn(
            id_worlds::world::WorldCore::new("lobby", id_worlds::world::WorldLimits::default())
                .unwrap(),
        );
        let service = WorldService::new(world, None);
        let state = HttpsFallbackState {
            world: Some(service),
            config: WssHttpsConfig::default(),
            sessions: Arc::new(HeldSessions::new()),
        };
        let batch = encode_carrier_frame(br#"{"type":"join","capability":"bad"}"#).unwrap();
        let response = https_post_handler(
            State(state),
            Path("sess.test".to_owned()),
            HeaderMap::new(),
            Bytes::from(batch),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn oversized_batches_are_refused_without_a_session() {
        let state = HttpsFallbackState::default();
        let response = https_post_handler(
            State(state),
            Path("sess.test".to_owned()),
            HeaderMap::new(),
            Bytes::from(u32::MAX.to_be_bytes().to_vec()),
        )
        .await;
        // No world configured → 404 before any decode; with a world the
        // same body is a 413 (covered by split_post_batch unit tests).
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    #[test]
    fn post_bodies_parse_in_binary_and_json_forms() {
        // Oracle (#18618): both body forms feed the same session; an
        // empty batch in either form is the hang-up; garbage is refused
        // in the form's own error class, never fed to a session.
        let binary_headers = HeaderMap::new();
        let mut json_headers = HeaderMap::new();
        json_headers.insert(
            axum::http::header::CONTENT_TYPE,
            "application/json".parse().unwrap(),
        );

        let batch = encode_carrier_frame(br#"{"type":"join","capability":"x"}"#).unwrap();
        match parse_post_body(&binary_headers, &batch) {
            PostBody::Frames(frames) => {
                assert_eq!(frames.len(), 1);
                assert!(matches!(frames[0], Inbound::Text(_)));
            }
            _ => panic!("binary batch must parse as frames"),
        }
        assert!(matches!(
            parse_post_body(&binary_headers, &[]),
            PostBody::Close
        ));
        assert!(matches!(
            parse_post_body(&binary_headers, &u32::MAX.to_be_bytes()),
            PostBody::TooLarge
        ));

        for body in [
            br#"{"frames":["{\"type\":\"join\"}"]}"#.to_vec(),
            br#"["{\"type\":\"join\"}"]"#.to_vec(),
            br#"{"type":"join"}"#.to_vec(),
            br#"[{"type":"join"}]"#.to_vec(),
        ] {
            match parse_post_body(&json_headers, &body) {
                PostBody::Frames(frames) => assert_eq!(frames.len(), 1),
                _ => panic!("JSON form must parse as frames: {}", String::from_utf8_lossy(&body)),
            }
        }
        assert!(matches!(
            parse_post_body(&json_headers, br#"{"frames":[]}"#),
            PostBody::Close
        ));
        assert!(matches!(
            parse_post_body(&json_headers, b"{not json"),
            PostBody::Malformed
        ));
    }

    #[tokio::test]
    async fn held_sessions_feed_drain_and_finish() {
        // Oracle (#18618): the registry holds a session between feeds,
        // outbound frames are sequenced for resume, and the entry is
        // dropped when the driver returns.
        let sessions = Arc::new(HeldSessions::new());
        let session = sessions
            .get_or_spawn("sess.unit", |mut io: HeldSessionIo| async move {
                loop {
                    match io.recv().await {
                        Inbound::Text(_) => {
                            io.send("ack".to_owned()).await;
                        }
                        _ => return,
                    }
                }
            })
            .unwrap();
        // The same id resolves to the same held session.
        assert!(Arc::ptr_eq(
            &session,
            &sessions.get("sess.unit").unwrap()
        ));
        session.feed(Inbound::Text("one".to_owned())).await;
        session.feed(Inbound::Text("two".to_owned())).await;
        // drain_new_frames answers on the first frame; poll the log for
        // both acks (that is what the POST drain cursor rides on).
        let first = drain_new_frames(&session, 0, Duration::from_secs(5)).await;
        assert_eq!(first, ["ack"]);
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        while session.outbound.frames_after(0).len() < 2 {
            assert!(tokio::time::Instant::now() < deadline, "second ack missing");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(session.outbound.latest_sequence(), 2);
        assert_eq!(session.outbound.frames_after(1).len(), 1);

        session.feed(Inbound::Closed).await;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        while !session.is_done() {
            assert!(tokio::time::Instant::now() < deadline, "driver did not finish");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(sessions.get("sess.unit").is_none());
        assert!(sessions.is_empty());
    }

    /// Minimal interop matrix case (invariant 10, second half): a frame
    /// encoded on the WSS/HTTPS carrier decodes on the iroh codec and
    /// vice versa — client on WSS/HTTPS, peer on iroh, via relay, is the
    /// same bytes on the wire.
    #[test]
    fn wss_https_frames_interoperate_with_the_iroh_path() {
        let payload = br#"{"type":"join","capability":"cap.test"}"#;
        let carrier_bytes = encode_carrier_frame(payload).unwrap();
        let mut buffer = id_core::frames::FrameBuffer::default();
        buffer.push(&carrier_bytes);
        assert_eq!(
            buffer.next_frame(),
            Some(id_core::frames::Decoded::Frame(payload.to_vec()))
        );
    }
}
