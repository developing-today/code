//! Datacenter / cluster (`server`) wire features (`S3.19`, `#27689`).
//!
//! Keeps every wire frame strictly inside [`FrameV1`]'s 1 MiB cap
//! (`MAX_FRAME_BYTES = 1 << 20`) by chunking multi-MB bulk payloads using
//! `FLAG_FRAGMENTED` and [`EXT_CHUNK_META`]. Provides:
//!
//! - [`chunk_payload`] and bounded [`ChunkReassembler`] (out-of-order safe,
//!   idempotent duplicates, conflict detection, stream timeout eviction,
//!   BLAKE3 verification per chunk and over the full stream).
//! - [`BackpressureCredit`] and [`FlowController`] credit-window conservation.
//! - [`StreamingCursor`], [`BulkSyncMessage`], and [`BulkSyncSession`]
//!   enforcing snapshot-before-delta ordering and bounded cursor pagination.
//! - [`GpuWorkCommit`], [`sign_gpu_commit`], [`verify_gpu_commit`], and
//!   [`GpuCommitLedger`] using domain-separated BLAKE3 + strict Ed25519.

use std::collections::{BTreeMap, HashMap};

use ed25519_dalek::{Signature, Signer as _, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::profile_negotiation::{
    EXT_CHUNK_META, FrameMetadata, NegotiatedSession, NegotiationError, QosTier, SyncState,
    WireProfile,
};
use crate::wire_frame::{
    FLAG_FRAGMENTED, FrameError, FrameKind, FrameV1, MAX_FRAME_BYTES, SCHEMA_MAJOR,
};

/// Default chunk payload size (512 KiB) leaving ample headroom below 1 MiB.
pub const MAX_CHUNK_PAYLOAD_BYTES: usize = 512 * 1024;
/// Hard ceiling on caller-requested chunk payload size (960 KiB).
pub const MAX_ALLOWED_CHUNK_BYTES: usize = 960 * 1024;

/// Default maximum simultaneously open chunk reassembly streams.
pub const DEFAULT_MAX_CONCURRENT_STREAMS: usize = 16;
/// Default maximum byte length of a single reassembled bulk payload (16 MiB).
pub const DEFAULT_MAX_SINGLE_STREAM_BYTES: u64 = 16 * 1024 * 1024;
/// Default maximum chunks permitted in one reassembly stream.
pub const DEFAULT_MAX_CHUNKS_PER_STREAM: u32 = 4_096;
/// Conservative per-chunk metadata overhead charged against `max_total_buffered_bytes`.
pub const CHUNK_METADATA_OVERHEAD_BYTES: usize = 128;
/// Default aggregate buffered memory across all in-flight streams (32 MiB).
pub const DEFAULT_MAX_TOTAL_BUFFERED_BYTES: usize = 32 * 1024 * 1024;
/// Default idle eviction timeout for incomplete streams (30 s).
pub const DEFAULT_STREAM_TIMEOUT_MS: u64 = 30_000;
/// Maximum items requested per streaming cursor page.
pub const DEFAULT_MAX_CURSOR_LIMIT: u32 = 1_024;
/// Maximum active streaming cursors tracked by one [`BulkSyncSession`].
pub const DEFAULT_MAX_CURSORS: usize = 64;

/// Domain separation prefix for [`GpuWorkCommit`] Ed25519 signatures.
pub const GPU_COMMIT_DOMAIN: &[u8] = b"id.gpu_work_commit.v1\0";

/// Errors returned by chunking, reassembly, backpressure, bulk cursors, or GPU commits.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ServerProfileError {
    /// Underlying [`FrameV1`] error.
    #[error("frame error: {0}")]
    Frame(#[from] FrameError),
    /// Underlying negotiation/session error.
    #[error("negotiation error: {0}")]
    Negotiation(#[from] NegotiationError),
    /// Profile does not allow fragmentation or bulk sync operations.
    #[error("operation disallowed under profile {0:?}")]
    ProfileDisallowed(WireProfile),
    /// Caller attempted to chunk an empty payload or invalid chunk size.
    #[error("invalid chunk configuration: {0}")]
    InvalidChunkConfig(String),
    /// Missing or malformed [`ChunkHeader`] TLV.
    #[error("invalid chunk header: {0}")]
    InvalidChunkHeader(String),
    /// Chunk violated stream bounds, index, consistency, or aggregate memory limits.
    #[error("reassembly rejected: {0}")]
    ReassemblyRejected(String),
    /// Per-chunk or full-stream BLAKE3 verification failed.
    #[error("BLAKE3 digest mismatch: {0}")]
    DigestMismatch(&'static str),
    /// Sender attempted to transmit while paused by receiver.
    #[error("stream {stream_id} is paused by receiver backpressure")]
    Paused {
        /// Paused stream identifier.
        stream_id: u64,
    },
    /// Sender attempted to exceed granted backpressure byte credits.
    #[error("stream {stream_id} window exhausted: need {needed}, have {available}")]
    WindowExhausted {
        /// Stream identifier whose credit window is exhausted.
        stream_id: u64,
        /// Bytes required for the attempted send.
        needed: u64,
        /// Remaining granted byte credits.
        available: u64,
    },
    /// Invalid credit grant or consumption update.
    #[error("invalid backpressure update: {0}")]
    InvalidBackpressure(String),
    /// Bulk sync ordering, cursor, or pagination violation.
    #[error("bulk sync error: {0}")]
    BulkSync(String),
    /// Ed25519 GPU commit signing, verification, or sequence violation.
    #[error("GPU work commit error: {0}")]
    GpuCommit(String),
}

/// Metadata attached to every chunk frame via [`EXT_CHUNK_META`] (`0x0024`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChunkHeader {
    /// Logical stream identifier.
    pub stream_id: u64,
    /// Zero-based chunk index (`< total_chunks`).
    pub chunk_index: u32,
    /// Total chunks belonging to this stream (`>= 1`).
    pub total_chunks: u32,
    /// Total reassembled payload byte length (`>= 1`).
    pub total_bytes: u64,
    /// BLAKE3 digest of the full reassembled payload.
    pub full_blake3: [u8; 32],
    /// BLAKE3 digest of this chunk's payload slice.
    pub chunk_blake3: [u8; 32],
}

impl ChunkHeader {
    /// Encode canonically with postcard.
    pub fn encode_canonical(&self) -> Result<Vec<u8>, ServerProfileError> {
        postcard::to_allocvec(self)
            .map_err(|err| ServerProfileError::InvalidChunkHeader(err.to_string()))
    }

    /// Decode canonically with postcard (zero trailing bytes, re-encode equality check).
    pub fn decode_canonical(bytes: &[u8]) -> Result<Self, ServerProfileError> {
        let (header, rest) = postcard::take_from_bytes::<Self>(bytes)
            .map_err(|err| ServerProfileError::InvalidChunkHeader(err.to_string()))?;
        if !rest.is_empty() {
            return Err(ServerProfileError::InvalidChunkHeader(format!(
                "{} trailing bytes",
                rest.len()
            )));
        }
        if header.encode_canonical()? != bytes {
            return Err(ServerProfileError::InvalidChunkHeader(
                "non-canonical ChunkHeader".to_owned(),
            ));
        }
        Ok(header)
    }
}

/// Split a multi-MB payload into `FLAG_FRAGMENTED` [`FrameV1`] chunks, each guaranteed
/// to encode strictly inside `min(session.max_frame_bytes(), MAX_FRAME_BYTES)`.
pub fn chunk_payload(
    session: &NegotiatedSession,
    sender: [u8; 32],
    recipient: Option<[u8; 32]>,
    stream_id: u64,
    start_seq: u64,
    timestamp_ms: u64,
    data: &[u8],
    max_chunk_bytes: usize,
) -> Result<Vec<FrameV1>, ServerProfileError> {
    if !session.profile().limits().allow_fragmentation {
        return Err(ServerProfileError::ProfileDisallowed(session.profile()));
    }
    if data.is_empty() {
        return Err(ServerProfileError::InvalidChunkConfig(
            "cannot chunk empty payload".to_owned(),
        ));
    }
    if max_chunk_bytes == 0 || max_chunk_bytes > MAX_ALLOWED_CHUNK_BYTES {
        return Err(ServerProfileError::InvalidChunkConfig(format!(
            "max_chunk_bytes {max_chunk_bytes} outside 1..={MAX_ALLOWED_CHUNK_BYTES}"
        )));
    }
    let session_cap = session.max_frame_bytes().min(MAX_FRAME_BYTES);
    // Reserve conservative 512 B for header + metadata + ChunkHeader TLV.
    let effective_cap = session_cap.saturating_sub(512).min(max_chunk_bytes);
    if effective_cap == 0 {
        return Err(ServerProfileError::InvalidChunkConfig(
            "session max_frame_bytes too small for chunk framing".to_owned(),
        ));
    }

    let total_bytes = u64::try_from(data.len()).map_err(|_| {
        ServerProfileError::InvalidChunkConfig("payload length overflow".to_owned())
    })?;
    let total_chunks_usize = data.len().div_ceil(effective_cap);
    let total_chunks = u32::try_from(total_chunks_usize)
        .map_err(|_| ServerProfileError::InvalidChunkConfig("too many chunks".to_owned()))?;
    let full_blake3: [u8; 32] = *blake3::hash(data).as_bytes();
    let qos = if session.profile() == WireProfile::Server {
        QosTier::BulkBackfill
    } else {
        QosTier::StateReliable
    };
    let meta = FrameMetadata {
        profile: session.profile(),
        qos,
        sync_state: SyncState::Live,
        interest: None,
    };

    let mut frames = Vec::with_capacity(total_chunks_usize);
    for (idx, slice) in data.chunks(effective_cap).enumerate() {
        let chunk_index = u32::try_from(idx).map_err(|_| {
            ServerProfileError::InvalidChunkConfig("chunk index overflow".to_owned())
        })?;
        let chunk_blake3: [u8; 32] = *blake3::hash(slice).as_bytes();
        let header = ChunkHeader {
            stream_id,
            chunk_index,
            total_chunks,
            total_bytes,
            full_blake3,
            chunk_blake3,
        };
        let mut extensions = Vec::with_capacity(4);
        meta.apply_to_extensions(&mut extensions)?;
        extensions.push((EXT_CHUNK_META, header.encode_canonical()?));
        let sequence = start_seq
            .checked_add(u64::from(chunk_index))
            .ok_or_else(|| {
                ServerProfileError::InvalidChunkConfig("sequence overflow".to_owned())
            })?;
        let frame = FrameV1 {
            major: SCHEMA_MAJOR,
            minor: session.schema_minor(),
            kind: FrameKind::Direct.wire(),
            flags: FLAG_FRAGMENTED,
            sender,
            recipient,
            stream_id,
            sequence,
            timestamp_ms,
            extensions,
            payload: slice.to_vec(),
        };
        let encoded_len = frame.encode()?.len();
        if encoded_len > session_cap {
            return Err(ServerProfileError::InvalidChunkConfig(format!(
                "encoded chunk frame {encoded_len} exceeds session limit {session_cap}"
            )));
        }
        frames.push(frame);
    }
    Ok(frames)
}

/// Memory and timeout bounds enforced by [`ChunkReassembler`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReassemblerLimits {
    /// Maximum concurrently buffered incomplete streams.
    pub max_concurrent_streams: usize,
    /// Maximum total byte size of any single stream.
    pub max_single_stream_bytes: u64,
    /// Maximum chunks permitted in any single stream.
    pub max_chunks_per_stream: u32,
    /// Maximum aggregate buffered bytes (payload + per-chunk overhead) across all open streams.
    pub max_total_buffered_bytes: usize,
    /// Evict incomplete streams idle for at least this many milliseconds.
    pub stream_timeout_ms: u64,
}

impl Default for ReassemblerLimits {
    fn default() -> Self {
        Self {
            max_concurrent_streams: DEFAULT_MAX_CONCURRENT_STREAMS,
            max_single_stream_bytes: DEFAULT_MAX_SINGLE_STREAM_BYTES,
            max_chunks_per_stream: DEFAULT_MAX_CHUNKS_PER_STREAM,
            max_total_buffered_bytes: DEFAULT_MAX_TOTAL_BUFFERED_BYTES,
            stream_timeout_ms: DEFAULT_STREAM_TIMEOUT_MS,
        }
    }
}

/// Verified payload returned when the final chunk of a stream completes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReassembledStream {
    /// Completed stream identifier.
    pub stream_id: u64,
    /// Reassembled full payload bytes.
    pub data: Vec<u8>,
    /// Verified full-stream BLAKE3 digest.
    pub blake3_digest: [u8; 32],
    /// Total chunk count received.
    pub total_chunks: u32,
}

#[derive(Debug)]
struct PendingStream {
    total_chunks: u32,
    total_bytes: u64,
    full_blake3: [u8; 32],
    chunks: BTreeMap<u32, Vec<u8>>,
    received_bytes: usize,
    accounted_bytes: usize,
    last_seen_ms: u64,
}

type StreamKey = ([u8; 32], u64);

/// Bounded, fail-closed reassembler for `FLAG_FRAGMENTED` chunk streams.
#[derive(Debug)]
pub struct ChunkReassembler {
    limits: ReassemblerLimits,
    streams: HashMap<StreamKey, PendingStream>,
    buffered_bytes: usize,
}

impl ChunkReassembler {
    /// Create a reassembler with explicit memory and concurrency bounds.
    #[must_use]
    pub fn new(limits: ReassemblerLimits) -> Self {
        Self {
            limits,
            streams: HashMap::new(),
            buffered_bytes: 0,
        }
    }

    /// Bytes currently held across all incomplete streams.
    #[must_use]
    pub const fn buffered_bytes(&self) -> usize {
        self.buffered_bytes
    }

    /// Count of incomplete streams currently buffered.
    #[must_use]
    pub fn active_streams(&self) -> usize {
        self.streams.len()
    }

    /// Evict streams whose idle time meets or exceeds `stream_timeout_ms`.
    pub fn evict_expired(&mut self, now_ms: u64) -> usize {
        let timeout = self.limits.stream_timeout_ms;
        let mut evicted = 0_usize;
        let mut freed = 0_usize;
        self.streams.retain(|_, stream| {
            if now_ms.saturating_sub(stream.last_seen_ms) >= timeout {
                freed = freed.saturating_add(stream.accounted_bytes);
                evicted = evicted.saturating_add(1);
                false
            } else {
                true
            }
        });
        self.buffered_bytes = self.buffered_bytes.saturating_sub(freed);
        evicted
    }

    /// Ingest one fragmented [`FrameV1`].
    ///
    /// Handles out-of-order arrival and idempotent duplicates. Releases stream
    /// buffers immediately upon completion or unrecoverable mismatch.
    pub fn ingest_frame(
        &mut self,
        frame: &FrameV1,
        now_ms: u64,
    ) -> Result<Option<ReassembledStream>, ServerProfileError> {
        self.evict_expired(now_ms);
        if frame.major != SCHEMA_MAJOR {
            return Err(ServerProfileError::Frame(FrameError::UnsupportedMajor(
                frame.major,
            )));
        }
        if (frame.flags & FLAG_FRAGMENTED) == 0 {
            return Err(ServerProfileError::InvalidChunkHeader(
                "frame lacks FLAG_FRAGMENTED".to_owned(),
            ));
        }
        let header_bytes = frame.extension(EXT_CHUNK_META)?.ok_or_else(|| {
            ServerProfileError::InvalidChunkHeader("missing EXT_CHUNK_META".to_owned())
        })?;
        let header = ChunkHeader::decode_canonical(header_bytes)?;
        if header.stream_id != frame.stream_id {
            return Err(ServerProfileError::InvalidChunkHeader(
                "ChunkHeader stream_id disagrees with FrameV1 stream_id".to_owned(),
            ));
        }
        if header.total_chunks == 0 {
            return Err(ServerProfileError::ReassemblyRejected(
                "total_chunks must be >= 1".to_owned(),
            ));
        }
        if header.total_chunks > self.limits.max_chunks_per_stream {
            return Err(ServerProfileError::ReassemblyRejected(format!(
                "total_chunks {} exceeds max_chunks_per_stream {}",
                header.total_chunks, self.limits.max_chunks_per_stream
            )));
        }
        if header.chunk_index >= header.total_chunks {
            return Err(ServerProfileError::ReassemblyRejected(format!(
                "chunk_index {} >= total_chunks {}",
                header.chunk_index, header.total_chunks
            )));
        }
        if header.total_bytes == 0 {
            return Err(ServerProfileError::ReassemblyRejected(
                "total_bytes must be >= 1".to_owned(),
            ));
        }
        if u64::from(header.total_chunks) > header.total_bytes {
            return Err(ServerProfileError::ReassemblyRejected(
                "total_chunks exceeds total_bytes".to_owned(),
            ));
        }
        if header.total_bytes > self.limits.max_single_stream_bytes {
            return Err(ServerProfileError::ReassemblyRejected(format!(
                "total_bytes {} exceeds max_single_stream_bytes {}",
                header.total_bytes, self.limits.max_single_stream_bytes
            )));
        }
        let chunk_len = frame.payload.len();
        if chunk_len == 0 {
            return Err(ServerProfileError::ReassemblyRejected(
                "empty chunk payload rejected".to_owned(),
            ));
        }
        if u64::try_from(chunk_len).unwrap_or(u64::MAX) > header.total_bytes {
            return Err(ServerProfileError::ReassemblyRejected(
                "chunk payload exceeds declared total_bytes".to_owned(),
            ));
        }
        let chunk_digest: [u8; 32] = *blake3::hash(&frame.payload).as_bytes();
        if chunk_digest != header.chunk_blake3 {
            return Err(ServerProfileError::DigestMismatch("chunk"));
        }
        let chunk_cost = chunk_len
            .checked_add(CHUNK_METADATA_OVERHEAD_BYTES)
            .ok_or_else(|| ServerProfileError::ReassemblyRejected("buffer overflow".to_owned()))?;
        let stream_key = (frame.sender, header.stream_id);

        if let Some(existing) = self.streams.get_mut(&stream_key) {
            if existing.total_chunks != header.total_chunks
                || existing.total_bytes != header.total_bytes
                || existing.full_blake3 != header.full_blake3
            {
                let freed = existing.accounted_bytes;
                self.streams.remove(&stream_key);
                self.buffered_bytes = self.buffered_bytes.saturating_sub(freed);
                return Err(ServerProfileError::ReassemblyRejected(
                    "inconsistent ChunkHeader mid-stream".to_owned(),
                ));
            }
            if let Some(prev) = existing.chunks.get(&header.chunk_index) {
                if prev.as_slice() == frame.payload.as_slice() {
                    existing.last_seen_ms = now_ms;
                    return Ok(None);
                }
                let freed = existing.accounted_bytes;
                self.streams.remove(&stream_key);
                self.buffered_bytes = self.buffered_bytes.saturating_sub(freed);
                return Err(ServerProfileError::ReassemblyRejected(
                    "conflicting duplicate chunk bytes".to_owned(),
                ));
            }
            let new_stream_bytes =
                existing
                    .received_bytes
                    .checked_add(chunk_len)
                    .ok_or_else(|| {
                        ServerProfileError::ReassemblyRejected("byte overflow".to_owned())
                    })?;
            if u64::try_from(new_stream_bytes).unwrap_or(u64::MAX) > existing.total_bytes {
                let freed = existing.accounted_bytes;
                self.streams.remove(&stream_key);
                self.buffered_bytes = self.buffered_bytes.saturating_sub(freed);
                return Err(ServerProfileError::ReassemblyRejected(
                    "received bytes exceed declared total_bytes".to_owned(),
                ));
            }
            let new_accounted = existing
                .accounted_bytes
                .checked_add(chunk_cost)
                .ok_or_else(|| {
                    ServerProfileError::ReassemblyRejected("buffer overflow".to_owned())
                })?;
            let new_total = self.buffered_bytes.checked_add(chunk_cost).ok_or_else(|| {
                ServerProfileError::ReassemblyRejected("buffer overflow".to_owned())
            })?;
            if new_total > self.limits.max_total_buffered_bytes {
                return Err(ServerProfileError::ReassemblyRejected(
                    "aggregate reassembly buffer limit exceeded".to_owned(),
                ));
            }
            existing
                .chunks
                .insert(header.chunk_index, frame.payload.clone());
            existing.received_bytes = new_stream_bytes;
            existing.accounted_bytes = new_accounted;
            existing.last_seen_ms = now_ms;
            self.buffered_bytes = new_total;
        } else {
            if self.streams.len() >= self.limits.max_concurrent_streams {
                return Err(ServerProfileError::ReassemblyRejected(
                    "max_concurrent_streams limit reached".to_owned(),
                ));
            }
            let new_total = self.buffered_bytes.checked_add(chunk_cost).ok_or_else(|| {
                ServerProfileError::ReassemblyRejected("buffer overflow".to_owned())
            })?;
            if new_total > self.limits.max_total_buffered_bytes {
                return Err(ServerProfileError::ReassemblyRejected(
                    "aggregate reassembly buffer limit exceeded".to_owned(),
                ));
            }
            let mut chunks = BTreeMap::new();
            chunks.insert(header.chunk_index, frame.payload.clone());
            self.streams.insert(
                stream_key,
                PendingStream {
                    total_chunks: header.total_chunks,
                    total_bytes: header.total_bytes,
                    full_blake3: header.full_blake3,
                    chunks,
                    received_bytes: chunk_len,
                    accounted_bytes: chunk_cost,
                    last_seen_ms: now_ms,
                },
            );
            self.buffered_bytes = new_total;
        }

        let complete = self
            .streams
            .get(&stream_key)
            .is_some_and(|s| u32::try_from(s.chunks.len()).ok() == Some(s.total_chunks));
        if !complete {
            return Ok(None);
        }
        let Some(stream) = self.streams.remove(&stream_key) else {
            return Ok(None);
        };
        self.buffered_bytes = self.buffered_bytes.saturating_sub(stream.accounted_bytes);

        if u64::try_from(stream.received_bytes).unwrap_or(u64::MAX) != stream.total_bytes {
            return Err(ServerProfileError::ReassemblyRejected(
                "completed stream byte count differs from total_bytes".to_owned(),
            ));
        }
        let mut assembled = Vec::with_capacity(stream.received_bytes);
        for index in 0..stream.total_chunks {
            let part = stream.chunks.get(&index).ok_or_else(|| {
                ServerProfileError::ReassemblyRejected("missing chunk index".to_owned())
            })?;
            assembled.extend_from_slice(part);
        }
        let full_digest: [u8; 32] = *blake3::hash(&assembled).as_bytes();
        if full_digest != stream.full_blake3 {
            return Err(ServerProfileError::DigestMismatch("full_stream"));
        }
        Ok(Some(ReassembledStream {
            stream_id: header.stream_id,
            data: assembled,
            blake3_digest: full_digest,
            total_chunks: stream.total_chunks,
        }))
    }
}

/// Credit-based backpressure signal emitted by the receiver.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackpressureCredit {
    /// Target stream identifier.
    pub stream_id: u64,
    /// Additional bytes the sender is granted to transmit.
    pub grant_bytes: u64,
    /// When true, sender must pause transmission until cleared.
    pub pause: bool,
}

/// Credit-conservation flow controller tracking one bulk stream window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlowController {
    stream_id: u64,
    max_window_bytes: u64,
    available_credit: u64,
    paused: bool,
    total_granted: u64,
    total_consumed: u64,
}

impl FlowController {
    /// Create a controller with an initial credit grant bounded by `max_window_bytes`.
    pub fn new(
        stream_id: u64,
        initial_credit: u64,
        max_window_bytes: u64,
    ) -> Result<Self, ServerProfileError> {
        if max_window_bytes == 0 || initial_credit > max_window_bytes {
            return Err(ServerProfileError::InvalidBackpressure(
                "initial_credit must be <= non-zero max_window_bytes".to_owned(),
            ));
        }
        Ok(Self {
            stream_id,
            max_window_bytes,
            available_credit: initial_credit,
            paused: false,
            total_granted: initial_credit,
            total_consumed: 0,
        })
    }

    /// Remaining byte credits available to send.
    #[must_use]
    pub const fn available_credit(&self) -> u64 {
        self.available_credit
    }

    /// Whether the receiver has paused the stream.
    #[must_use]
    pub const fn is_paused(&self) -> bool {
        self.paused
    }

    /// Total credits ever granted (initial + replenished).
    #[must_use]
    pub const fn total_granted(&self) -> u64 {
        self.total_granted
    }

    /// Total bytes transmitted/consumed against credits.
    #[must_use]
    pub const fn total_consumed(&self) -> u64 {
        self.total_consumed
    }

    /// Apply a receiver [`BackpressureCredit`] message, preserving the window cap.
    pub fn apply_credit(&mut self, credit: &BackpressureCredit) -> Result<(), ServerProfileError> {
        if credit.stream_id != self.stream_id {
            return Err(ServerProfileError::InvalidBackpressure(
                "stream_id mismatch".to_owned(),
            ));
        }
        let next = self
            .available_credit
            .checked_add(credit.grant_bytes)
            .ok_or_else(|| ServerProfileError::InvalidBackpressure("credit overflow".to_owned()))?;
        if next > self.max_window_bytes {
            return Err(ServerProfileError::InvalidBackpressure(format!(
                "credit {next} exceeds max_window_bytes {}",
                self.max_window_bytes
            )));
        }
        let next_granted = self
            .total_granted
            .checked_add(credit.grant_bytes)
            .ok_or_else(|| {
                ServerProfileError::InvalidBackpressure("total_granted overflow".to_owned())
            })?;
        self.available_credit = next;
        self.total_granted = next_granted;
        self.paused = credit.pause;
        Ok(())
    }

    /// Consume `bytes` from the credit window before transmitting a frame.
    pub fn try_consume(&mut self, bytes: u64) -> Result<(), ServerProfileError> {
        if self.paused {
            return Err(ServerProfileError::Paused {
                stream_id: self.stream_id,
            });
        }
        if bytes > self.available_credit {
            return Err(ServerProfileError::WindowExhausted {
                stream_id: self.stream_id,
                needed: bytes,
                available: self.available_credit,
            });
        }
        let next_consumed = self.total_consumed.checked_add(bytes).ok_or_else(|| {
            ServerProfileError::InvalidBackpressure("total_consumed overflow".to_owned())
        })?;
        self.available_credit = self.available_credit.saturating_sub(bytes);
        self.total_consumed = next_consumed;
        Ok(())
    }
}

/// Resumable pagination cursor for bulk snapshot/history queries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StreamingCursor {
    /// Server-assigned cursor identifier.
    pub cursor_id: u64,
    /// Opaque capability/integrity token bound to this cursor.
    pub token: [u8; 32],
    /// Fixed frontier sequence captured when the cursor opened.
    pub frontier_seq: u64,
    /// Next offset to read.
    pub offset: u64,
    /// Maximum items returned per page.
    pub limit: u32,
    /// Whether additional pages exist beyond this page.
    pub has_more: bool,
}

/// Bulk synchronization messages exchanged over `WireProfile::Server`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum BulkSyncMessage {
    /// Announces or identifies a chunked snapshot frame.
    SnapshotChunk(ChunkHeader),
    /// Incremental delta batch following an applied snapshot.
    DeltaBatch {
        /// Epoch of the snapshot lineage.
        epoch: u64,
        /// Base sequence this batch extends.
        base_seq: u64,
        /// Resulting durable sequence after applying `entries`.
        head_seq: u64,
        /// Ordered encoded delta entries.
        entries: Vec<Vec<u8>>,
    },
    /// Request the next page of a streaming cursor.
    CursorRequest {
        /// Cursor identifier.
        cursor_id: u64,
        /// Cursor token.
        token: [u8; 32],
        /// Requested offset (must match cursor's current offset).
        offset: u64,
        /// Requested page size (`1..=DEFAULT_MAX_CURSOR_LIMIT`).
        limit: u32,
    },
    /// Response page for a streaming cursor.
    CursorPage {
        /// Updated cursor position.
        cursor: StreamingCursor,
        /// Page payload items.
        items: Vec<Vec<u8>>,
    },
    /// Backpressure credit/pause update.
    Backpressure(BackpressureCredit),
    /// Signed GPU computation commit event.
    GpuCommit(GpuWorkCommit),
}

/// State machine enforcing snapshot-before-delta ordering and bounded cursor pagination.
#[derive(Debug, Clone)]
pub struct BulkSyncSession {
    state: BulkSyncState,
    cursors: BTreeMap<u64, StreamingCursor>,
    max_cursor_limit: u32,
}

/// Current state of a [`BulkSyncSession`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BulkSyncState {
    /// No snapshot has been committed yet; delta batches are refused.
    AwaitingSnapshot,
    /// Snapshot committed; contiguous deltas and cursors are accepted.
    Synced {
        /// Current committed epoch.
        epoch: u64,
        /// Latest applied durable sequence within `epoch`.
        head_seq: u64,
    },
}

impl BulkSyncSession {
    /// Create a fresh session awaiting an initial snapshot.
    #[must_use]
    pub fn new(max_cursor_limit: u32) -> Self {
        Self {
            state: BulkSyncState::AwaitingSnapshot,
            cursors: BTreeMap::new(),
            max_cursor_limit: max_cursor_limit.max(1),
        }
    }

    /// Current snapshot/delta sync state.
    #[must_use]
    pub const fn state(&self) -> BulkSyncState {
        self.state
    }

    /// Commit a completed snapshot, establishing or advancing the epoch lineage.
    pub fn apply_snapshot(&mut self, epoch: u64, head_seq: u64) -> Result<(), ServerProfileError> {
        if let BulkSyncState::Synced {
            epoch: cur_epoch,
            head_seq: cur_head,
        } = self.state
        {
            if epoch < cur_epoch || (epoch == cur_epoch && head_seq < cur_head) {
                return Err(ServerProfileError::BulkSync(
                    "snapshot regressed epoch or head_seq".to_owned(),
                ));
            }
            if epoch > cur_epoch {
                self.cursors.clear();
            }
        }
        self.state = BulkSyncState::Synced { epoch, head_seq };
        Ok(())
    }

    /// Apply a contiguous delta batch; fails closed if no snapshot has been applied.
    pub fn apply_delta(
        &mut self,
        epoch: u64,
        base_seq: u64,
        head_seq: u64,
    ) -> Result<(), ServerProfileError> {
        let BulkSyncState::Synced {
            epoch: cur_epoch,
            head_seq: cur_head,
        } = self.state
        else {
            return Err(ServerProfileError::BulkSync(
                "delta received before snapshot".to_owned(),
            ));
        };
        if epoch != cur_epoch {
            return Err(ServerProfileError::BulkSync(
                "delta epoch mismatch".to_owned(),
            ));
        }
        if base_seq != cur_head || head_seq < base_seq {
            return Err(ServerProfileError::BulkSync(
                "delta base_seq/head_seq is non-contiguous".to_owned(),
            ));
        }
        self.state = BulkSyncState::Synced { epoch, head_seq };
        Ok(())
    }

    /// Register a newly opened streaming cursor.
    pub fn open_cursor(&mut self, cursor: StreamingCursor) -> Result<(), ServerProfileError> {
        if !matches!(self.state, BulkSyncState::Synced { .. }) {
            return Err(ServerProfileError::BulkSync(
                "cannot open cursor before snapshot".to_owned(),
            ));
        }
        if cursor.limit == 0 || cursor.limit > self.max_cursor_limit {
            return Err(ServerProfileError::BulkSync(format!(
                "cursor limit {} outside 1..={}",
                cursor.limit, self.max_cursor_limit
            )));
        }
        if self.cursors.len() >= DEFAULT_MAX_CURSORS {
            return Err(ServerProfileError::BulkSync(
                "active cursor limit reached".to_owned(),
            ));
        }
        if self.cursors.contains_key(&cursor.cursor_id) {
            return Err(ServerProfileError::BulkSync(
                "duplicate cursor_id".to_owned(),
            ));
        }
        self.cursors.insert(cursor.cursor_id, cursor);
        Ok(())
    }

    /// Validate and advance a streaming cursor request against stored state.
    pub fn advance_cursor(
        &mut self,
        cursor_id: u64,
        token: [u8; 32],
        offset: u64,
        limit: u32,
        total_items: u64,
    ) -> Result<StreamingCursor, ServerProfileError> {
        if limit == 0 || limit > self.max_cursor_limit {
            return Err(ServerProfileError::BulkSync(format!(
                "request limit {limit} outside 1..={}",
                self.max_cursor_limit
            )));
        }
        let cursor =
            self.cursors.get(&cursor_id).cloned().ok_or_else(|| {
                ServerProfileError::BulkSync("unknown or expired cursor".to_owned())
            })?;
        if cursor.token != token {
            return Err(ServerProfileError::BulkSync(
                "cursor token mismatch".to_owned(),
            ));
        }
        if offset > total_items {
            return Err(ServerProfileError::BulkSync(
                "cursor offset exceeds total_items".to_owned(),
            ));
        }
        if cursor.offset > total_items {
            return Err(ServerProfileError::BulkSync(
                "stored cursor offset exceeds total_items".to_owned(),
            ));
        }
        if offset < cursor.offset {
            return Err(ServerProfileError::BulkSync(
                "cursor offset regressed".to_owned(),
            ));
        }
        if offset != cursor.offset {
            return Err(ServerProfileError::BulkSync(
                "cursor offset must advance monotonically".to_owned(),
            ));
        }
        let next_offset = offset.saturating_add(u64::from(limit)).min(total_items);
        let has_more = next_offset < total_items;
        let updated = StreamingCursor {
            cursor_id,
            token,
            frontier_seq: cursor.frontier_seq,
            offset: next_offset,
            limit,
            has_more,
        };
        if has_more {
            self.cursors.insert(cursor_id, updated.clone());
        } else {
            self.cursors.remove(&cursor_id);
        }
        Ok(updated)
    }
}

/// Unsigned portion of [`GpuWorkCommit`] covered by the domain-separated Ed25519 signature.
#[derive(Serialize)]
struct GpuWorkCommitUnsigned {
    work_id: u64,
    job_digest: [u8; 32],
    output_digest: [u8; 32],
    base_epoch: u64,
    result_seq: u64,
    worker_pubkey: [u8; 32],
    timestamp_ms: u64,
}

/// Signed event committing off-graph GPU/physics/AI compute results (`S3.19`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GpuWorkCommit {
    /// Monotonic work item identifier.
    pub work_id: u64,
    /// BLAKE3 digest of the input job specification.
    pub job_digest: [u8; 32],
    /// BLAKE3 digest of the computed output artifact.
    pub output_digest: [u8; 32],
    /// World epoch the computation read from.
    pub base_epoch: u64,
    /// Worker-local monotonic result sequence.
    pub result_seq: u64,
    /// Ed25519 verifying key of the compute worker.
    pub worker_pubkey: [u8; 32],
    /// Commit timestamp in Unix milliseconds.
    pub timestamp_ms: u64,
    /// Ed25519 signature over `BLAKE3(GPU_COMMIT_DOMAIN || postcard(unsigned))`.
    #[serde(with = "sig64_serde")]
    pub signature: [u8; 64],
}

mod sig64_serde {
    use serde::de::{SeqAccess, Visitor};
    use serde::ser::SerializeTuple as _;
    use serde::{Deserializer, Serializer};

    pub fn serialize<S: Serializer>(bytes: &[u8; 64], ser: S) -> Result<S::Ok, S::Error> {
        let mut tup = ser.serialize_tuple(64)?;
        for b in bytes {
            tup.serialize_element(b)?;
        }
        tup.end()
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(de: D) -> Result<[u8; 64], D::Error> {
        struct Arr64;
        impl<'de> Visitor<'de> for Arr64 {
            type Value = [u8; 64];
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("64 signature bytes")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let mut out = [0_u8; 64];
                for slot in &mut out {
                    *slot = seq
                        .next_element()?
                        .ok_or_else(|| serde::de::Error::invalid_length(0, &self))?;
                }
                Ok(out)
            }
        }
        de.deserialize_tuple(64, Arr64)
    }
}

/// Compute the domain-separated BLAKE3 signing digest of a [`GpuWorkCommit`].
pub fn gpu_commit_signing_digest(commit: &GpuWorkCommit) -> Result<[u8; 32], ServerProfileError> {
    let unsigned = GpuWorkCommitUnsigned {
        work_id: commit.work_id,
        job_digest: commit.job_digest,
        output_digest: commit.output_digest,
        base_epoch: commit.base_epoch,
        result_seq: commit.result_seq,
        worker_pubkey: commit.worker_pubkey,
        timestamp_ms: commit.timestamp_ms,
    };
    let encoded = postcard::to_allocvec(&unsigned)
        .map_err(|err| ServerProfileError::GpuCommit(err.to_string()))?;
    let mut hasher = blake3::Hasher::new();
    hasher.update(GPU_COMMIT_DOMAIN);
    hasher.update(&encoded);
    Ok(*hasher.finalize().as_bytes())
}

/// Sign a [`GpuWorkCommit`] with the worker's Ed25519 [`SigningKey`].
pub fn sign_gpu_commit(
    signing_key: &SigningKey,
    work_id: u64,
    job_digest: [u8; 32],
    output_digest: [u8; 32],
    base_epoch: u64,
    result_seq: u64,
    timestamp_ms: u64,
) -> Result<GpuWorkCommit, ServerProfileError> {
    let mut commit = GpuWorkCommit {
        work_id,
        job_digest,
        output_digest,
        base_epoch,
        result_seq,
        worker_pubkey: signing_key.verifying_key().to_bytes(),
        timestamp_ms,
        signature: [0_u8; 64],
    };
    let digest = gpu_commit_signing_digest(&commit)?;
    let sig = signing_key.sign(&digest);
    commit.signature = sig.to_bytes();
    Ok(commit)
}

/// Strictly verify a [`GpuWorkCommit`]'s Ed25519 signature over its domain-separated digest.
pub fn verify_gpu_commit(commit: &GpuWorkCommit) -> Result<(), ServerProfileError> {
    let verifying_key = VerifyingKey::from_bytes(&commit.worker_pubkey)
        .map_err(|err| ServerProfileError::GpuCommit(format!("invalid pubkey: {err}")))?;
    let signature = Signature::from_bytes(&commit.signature);
    let digest = gpu_commit_signing_digest(commit)?;
    verifying_key
        .verify_strict(&digest, &signature)
        .map_err(|err| {
            ServerProfileError::GpuCommit(format!("signature verification failed: {err}"))
        })
}

/// Monotonic per-worker ledger verifying and recording [`GpuWorkCommit`]s.
#[derive(Debug, Default)]
pub struct GpuCommitLedger {
    last_seq: BTreeMap<([u8; 32], u64), u64>,
}

impl GpuCommitLedger {
    /// Create an empty commit ledger.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Verify signature and enforce strictly increasing `result_seq` per `(worker_pubkey, base_epoch)`.
    pub fn admit(&mut self, commit: &GpuWorkCommit) -> Result<(), ServerProfileError> {
        verify_gpu_commit(commit)?;
        let key = (commit.worker_pubkey, commit.base_epoch);
        if let Some(prev) = self.last_seq.get(&key)
            && commit.result_seq <= *prev
        {
            return Err(ServerProfileError::GpuCommit(format!(
                "result_seq {} did not advance past {prev}",
                commit.result_seq
            )));
        }
        self.last_seq.insert(key, commit.result_seq);
        Ok(())
    }
}
