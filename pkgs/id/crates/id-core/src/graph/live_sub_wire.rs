//! `GraphSub` v1 wire messages (second slice of #21460).
//!
//! The frames a client and a host exchange, a host session that turns
//! client frames into [`LiveSubHost`] calls, and a client mirror that
//! applies host frames with the anti-equivocation checks of
//! [`CursorTracker`].
//!
//! Design: `doc/2026-12-02T19-30-00Z_research_track-c-graph-query-ocap/README.md`
//! §1.2, "Subscription Lifecycle State Machine". Like the core, this
//! module does no I/O; a carrier moves the encoded bytes. It pins:
//!
//! - **Strict frames.** A frame is one version byte and a postcard body,
//!   at most [`MAX_FRAME_BYTES`]. Decoding refuses another version,
//!   an oversized frame and trailing bytes.
//! - **The `VisKey` comes from the capability, never from the client.** A
//!   [`SubRegister`] carries an opaque query and capability proof; the
//!   host's [`CapVerifier`] derives the [`VisKey`] from them, so a client
//!   cannot name a scope it was not granted.
//! - **Sessions steer only their own subscriptions.** Credits,
//!   resnapshot and cancel for a subscription another session
//!   registered, an unknown one, or a refused registration all get the
//!   same [`Refusal::Unavailable`], so probing reveals nothing.
//! - **Clients fail closed.** [`ClientMirror`] applies a batch only
//!   when it extends the tracked watermark, and only when every
//!   `~Update` and `-Retract` matches the rows it already holds.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::live_sub::{
    CausalWatermark, CursorTracker, DeltaBatch, DeltaOp, EndReason, GapReason, LiveSubHost,
    Registration, Row, SubError, SubEvent, SubId, Support, VisKey,
};

/// The wire version this module speaks.
pub const WIRE_VERSION: u8 = 1;

/// The largest frame either side encodes or decodes.
pub const MAX_FRAME_BYTES: usize = 4 * 1024 * 1024;

/// The most rows a snapshot page may carry; larger requests are clamped.
pub const MAX_PAGE_ROWS: u32 = 1024;

/// The most frames one [`HostSession::pump`] produces for a subscription.
pub const PUMP_BUDGET: usize = 64;

/// A subscription request on the wire.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SubRegister {
    /// The query, in the query IR (opaque to this layer).
    pub query_ir: Vec<u8>,
    /// The capability proof that authorizes the query.
    pub cap_proof: Vec<u8>,
    /// Where to resume, if the client saved a watermark.
    pub resume: Option<CausalWatermark>,
    /// Batches the client accepts before granting more.
    pub initial_credits: u64,
    /// Rows per snapshot page (clamped to [`MAX_PAGE_ROWS`]).
    pub page_rows: u32,
}

/// Client to host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum ClientFrame {
    /// Open a subscription.
    Register(SubRegister),
    /// Grant more batch credits.
    Credits {
        /// The subscription.
        sub_id: SubId,
        /// Credits to add.
        credits: u64,
    },
    /// Take a fresh snapshot after a gap reset.
    Resnapshot {
        /// The subscription.
        sub_id: SubId,
    },
    /// End the subscription.
    Cancel {
        /// The subscription.
        sub_id: SubId,
    },
}

/// Why the host refused a client frame. Deliberately coarse.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Refusal {
    /// Unknown, foreign or unauthorized: the same answer for all three.
    Unavailable,
    /// The resume cursor disagrees with the view's history at this
    /// sequence (equivocation evidence).
    CursorMismatch(u64),
    /// The resume cursor is past the view's head.
    CursorAhead {
        /// The cursor's sequence.
        cursor: u64,
        /// The view's head.
        head: u64,
    },
    /// The request was malformed (a page size of 0, a bad frame).
    Malformed,
    /// The host failed internally.
    Internal,
}

/// Host to client.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum HostFrame {
    /// The registration was accepted under this id.
    Registered {
        /// The new subscription.
        sub_id: SubId,
    },
    /// One snapshot page.
    SnapshotPage {
        /// The subscription.
        sub_id: SubId,
        /// The page's rows, in key order.
        rows: Vec<Row>,
        /// The snapshot's watermark.
        watermark: CausalWatermark,
        /// Whether this is the last page.
        complete: bool,
        /// Whether this snapshot replaces a refused resume or a gap.
        reset: bool,
    },
    /// The resume was honoured; batches after `from_seq` follow.
    Resumed {
        /// The subscription.
        sub_id: SubId,
        /// The sequence resumed after.
        from_seq: u64,
    },
    /// One delta batch.
    Delta {
        /// The subscription.
        sub_id: SubId,
        /// The batch.
        batch: std::sync::Arc<DeltaBatch>,
        /// Credits left after this batch.
        credits_remaining: u64,
    },
    /// The subscription is current as of `watermark`.
    Heartbeat {
        /// The subscription.
        sub_id: SubId,
        /// The view's head.
        watermark: CausalWatermark,
    },
    /// Batches wait but the client has no credits.
    Stalled {
        /// The subscription.
        sub_id: SubId,
        /// Batches waiting.
        pending: u64,
    },
    /// The client must send [`ClientFrame::Resnapshot`].
    GapReset {
        /// The subscription.
        sub_id: SubId,
        /// Why.
        reason: GapReason,
    },
    /// The subscription has ended.
    Terminated {
        /// The subscription.
        sub_id: SubId,
        /// Why.
        reason: EndReason,
    },
    /// The client frame was refused.
    Refused {
        /// The subscription the refused frame named, if any.
        sub_id: Option<SubId>,
        /// Why.
        refusal: Refusal,
    },
}

/// Why a frame could not be encoded or decoded.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum WireError {
    /// The frame is larger than [`MAX_FRAME_BYTES`].
    #[error("frame of {0} bytes exceeds the limit")]
    TooLarge(usize),
    /// The frame is empty.
    #[error("empty frame")]
    Empty,
    /// The frame speaks another wire version.
    #[error("unsupported wire version {0}")]
    Version(u8),
    /// Bytes follow the frame body.
    #[error("{0} trailing bytes after the frame")]
    Trailing(usize),
    /// The body does not decode.
    #[error("decode: {0}")]
    Decode(String),
    /// The body does not encode.
    #[error("encode: {0}")]
    Encode(String),
}

fn encode<T: Serialize>(frame: &T) -> Result<Vec<u8>, WireError> {
    let mut out = vec![WIRE_VERSION];
    let body = postcard::to_allocvec(frame).map_err(|err| WireError::Encode(err.to_string()))?;
    out.extend_from_slice(&body);
    if out.len() > MAX_FRAME_BYTES {
        return Err(WireError::TooLarge(out.len()));
    }
    Ok(out)
}

fn decode<'a, T: Deserialize<'a>>(bytes: &'a [u8]) -> Result<T, WireError> {
    if bytes.len() > MAX_FRAME_BYTES {
        return Err(WireError::TooLarge(bytes.len()));
    }
    let (&version, body) = bytes.split_first().ok_or(WireError::Empty)?;
    if version != WIRE_VERSION {
        return Err(WireError::Version(version));
    }
    let (frame, rest) =
        postcard::take_from_bytes(body).map_err(|err| WireError::Decode(err.to_string()))?;
    if !rest.is_empty() {
        return Err(WireError::Trailing(rest.len()));
    }
    Ok(frame)
}

impl ClientFrame {
    /// Encodes the frame.
    ///
    /// # Errors
    ///
    /// [`WireError::Encode`] or [`WireError::TooLarge`].
    pub fn encode(&self) -> Result<Vec<u8>, WireError> {
        encode(self)
    }

    /// Decodes a frame.
    ///
    /// # Errors
    ///
    /// Any [`WireError`] other than `Encode`.
    pub fn decode(bytes: &[u8]) -> Result<Self, WireError> {
        decode(bytes)
    }
}

impl HostFrame {
    /// Encodes the frame.
    ///
    /// # Errors
    ///
    /// [`WireError::Encode`] or [`WireError::TooLarge`].
    pub fn encode(&self) -> Result<Vec<u8>, WireError> {
        encode(self)
    }

    /// Decodes a frame.
    ///
    /// # Errors
    ///
    /// Any [`WireError`] other than `Encode`.
    pub fn decode(bytes: &[u8]) -> Result<Self, WireError> {
        decode(bytes)
    }

    /// The subscription the frame is about, if any.
    #[must_use]
    pub const fn sub_id(&self) -> Option<SubId> {
        match self {
            Self::Registered { sub_id }
            | Self::SnapshotPage { sub_id, .. }
            | Self::Resumed { sub_id, .. }
            | Self::Delta { sub_id, .. }
            | Self::Heartbeat { sub_id, .. }
            | Self::Stalled { sub_id, .. }
            | Self::GapReset { sub_id, .. }
            | Self::Terminated { sub_id, .. } => Some(*sub_id),
            Self::Refused { sub_id, .. } => *sub_id,
        }
    }
}

/// Derives the visibility scope of a query from its capability proof.
/// `None` refuses the registration.
pub trait CapVerifier {
    /// The scope the proof grants for the query, or `None`.
    fn vis_key(&self, query_ir: &[u8], cap_proof: &[u8]) -> Option<VisKey>;
}

impl<F: Fn(&[u8], &[u8]) -> Option<VisKey>> CapVerifier for F {
    fn vis_key(&self, query_ir: &[u8], cap_proof: &[u8]) -> Option<VisKey> {
        self(query_ir, cap_proof)
    }
}

const fn refusal_of(err: &SubError) -> Refusal {
    match err {
        SubError::UnknownSub(_) => Refusal::Unavailable,
        SubError::CursorMismatch(seq) => Refusal::CursorMismatch(*seq),
        SubError::CursorAhead { cursor, head } => Refusal::CursorAhead {
            cursor: *cursor,
            head: *head,
        },
        SubError::EmptyPage => Refusal::Malformed,
        SubError::Encode(_) => Refusal::Internal,
    }
}

fn frame_of(sub_id: SubId, event: SubEvent) -> HostFrame {
    match event {
        SubEvent::SnapshotPage {
            rows,
            watermark,
            complete,
            reset,
        } => HostFrame::SnapshotPage {
            sub_id,
            rows,
            watermark,
            complete,
            reset,
        },
        SubEvent::Resumed { from_seq } => HostFrame::Resumed { sub_id, from_seq },
        SubEvent::Delta {
            batch,
            credits_remaining,
        } => HostFrame::Delta {
            sub_id,
            batch,
            credits_remaining,
        },
        SubEvent::Heartbeat { watermark } => HostFrame::Heartbeat { sub_id, watermark },
        SubEvent::Stalled { pending } => HostFrame::Stalled {
            sub_id,
            pending: u64::try_from(pending).unwrap_or(u64::MAX),
        },
        SubEvent::GapReset { reason } => HostFrame::GapReset { sub_id, reason },
        SubEvent::Terminated { reason } => HostFrame::Terminated { sub_id, reason },
    }
}

/// One client connection on the host: the subscriptions it registered
/// and the last resting frame each was told, so a repeat is not resent.
#[derive(Debug, Default)]
pub struct HostSession {
    owned: BTreeSet<SubId>,
    last_rest: BTreeMap<SubId, HostFrame>,
}

impl HostSession {
    /// A session with no subscriptions.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The subscriptions this session registered and has not ended.
    #[must_use]
    pub const fn owned(&self) -> &BTreeSet<SubId> {
        &self.owned
    }

    /// Handles one encoded client frame and returns the host frames to
    /// send back. A frame that does not decode is refused as
    /// [`Refusal::Malformed`].
    pub fn handle_bytes(
        &mut self,
        host: &mut LiveSubHost,
        verifier: &impl CapVerifier,
        bytes: &[u8],
    ) -> Vec<HostFrame> {
        match ClientFrame::decode(bytes) {
            Ok(frame) => self.handle(host, verifier, frame),
            Err(_) => vec![HostFrame::Refused {
                sub_id: None,
                refusal: Refusal::Malformed,
            }],
        }
    }

    /// Handles one client frame and returns the host frames to send
    /// back, including whatever the subscription can now deliver.
    pub fn handle(
        &mut self,
        host: &mut LiveSubHost,
        verifier: &impl CapVerifier,
        frame: ClientFrame,
    ) -> Vec<HostFrame> {
        match frame {
            ClientFrame::Register(request) => self.register(host, verifier, &request),
            ClientFrame::Credits { sub_id, credits } => {
                self.steer(host, sub_id, |host| host.grant_credits(sub_id, credits))
            }
            ClientFrame::Resnapshot { sub_id } => {
                self.steer(host, sub_id, |host| host.resnapshot(sub_id))
            }
            ClientFrame::Cancel { sub_id } => {
                self.steer(host, sub_id, |host| host.end(sub_id, EndReason::Cancelled))
            }
        }
    }

    fn register(
        &mut self,
        host: &mut LiveSubHost,
        verifier: &impl CapVerifier,
        request: &SubRegister,
    ) -> Vec<HostFrame> {
        let Some(vis_key) = verifier.vis_key(&request.query_ir, &request.cap_proof) else {
            return vec![HostFrame::Refused {
                sub_id: None,
                refusal: Refusal::Unavailable,
            }];
        };
        let page_rows = request.page_rows.min(MAX_PAGE_ROWS);
        let registration = Registration {
            vis_key,
            initial_credits: request.initial_credits,
            resume: request.resume,
            page_rows: usize::try_from(page_rows).unwrap_or(usize::MAX),
        };
        match host.register(registration) {
            Ok(sub_id) => {
                self.owned.insert(sub_id);
                let mut out = vec![HostFrame::Registered { sub_id }];
                out.extend(self.pump(host, sub_id));
                out
            }
            Err(err) => vec![HostFrame::Refused {
                sub_id: None,
                refusal: refusal_of(&err),
            }],
        }
    }

    fn steer(
        &mut self,
        host: &mut LiveSubHost,
        sub_id: SubId,
        call: impl FnOnce(&mut LiveSubHost) -> Result<(), SubError>,
    ) -> Vec<HostFrame> {
        if !self.owned.contains(&sub_id) {
            return vec![HostFrame::Refused {
                sub_id: Some(sub_id),
                refusal: Refusal::Unavailable,
            }];
        }
        if let Err(err) = call(host) {
            return vec![HostFrame::Refused {
                sub_id: Some(sub_id),
                refusal: refusal_of(&err),
            }];
        }
        self.last_rest.remove(&sub_id);
        self.pump(host, sub_id)
    }

    /// Drains what one subscription can deliver now: snapshot pages,
    /// a resume notice and credited batches, up to [`PUMP_BUDGET`]
    /// frames, then one resting frame (heartbeat, stalled, gap reset or
    /// terminated) unless it repeats the last one this session sent. A
    /// heartbeat is sent only when nothing else was. A terminated
    /// subscription is released from the host and the session.
    pub fn pump(&mut self, host: &mut LiveSubHost, sub_id: SubId) -> Vec<HostFrame> {
        if !self.owned.contains(&sub_id) {
            return Vec::new();
        }
        let mut out = Vec::new();
        for _ in 0..PUMP_BUDGET {
            let event = match host.poll(sub_id) {
                Ok(event) => event,
                Err(err) => {
                    self.forget(sub_id);
                    out.push(HostFrame::Refused {
                        sub_id: Some(sub_id),
                        refusal: refusal_of(&err),
                    });
                    return out;
                }
            };
            let resting = matches!(
                event,
                SubEvent::Heartbeat { .. }
                    | SubEvent::Stalled { .. }
                    | SubEvent::GapReset { .. }
                    | SubEvent::Terminated { .. }
            );
            let frame = frame_of(sub_id, event);
            if !resting {
                self.last_rest.remove(&sub_id);
                out.push(frame);
                continue;
            }
            if let HostFrame::Terminated { .. } = frame {
                self.forget(sub_id);
                host.release(sub_id);
                out.push(frame);
                return out;
            }
            let heartbeat_after_progress =
                matches!(frame, HostFrame::Heartbeat { .. }) && !out.is_empty();
            if !heartbeat_after_progress && self.last_rest.get(&sub_id) != Some(&frame) {
                self.last_rest.insert(sub_id, frame.clone());
                out.push(frame);
            }
            return out;
        }
        out
    }

    /// Pumps every subscription this session owns, in id order (after
    /// a commit, say).
    pub fn pump_all(&mut self, host: &mut LiveSubHost) -> Vec<HostFrame> {
        let ids = self.owned.clone();
        ids.into_iter()
            .flat_map(|sub_id| self.pump(host, sub_id))
            .collect()
    }

    fn forget(&mut self, sub_id: SubId) {
        self.owned.remove(&sub_id);
        self.last_rest.remove(&sub_id);
    }
}

/// Why a [`ClientMirror`] refused a frame.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum MirrorError {
    /// The frame is for another subscription.
    #[error("frame for subscription {0}, mirror follows another")]
    OtherSub(SubId),
    /// A batch arrived before a complete snapshot or resume.
    #[error("batch before the mirror was synced")]
    NotSynced,
    /// A snapshot page's watermark disagrees with the earlier pages.
    #[error("snapshot pages disagree on the watermark")]
    SnapshotSplit,
    /// The batch does not extend the tracked watermark.
    #[error(transparent)]
    Cursor(#[from] SubError),
    /// A delta disagrees with the mirrored rows.
    #[error("delta for a row the mirror does not hold as stated")]
    Diverged,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct MirrorRow {
    value: Vec<u8>,
    support: Vec<Support>,
}

/// The client half: a local copy of one subscription's rows, kept by
/// applying host frames, that refuses anything inconsistent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientMirror {
    sub_id: SubId,
    rows: BTreeMap<Vec<u8>, MirrorRow>,
    staging: Option<(CausalWatermark, BTreeMap<Vec<u8>, MirrorRow>)>,
    tracker: Option<CursorTracker>,
    needs_snapshot: bool,
    ended: Option<EndReason>,
}

impl ClientMirror {
    /// A mirror for `sub_id`, starting empty. `resume` is the saved
    /// watermark the registration resumed from, with the rows saved
    /// alongside it; pass `None` and no rows for a fresh snapshot.
    #[must_use]
    pub fn new(sub_id: SubId, resume: Option<CausalWatermark>, saved: Vec<Row>) -> Self {
        Self {
            sub_id,
            rows: saved
                .into_iter()
                .map(|row| {
                    (
                        row.key,
                        MirrorRow {
                            value: row.value,
                            support: row.support,
                        },
                    )
                })
                .collect(),
            staging: None,
            tracker: resume.map(CursorTracker::new),
            needs_snapshot: false,
            ended: None,
        }
    }

    /// The mirrored rows, in key order.
    #[must_use]
    pub fn rows(&self) -> Vec<Row> {
        self.rows
            .iter()
            .map(|(key, row)| Row {
                key: key.clone(),
                value: row.value.clone(),
                support: row.support.clone(),
            })
            .collect()
    }

    /// The watermark to save for a resume, once synced.
    #[must_use]
    pub fn watermark(&self) -> Option<CausalWatermark> {
        self.tracker.map(|tracker| tracker.watermark())
    }

    /// Whether the host asked for a fresh snapshot.
    #[must_use]
    pub const fn needs_snapshot(&self) -> bool {
        self.needs_snapshot
    }

    /// Why the subscription ended, if it did.
    #[must_use]
    pub const fn ended(&self) -> Option<EndReason> {
        self.ended
    }

    /// Applies one host frame. A refused frame leaves the mirror as it
    /// was.
    ///
    /// # Errors
    ///
    /// See [`MirrorError`].
    pub fn apply(&mut self, frame: &HostFrame) -> Result<(), MirrorError> {
        if let Some(id) = frame.sub_id()
            && id != self.sub_id
        {
            return Err(MirrorError::OtherSub(id));
        }
        match frame {
            HostFrame::SnapshotPage {
                rows,
                watermark,
                complete,
                ..
            } => self.snapshot_page(rows, *watermark, *complete),
            HostFrame::Delta { batch, .. } => self.delta(batch),
            HostFrame::GapReset { .. } => {
                self.needs_snapshot = true;
                self.staging = None;
                Ok(())
            }
            HostFrame::Terminated { reason, .. } => {
                self.ended = Some(*reason);
                Ok(())
            }
            HostFrame::Registered { .. }
            | HostFrame::Resumed { .. }
            | HostFrame::Heartbeat { .. }
            | HostFrame::Stalled { .. }
            | HostFrame::Refused { .. } => Ok(()),
        }
    }

    fn snapshot_page(
        &mut self,
        rows: &[Row],
        watermark: CausalWatermark,
        complete: bool,
    ) -> Result<(), MirrorError> {
        let (staged_watermark, staged) = self
            .staging
            .get_or_insert_with(|| (watermark, BTreeMap::new()));
        if *staged_watermark != watermark {
            self.staging = None;
            return Err(MirrorError::SnapshotSplit);
        }
        for row in rows {
            staged.insert(
                row.key.clone(),
                MirrorRow {
                    value: row.value.clone(),
                    support: row.support.clone(),
                },
            );
        }
        if complete && let Some((watermark, staged)) = self.staging.take() {
            self.rows = staged;
            self.tracker = Some(CursorTracker::new(watermark));
            self.needs_snapshot = false;
        }
        Ok(())
    }

    fn delta(&mut self, batch: &DeltaBatch) -> Result<(), MirrorError> {
        let mut tracker = self.tracker.ok_or(MirrorError::NotSynced)?;
        if self.needs_snapshot || self.staging.is_some() {
            return Err(MirrorError::NotSynced);
        }
        tracker.accept(batch)?;
        let mut next = self.rows.clone();
        for op in batch.ops.iter() {
            apply_op(&mut next, op)?;
        }
        self.rows = next;
        self.tracker = Some(tracker);
        Ok(())
    }
}

fn apply_op(rows: &mut BTreeMap<Vec<u8>, MirrorRow>, op: &DeltaOp) -> Result<(), MirrorError> {
    match op {
        DeltaOp::Insert {
            key,
            value,
            support,
        } => {
            if rows.contains_key(key) {
                return Err(MirrorError::Diverged);
            }
            rows.insert(
                key.clone(),
                MirrorRow {
                    value: value.clone(),
                    support: support.clone(),
                },
            );
        }
        DeltaOp::Retract { key, removed } => {
            if rows.get(key).is_none_or(|row| &row.support != removed) {
                return Err(MirrorError::Diverged);
            }
            rows.remove(key);
        }
        DeltaOp::Update {
            key,
            old,
            new,
            support,
        } => {
            let row = rows.get_mut(key).ok_or(MirrorError::Diverged)?;
            if &row.value != old {
                return Err(MirrorError::Diverged);
            }
            row.value.clone_from(new);
            row.support.clone_from(support);
        }
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::super::live_sub::{Change, HostConfig};
    use super::*;

    const KEY_A: VisKey = [0xA; 32];
    const KEY_B: VisKey = [0xB; 32];

    fn host() -> LiveSubHost {
        LiveSubHost::new(HostConfig {
            store_epoch: 3,
            retention: 16,
            ring_cap: 8,
        })
    }

    /// Grants scope A for proof "a" and scope B for proof "b".
    fn verifier(_query: &[u8], proof: &[u8]) -> Option<VisKey> {
        match proof {
            b"a" => Some(KEY_A),
            b"b" => Some(KEY_B),
            _ => None,
        }
    }

    fn sup(n: u8) -> Support {
        Support {
            envelope: [n; 32],
            index: u32::from(n),
        }
    }

    fn assert_change(key: &str, value: &str, n: u8) -> Change {
        Change::Assert {
            key: key.as_bytes().to_vec(),
            value: value.as_bytes().to_vec(),
            support: sup(n),
        }
    }

    fn withdraw(key: &str, n: u8) -> Change {
        Change::Withdraw {
            key: key.as_bytes().to_vec(),
            support: sup(n),
        }
    }

    fn register_bytes(proof: &[u8], resume: Option<CausalWatermark>, credits: u64) -> Vec<u8> {
        ClientFrame::Register(SubRegister {
            query_ir: b"q".to_vec(),
            cap_proof: proof.to_vec(),
            resume,
            initial_credits: credits,
            page_rows: 2,
        })
        .encode()
        .unwrap()
    }

    /// Sends frames through bytes into a mirror, as a carrier would.
    fn feed(mirror: &mut ClientMirror, frames: &[HostFrame]) {
        for frame in frames {
            let decoded = HostFrame::decode(&frame.encode().unwrap()).unwrap();
            assert_eq!(&decoded, frame);
            mirror.apply(&decoded).unwrap();
        }
    }

    fn registered_id(frames: &[HostFrame]) -> SubId {
        match frames.first() {
            Some(HostFrame::Registered { sub_id }) => *sub_id,
            other => panic!("expected Registered, got {other:?}"),
        }
    }

    #[test]
    fn frames_round_trip_and_decoding_is_strict() {
        let frame = ClientFrame::Credits {
            sub_id: 9,
            credits: 4,
        };
        let bytes = frame.encode().unwrap();
        assert_eq!(bytes[0], WIRE_VERSION);
        assert_eq!(ClientFrame::decode(&bytes).unwrap(), frame);

        let mut wrong_version = bytes.clone();
        wrong_version[0] = 2;
        assert_eq!(
            ClientFrame::decode(&wrong_version),
            Err(WireError::Version(2))
        );
        let mut trailing = bytes;
        trailing.push(0);
        assert_eq!(ClientFrame::decode(&trailing), Err(WireError::Trailing(1)));
        assert_eq!(ClientFrame::decode(&[]), Err(WireError::Empty));
        assert!(matches!(
            ClientFrame::decode(&[WIRE_VERSION, 0xFF]),
            Err(WireError::Decode(_))
        ));
        let oversized = vec![WIRE_VERSION; MAX_FRAME_BYTES + 1];
        assert_eq!(
            ClientFrame::decode(&oversized),
            Err(WireError::TooLarge(MAX_FRAME_BYTES + 1))
        );
        let huge = HostFrame::SnapshotPage {
            sub_id: 1,
            rows: vec![Row {
                key: vec![0; MAX_FRAME_BYTES],
                value: Vec::new(),
                support: Vec::new(),
            }],
            watermark: host().head(&KEY_A),
            complete: true,
            reset: false,
        };
        assert!(matches!(huge.encode(), Err(WireError::TooLarge(_))));
    }

    #[test]
    fn mirror_follows_snapshot_and_deltas_end_to_end() {
        let mut host = host();
        host.commit(
            KEY_A,
            vec![
                assert_change("a", "1", 1),
                assert_change("b", "2", 2),
                assert_change("c", "3", 3),
            ],
        )
        .unwrap();
        let mut session = HostSession::new();
        let frames = session.handle_bytes(&mut host, &verifier, &register_bytes(b"a", None, 8));
        let sub_id = registered_id(&frames);
        // Two snapshot pages of two rows and one, then no heartbeat
        // because progress was made.
        assert_eq!(
            frames
                .iter()
                .filter(|f| matches!(f, HostFrame::SnapshotPage { .. }))
                .count(),
            2
        );
        assert!(
            !frames
                .iter()
                .any(|f| matches!(f, HostFrame::Heartbeat { .. }))
        );
        let mut mirror = ClientMirror::new(sub_id, None, Vec::new());
        feed(&mut mirror, &frames);
        assert_eq!(mirror.rows(), host_rows(&mut host, &KEY_A));

        host.commit(
            KEY_A,
            vec![
                assert_change("b", "2", 4),
                withdraw("a", 1),
                assert_change("c", "9", 3),
                assert_change("d", "4", 5),
            ],
        )
        .unwrap();
        host.commit(KEY_A, vec![withdraw("b", 2)]).unwrap();
        let frames = session.pump_all(&mut host);
        assert_eq!(
            frames
                .iter()
                .filter(|f| matches!(f, HostFrame::Delta { .. }))
                .count(),
            2
        );
        feed(&mut mirror, &frames);
        assert_eq!(mirror.rows(), host_rows(&mut host, &KEY_A));
        assert_eq!(mirror.watermark(), Some(host.head(&KEY_A)));

        // Idle: one heartbeat, then nothing more until something changes.
        let idle = session.pump_all(&mut host);
        assert_eq!(
            idle,
            vec![HostFrame::Heartbeat {
                sub_id,
                watermark: host.head(&KEY_A)
            }]
        );
        assert_eq!(session.pump_all(&mut host), Vec::new());
    }

    /// The host's current rows for a scope, read through a fresh
    /// subscription.
    fn host_rows(host: &mut LiveSubHost, key: &VisKey) -> Vec<Row> {
        let id = host
            .register(Registration {
                vis_key: *key,
                initial_credits: 0,
                resume: None,
                page_rows: 1024,
            })
            .unwrap();
        let rows = match host.poll(id).unwrap() {
            SubEvent::SnapshotPage { rows, .. } => rows,
            other => panic!("expected a snapshot, got {other:?}"),
        };
        host.end(id, EndReason::Cancelled).unwrap();
        assert!(host.release(id));
        rows
    }

    #[test]
    fn scope_comes_from_the_verifier_and_refusals_are_uniform() {
        let mut host = host();
        host.commit(KEY_B, vec![assert_change("secret", "x", 1)])
            .unwrap();
        let mut alice = HostSession::new();
        let mut mallory = HostSession::new();
        let alice_id = registered_id(&alice.handle_bytes(
            &mut host,
            &verifier,
            &register_bytes(b"b", None, 4),
        ));

        // A bad proof, an unknown id and another session's id all get the
        // same coarse refusal.
        let refused = mallory.handle_bytes(&mut host, &verifier, &register_bytes(b"x", None, 4));
        assert_eq!(
            refused,
            vec![HostFrame::Refused {
                sub_id: None,
                refusal: Refusal::Unavailable
            }]
        );
        for frame in [
            ClientFrame::Credits {
                sub_id: alice_id,
                credits: 1,
            },
            ClientFrame::Cancel { sub_id: alice_id },
            ClientFrame::Resnapshot { sub_id: alice_id },
            ClientFrame::Cancel { sub_id: 999 },
        ] {
            let sub_id = match &frame {
                ClientFrame::Credits { sub_id, .. }
                | ClientFrame::Cancel { sub_id }
                | ClientFrame::Resnapshot { sub_id } => *sub_id,
                ClientFrame::Register(_) => unreachable!(),
            };
            assert_eq!(
                mallory.handle(&mut host, &verifier, frame),
                vec![HostFrame::Refused {
                    sub_id: Some(sub_id),
                    refusal: Refusal::Unavailable
                }]
            );
        }
        // Mallory's cancel did not end Alice's subscription.
        assert!(alice.owned().contains(&alice_id));
        host.commit(KEY_B, vec![assert_change("secret", "y", 2)])
            .unwrap();
        assert!(
            alice
                .pump(&mut host, alice_id)
                .iter()
                .any(|f| matches!(f, HostFrame::Delta { .. }))
        );

        // Garbage bytes are malformed, not a crash.
        assert_eq!(
            mallory.handle_bytes(&mut host, &verifier, &[WIRE_VERSION, 0xFF]),
            vec![HostFrame::Refused {
                sub_id: None,
                refusal: Refusal::Malformed
            }]
        );
    }

    #[test]
    fn credits_stall_and_resume_delivery() {
        let mut host = host();
        let mut session = HostSession::new();
        let frames = session.handle_bytes(&mut host, &verifier, &register_bytes(b"a", None, 1));
        let sub_id = registered_id(&frames);
        let mut mirror = ClientMirror::new(sub_id, None, Vec::new());
        feed(&mut mirror, &frames);
        for n in 1..=3 {
            host.commit(KEY_A, vec![assert_change("k", &n.to_string(), n)])
                .unwrap();
        }
        let frames = session.pump(&mut host, sub_id);
        assert!(matches!(
            frames.as_slice(),
            [
                HostFrame::Delta {
                    credits_remaining: 0,
                    ..
                },
                HostFrame::Stalled { pending: 2, .. }
            ]
        ));
        feed(&mut mirror, &frames);
        // The same stall is not resent.
        assert_eq!(session.pump(&mut host, sub_id), Vec::new());
        let frames = session.handle(
            &mut host,
            &verifier,
            ClientFrame::Credits {
                sub_id,
                credits: 10,
            },
        );
        assert_eq!(
            frames
                .iter()
                .filter(|f| matches!(f, HostFrame::Delta { .. }))
                .count(),
            2
        );
        feed(&mut mirror, &frames);
        assert_eq!(mirror.rows(), host_rows(&mut host, &KEY_A));
    }

    #[test]
    fn gap_reset_then_resnapshot_resyncs_the_mirror() {
        let mut host = host();
        let mut session = HostSession::new();
        let frames = session.handle_bytes(&mut host, &verifier, &register_bytes(b"a", None, 0));
        let sub_id = registered_id(&frames);
        let mut mirror = ClientMirror::new(sub_id, None, Vec::new());
        feed(&mut mirror, &frames);
        // No credits and a ring of 8: the ninth batch overflows it.
        for n in 1..=9 {
            host.commit(KEY_A, vec![assert_change(&format!("k{n}"), "v", n)])
                .unwrap();
        }
        let frames = session.pump(&mut host, sub_id);
        assert_eq!(
            frames,
            vec![HostFrame::GapReset {
                sub_id,
                reason: GapReason::Overflow
            }]
        );
        feed(&mut mirror, &frames);
        assert!(mirror.needs_snapshot());
        assert_eq!(session.pump(&mut host, sub_id), Vec::new());

        let frames = session.handle(&mut host, &verifier, ClientFrame::Resnapshot { sub_id });
        assert!(
            frames
                .iter()
                .all(|f| matches!(f, HostFrame::SnapshotPage { reset: true, .. }))
        );
        feed(&mut mirror, &frames);
        assert!(!mirror.needs_snapshot());
        assert_eq!(mirror.rows(), host_rows(&mut host, &KEY_A));
        assert_eq!(mirror.watermark(), Some(host.head(&KEY_A)));
    }

    #[test]
    fn resume_over_the_wire_and_forged_cursor_refused() {
        let mut host = host();
        let mut session = HostSession::new();
        let frames = session.handle_bytes(&mut host, &verifier, &register_bytes(b"a", None, 8));
        let first = registered_id(&frames);
        let mut mirror = ClientMirror::new(first, None, Vec::new());
        feed(&mut mirror, &frames);
        host.commit(KEY_A, vec![assert_change("k", "1", 1)])
            .unwrap();
        feed(&mut mirror, &session.pump(&mut host, first));
        let saved_rows = mirror.rows();
        let saved = mirror.watermark().unwrap();
        session.handle(&mut host, &verifier, ClientFrame::Cancel { sub_id: first });

        host.commit(KEY_A, vec![assert_change("k", "2", 1)])
            .unwrap();
        let frames =
            session.handle_bytes(&mut host, &verifier, &register_bytes(b"a", Some(saved), 8));
        let second = registered_id(&frames);
        assert!(
            frames
                .iter()
                .any(|f| matches!(f, HostFrame::Resumed { from_seq: 1, .. }))
        );
        let mut resumed = ClientMirror::new(second, Some(saved), saved_rows);
        feed(&mut resumed, &frames);
        assert_eq!(resumed.rows(), host_rows(&mut host, &KEY_A));

        let mut forged = saved;
        forged.prev_delta_digest = [0xEE; 32];
        assert_eq!(
            session.handle_bytes(&mut host, &verifier, &register_bytes(b"a", Some(forged), 8)),
            vec![HostFrame::Refused {
                sub_id: None,
                refusal: Refusal::CursorMismatch(1)
            }]
        );
    }

    #[test]
    fn mirror_refuses_forks_divergence_and_other_subs() {
        let mut host = host();
        let mut session = HostSession::new();
        let frames = session.handle_bytes(&mut host, &verifier, &register_bytes(b"a", None, 8));
        let sub_id = registered_id(&frames);
        let mut mirror = ClientMirror::new(sub_id, None, Vec::new());

        host.commit(KEY_A, vec![assert_change("k", "1", 1)])
            .unwrap();
        let deltas = session.pump(&mut host, sub_id);
        // A batch before the snapshot is not applied.
        assert_eq!(mirror.apply(&deltas[0]), Err(MirrorError::NotSynced));
        feed(&mut mirror, &frames);
        let before = mirror.clone();

        // A replayed batch does not extend the watermark.
        feed(&mut mirror, &deltas);
        assert!(matches!(
            mirror.apply(&deltas[0]),
            Err(MirrorError::Cursor(SubError::CursorMismatch(1)))
        ));

        // A batch whose ~Update disagrees with the mirrored value.
        let HostFrame::Delta { batch, .. } = &deltas[0] else {
            panic!("expected a delta");
        };
        let lying = DeltaBatch {
            seq: 2,
            prev_batch_digest: batch.digest().unwrap(),
            store_epoch: batch.store_epoch,
            policy_epoch: batch.policy_epoch,
            ops: vec![DeltaOp::Update {
                key: b"k".to_vec(),
                old: b"not-1".to_vec(),
                new: b"2".to_vec(),
                support: vec![sup(1)],
            }],
        };
        let snapshot = mirror.clone();
        assert_eq!(
            mirror.apply(&HostFrame::Delta {
                sub_id,
                batch: std::sync::Arc::new(lying),
                credits_remaining: 0
            }),
            Err(MirrorError::Diverged)
        );
        assert_eq!(mirror, snapshot, "a refused batch changes nothing");
        assert_ne!(before, mirror);

        assert_eq!(
            mirror.apply(&HostFrame::Heartbeat {
                sub_id: sub_id + 1,
                watermark: host.head(&KEY_A)
            }),
            Err(MirrorError::OtherSub(sub_id + 1))
        );
    }

    #[test]
    fn cancel_and_policy_bump_reach_the_client() {
        let mut host = host();
        let mut session = HostSession::new();
        let frames = session.handle_bytes(&mut host, &verifier, &register_bytes(b"a", None, 8));
        let sub_id = registered_id(&frames);
        let mut mirror = ClientMirror::new(sub_id, None, Vec::new());
        feed(&mut mirror, &frames);

        host.bump_policy_epoch(&KEY_A);
        let frames = session.pump_all(&mut host);
        assert_eq!(
            frames,
            vec![HostFrame::GapReset {
                sub_id,
                reason: GapReason::PolicyEpoch
            }]
        );
        feed(&mut mirror, &frames);
        assert!(mirror.needs_snapshot());

        let frames = session.handle(&mut host, &verifier, ClientFrame::Cancel { sub_id });
        assert_eq!(
            frames,
            vec![HostFrame::Terminated {
                sub_id,
                reason: EndReason::Cancelled
            }]
        );
        feed(&mut mirror, &frames);
        assert_eq!(mirror.ended(), Some(EndReason::Cancelled));
        assert!(session.owned().is_empty());
        // The host released the ended subscription.
        assert_eq!(host.poll(sub_id), Err(SubError::UnknownSub(sub_id)));
        assert_eq!(
            session.handle(
                &mut host,
                &verifier,
                ClientFrame::Credits { sub_id, credits: 1 }
            ),
            vec![HostFrame::Refused {
                sub_id: Some(sub_id),
                refusal: Refusal::Unavailable
            }]
        );
    }

    #[test]
    fn page_rows_are_clamped_and_zero_is_malformed() {
        let mut host = host();
        let mut session = HostSession::new();
        let zero = ClientFrame::Register(SubRegister {
            query_ir: Vec::new(),
            cap_proof: b"a".to_vec(),
            resume: None,
            initial_credits: 0,
            page_rows: 0,
        });
        assert_eq!(
            session.handle(&mut host, &verifier, zero),
            vec![HostFrame::Refused {
                sub_id: None,
                refusal: Refusal::Malformed
            }]
        );
        let rows: Vec<Change> = (0..1500u32)
            .map(|n| Change::Assert {
                key: n.to_be_bytes().to_vec(),
                value: Vec::new(),
                support: sup(1),
            })
            .collect();
        host.commit(KEY_A, rows).unwrap();
        let big = ClientFrame::Register(SubRegister {
            query_ir: Vec::new(),
            cap_proof: b"a".to_vec(),
            resume: None,
            initial_credits: 0,
            page_rows: u32::MAX,
        });
        let frames = session.handle(&mut host, &verifier, big);
        let pages: Vec<usize> = frames
            .iter()
            .filter_map(|f| match f {
                HostFrame::SnapshotPage { rows, .. } => Some(rows.len()),
                _ => None,
            })
            .collect();
        assert_eq!(pages, vec![1024, 476]);
    }

    #[test]
    fn serde_json_rejects_unknown_fields_on_live_sub_wire_frames() {
        let sub_reg_extra = r#"{
            "query_ir": [],
            "cap_proof": [1, 2],
            "resume": null,
            "initial_credits": 4,
            "page_rows": 16,
            "bypass_cap_check": true
        }"#;
        assert!(serde_json::from_str::<SubRegister>(sub_reg_extra).is_err());

        let client_frame_extra = r#"{
            "Cancel": {"sub_id": 1, "force_all": true}
        }"#;
        assert!(serde_json::from_str::<ClientFrame>(client_frame_extra).is_err());

        let refusal_extra = r#"{
            "CursorAhead": {"cursor": 5, "head": 2, "extra": 0}
        }"#;
        assert!(serde_json::from_str::<Refusal>(refusal_extra).is_err());

        let host_frame_extra = r#"{
            "Registered": {"sub_id": 1, "escalated": true}
        }"#;
        assert!(serde_json::from_str::<HostFrame>(host_frame_extra).is_err());
    }
}
