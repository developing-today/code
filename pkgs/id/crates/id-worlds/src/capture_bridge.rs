//! Flat-file high-frequency capture bridge into a graph journal (`IDEA-0559`, #21503).
//!
//! Workloads that produce more than a few thousand events a second, or that
//! must stay inside a sub-millisecond tick budget (120 Hz simulation inputs,
//! raw telemetry), cannot sign and index every event as a graph record. This
//! bridge keeps the per-frame cost to an append and a keyed BLAKE3 MAC:
//!
//! 1. [`CaptureRing`] appends each frame to a local flat file as
//!    `[seq u64][len u32][frame][mac 32]`, where every MAC chains over the
//!    previous one under a host-held key. No frame is signed.
//! 2. Every [`CaptureConfig::seal_every_frames`] frames, or once
//!    [`CaptureConfig::seal_every_ms`] has passed since the segment's first
//!    frame, [`CaptureRing::seal`] compresses the pending frames into one
//!    `id.blob/v1` [`BlobObjectV1`] and commits it with **one** signed
//!    `id.journal.entry/v1` segment entry ([`SegmentCommit`]). Two
//!    signatures per segment replace one per frame.
//! 3. [`ReplayCursor`] replays sealed segments in journal order and proves
//!    exact equivalence: the blob bytes match the signed blob object, the
//!    entry commits that blob, frame sequence numbers are contiguous across
//!    segments, and the public state hash chain recomputes to the committed
//!    value.
//!
//! Crash recovery ([`CaptureRing::recover`]) walks the ring file, keeps every
//! record whose MAC chain verifies, drops a torn final record and fails
//! closed ([`CaptureError::Tampered`]) on a bad record that is followed by
//! more data. Frames that were appended but not yet flushed by
//! [`CaptureRing::flush`] or [`CaptureRing::sync`] may be lost in a crash.
//!
//! Time is passed in by the caller (`now_ms`), so sealing decisions are
//! deterministic and testable.

use std::fs::{File, OpenOptions};
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use ed25519_dalek::SigningKey;
use flate2::Compression;
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use id_core::canonical_cbor::{CborError, Value, decode_canonical, encode_canonical};
use id_core::content_id::raw_content_id;
use id_core::graph::blob_object::{
    BlobEncryptionProfile, BlobMetadata, BlobObjectError, BlobObjectV1, BlobResidencyScope,
    DEFAULT_BAO_CHUNK_LOG, LogicalBlobId, MAX_BLOB_BYTE_LEN, OpenedBlobObject,
};
use id_core::graph::journal::{
    JournalEntry, JournalError, JournalId, JournalMode, JournalPayload, OpenedJournalEntry,
    WriterSetSpec,
};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};
use thiserror::Error;

/// Schema string committed inside every segment entry payload.
pub const CAPTURE_SEGMENT_SCHEMA: &str = "id.capture.segment/v1";

/// Media type of a sealed segment blob.
pub const CAPTURE_SEGMENT_MEDIA_TYPE: &str = "application/vnd.id.capture-segment";

/// Codec recorded in a sealed segment blob's metadata.
pub const CAPTURE_SEGMENT_CODEC: &str = "zlib";

/// Largest single frame the ring accepts (`64 KiB`).
pub const MAX_FRAME_BYTES: usize = 64 * 1024;

/// Most frames one segment may hold.
pub const MAX_SEGMENT_FRAMES: u32 = 1 << 20;

/// Largest decompressed segment body replay will inflate (`256 MiB`).
pub const MAX_SEGMENT_BODY_BYTES: u64 = 256 * 1024 * 1024;

/// Ring file magic (`8` bytes).
const RING_MAGIC: &[u8; 8] = b"IDCAPv1\0";

/// Ring header: magic, first sequence number, anchor state.
const RING_HEADER_LEN: usize = 8 + 8 + 32;

/// Per-record framing overhead: sequence, length and MAC.
const RECORD_OVERHEAD: usize = 8 + 4 + 32;

/// Segment body header: first sequence number and frame count.
const BODY_HEADER_LEN: usize = 8 + 4;

const MAC_START_DOMAIN: &[u8] = b"id/capture-mac-start/v1\0";
const STATE_DOMAIN: &str = "id/capture-state/v1";
const GENESIS_STATE_DOMAIN: &str = "id/capture-genesis-state/v1";
const LOGICAL_BLOB_DOMAIN: &str = "id/capture-segment-logical/v1";

/// Errors from capture, sealing and replay.
#[derive(Debug, Error)]
pub enum CaptureError {
    /// Ring file I/O failed.
    #[error("capture ring I/O: {0}")]
    Io(#[from] std::io::Error),
    /// The ring file does not start with a valid header.
    #[error("capture ring header is missing or invalid")]
    BadHeader,
    /// A record that is followed by more data failed its MAC or framing,
    /// so the ring was altered or the wrong key was supplied.
    #[error("capture ring record at seq {seq} failed verification")]
    Tampered {
        /// Sequence number the bad record should have carried.
        seq: u64,
    },
    /// A frame exceeds [`MAX_FRAME_BYTES`].
    #[error("frame of {len} bytes exceeds the 65536-byte limit")]
    FrameTooLarge {
        /// Offending frame length.
        len: usize,
    },
    /// The segment already holds [`MAX_SEGMENT_FRAMES`] frames.
    #[error("segment is full; seal before appending")]
    SegmentFull,
    /// Sealing was requested with no pending frames.
    #[error("no pending frames to seal")]
    EmptySegment,
    /// The sealed segment would exceed the blob size limit, or its
    /// uncompressed body would exceed replay's body limit (#25095).
    #[error("sealed segment exceeds the blob size limit")]
    SegmentTooLarge,
    /// The sequence counter would overflow.
    #[error("capture sequence number overflow")]
    SeqOverflow,
    /// A journal entry is not a capture segment commit.
    #[error("journal entry is not a capture segment: {0}")]
    NotASegment(String),
    /// The segment bytes, blob object or entry do not agree.
    #[error("segment does not match its commitment: {0}")]
    Mismatch(&'static str),
    /// Segments were replayed out of order or with a gap.
    #[error("segment continuity broken: expected seq {expected}, found {found}")]
    Discontinuous {
        /// Next sequence number the cursor expected.
        expected: u64,
        /// First sequence number the segment carried.
        found: u64,
    },
    /// Signing or opening the journal entry failed.
    #[error("journal: {0}")]
    Journal(#[from] JournalError),
    /// Signing or verifying the blob object failed.
    #[error("blob object: {0}")]
    Blob(#[from] BlobObjectError),
    /// Canonical CBOR encoding or decoding failed.
    #[error("cbor: {0}")]
    Cbor(#[from] CborError),
}

impl CaptureError {
    /// Stable machine-readable error class.
    #[must_use]
    pub const fn class(&self) -> &'static str {
        match self {
            Self::Io(_) => "io",
            Self::BadHeader => "bad_header",
            Self::Tampered { .. } => "tampered",
            Self::FrameTooLarge { .. } => "frame_too_large",
            Self::SegmentFull => "segment_full",
            Self::EmptySegment => "empty_segment",
            Self::SegmentTooLarge => "segment_too_large",
            Self::SeqOverflow => "seq_overflow",
            Self::NotASegment(_) => "not_a_segment",
            Self::Mismatch(_) => "mismatch",
            Self::Discontinuous { .. } => "discontinuous",
            Self::Journal(_) => "journal",
            Self::Blob(_) => "blob",
            Self::Cbor(_) => "cbor",
        }
    }
}

/// When a ring seals its pending frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CaptureConfig {
    /// Seal once this many frames are pending.
    pub seal_every_frames: u32,
    /// Seal once this many milliseconds have passed since the segment's first frame.
    pub seal_every_ms: u64,
}

impl CaptureConfig {
    /// The research default: `256` frames or `2,000 ms`, whichever comes first.
    pub const DEFAULT: Self = Self {
        seal_every_frames: 256,
        seal_every_ms: 2_000,
    };
}

impl Default for CaptureConfig {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Public state hash before a journal's first captured frame.
#[must_use]
pub fn genesis_state(journal_id: &JournalId) -> [u8; 32] {
    blake3::derive_key(GENESIS_STATE_DOMAIN, journal_id.content_id().digest())
}

/// Advance the public state hash over one frame.
#[must_use]
pub fn advance_state(state: &[u8; 32], seq: u64, frame: &[u8]) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new_derive_key(STATE_DOMAIN);
    hasher.update(state);
    hasher.update(&seq.to_le_bytes());
    hasher.update(&(frame.len() as u64).to_le_bytes());
    hasher.update(frame);
    *hasher.finalize().as_bytes()
}

fn mac_start(key: &[u8; 32], first_seq: u64, anchor: &[u8; 32]) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new_keyed(key);
    hasher.update(MAC_START_DOMAIN);
    hasher.update(&first_seq.to_le_bytes());
    hasher.update(anchor);
    *hasher.finalize().as_bytes()
}

fn mac_next(key: &[u8; 32], prev: &[u8; 32], seq: u64, frame: &[u8]) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new_keyed(key);
    hasher.update(prev);
    hasher.update(&seq.to_le_bytes());
    hasher.update(&(frame.len() as u64).to_le_bytes());
    hasher.update(frame);
    *hasher.finalize().as_bytes()
}

/// What [`CaptureRing::recover`] found in the ring file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Recovery {
    /// Frames whose MAC chain verified and are pending again.
    pub frames_recovered: u32,
    /// Bytes of a torn final record that were truncated away.
    pub torn_bytes_dropped: u64,
}

/// The journal side of sealing: who signs, into which journal, after which entry.
///
/// The sealer keeps the journal head, so consecutive seals chain their
/// entries. Its signing key must be in `writer_set`.
pub struct SegmentSealer {
    /// Graph the blob objects and entries are signed into.
    pub graph: LogicalGraphId,
    /// Journal the segment entries extend.
    pub journal_id: JournalId,
    /// Journal ordering mode.
    pub mode: JournalMode,
    /// Writer set the signing key must belong to.
    pub writer_set: WriterSetSpec,
    /// Signing context string.
    pub context: String,
    /// Signer identifier.
    pub signer_id: String,
    /// Encryption profile declared on segment blobs.
    pub encryption: BlobEncryptionProfile,
    /// Residency scope declared on segment blobs.
    pub residency_scope: BlobResidencyScope,
    key: SigningKey,
    next_entry_seq: u64,
    head: EnvelopeId,
}

impl std::fmt::Debug for SegmentSealer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SegmentSealer")
            .field("journal_id", &self.journal_id)
            .field("mode", &self.mode)
            .field("signer", &self.key.verifying_key().to_bytes())
            .field("next_entry_seq", &self.next_entry_seq)
            .field("head", &self.head)
            .finish_non_exhaustive()
    }
}

impl SegmentSealer {
    /// A sealer that appends to an empty journal, starting at entry `seq = 1`.
    #[must_use]
    pub fn new(
        graph: LogicalGraphId,
        journal_id: JournalId,
        mode: JournalMode,
        writer_set: WriterSetSpec,
        key: SigningKey,
    ) -> Self {
        Self {
            graph,
            journal_id,
            mode,
            writer_set,
            context: "id/capture".to_owned(),
            signer_id: "capture".to_owned(),
            encryption: BlobEncryptionProfile::Plaintext,
            residency_scope: BlobResidencyScope::Unscoped,
            key,
            next_entry_seq: 1,
            head: journal_id,
        }
    }

    /// Continue after an existing journal head (`head` is the last entry's id).
    #[must_use]
    pub const fn resume_after(mut self, last_entry_seq: u64, head: EnvelopeId) -> Self {
        self.next_entry_seq = last_entry_seq.saturating_add(1);
        self.head = head;
        self
    }

    /// Entry sequence number the next seal will use.
    #[must_use]
    pub const fn next_entry_seq(&self) -> u64 {
        self.next_entry_seq
    }

    /// Envelope id the next seal will name as its predecessor.
    #[must_use]
    pub const fn head(&self) -> EnvelopeId {
        self.head
    }
}

/// The commitment one segment entry carries (`id.capture.segment/v1`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SegmentCommit {
    /// Sequence number of the segment's first frame.
    pub first_seq: u64,
    /// Number of frames in the segment (`>= 1`).
    pub frame_count: u32,
    /// Envelope id of the segment's `id.blob/v1` object.
    pub blob_id: EnvelopeId,
    /// Public state hash before the segment's first frame.
    pub prev_state: [u8; 32],
    /// Public state hash after the segment's last frame.
    pub state: [u8; 32],
}

impl SegmentCommit {
    /// Sequence number of the segment's last frame.
    #[must_use]
    pub fn last_seq(&self) -> u64 {
        self.first_seq
            .saturating_add(u64::from(self.frame_count).saturating_sub(1))
    }

    fn to_value(self) -> Value {
        Value::Map(vec![
            (
                Value::Text("schema".to_owned()),
                Value::Text(CAPTURE_SEGMENT_SCHEMA.to_owned()),
            ),
            (
                Value::Text("first_seq".to_owned()),
                Value::UInt(self.first_seq),
            ),
            (
                Value::Text("frame_count".to_owned()),
                Value::UInt(u64::from(self.frame_count)),
            ),
            (
                Value::Text("blob_id".to_owned()),
                Value::Bytes(self.blob_id.content_id().digest().to_vec()),
            ),
            (
                Value::Text("prev_state".to_owned()),
                Value::Bytes(self.prev_state.to_vec()),
            ),
            (
                Value::Text("state".to_owned()),
                Value::Bytes(self.state.to_vec()),
            ),
        ])
    }

    /// Encode as canonical CBOR.
    pub fn to_cbor_bytes(self) -> Result<Vec<u8>, CaptureError> {
        Ok(encode_canonical(&self.to_value())?)
    }

    /// Decode from the payload of a segment journal entry.
    pub fn from_entry(entry: &JournalEntry) -> Result<Self, CaptureError> {
        let JournalPayload::InlineCbor(bytes) = &entry.payload else {
            return Err(CaptureError::NotASegment(
                "payload is not inline".to_owned(),
            ));
        };
        let value = decode_canonical(bytes)?;
        let Value::Map(map) = value else {
            return Err(CaptureError::NotASegment("payload is not a map".to_owned()));
        };
        let field = |name: &str| {
            map.iter()
                .find(|(k, _)| matches!(k, Value::Text(t) if t == name))
                .map(|(_, v)| v)
                .ok_or_else(|| CaptureError::NotASegment(format!("missing `{name}`")))
        };
        if map.len() != 6 {
            return Err(CaptureError::NotASegment("unexpected fields".to_owned()));
        }
        match field("schema")? {
            Value::Text(s) if s == CAPTURE_SEGMENT_SCHEMA => {}
            _ => return Err(CaptureError::NotASegment("wrong schema".to_owned())),
        }
        let uint = |name: &str| match field(name)? {
            Value::UInt(n) => Ok(*n),
            _ => Err(CaptureError::NotASegment(format!(
                "`{name}` not an integer"
            ))),
        };
        let digest = |name: &str| match field(name)? {
            Value::Bytes(b) => <[u8; 32]>::try_from(b.as_slice())
                .map_err(|_e| CaptureError::NotASegment(format!("`{name}` not 32 bytes"))),
            _ => Err(CaptureError::NotASegment(format!("`{name}` not bytes"))),
        };
        let first_seq = uint("first_seq")?;
        let frame_count = u32::try_from(uint("frame_count")?)
            .ok()
            .filter(|n| (1..=MAX_SEGMENT_FRAMES).contains(n))
            .ok_or_else(|| CaptureError::NotASegment("frame_count out of range".to_owned()))?;
        if first_seq.checked_add(u64::from(frame_count)).is_none() {
            return Err(CaptureError::NotASegment("seq range overflows".to_owned()));
        }
        Ok(Self {
            first_seq,
            frame_count,
            blob_id: EnvelopeId::from_content_id(ContentId::new(
                HashProfile::RawBlake3_256,
                digest("blob_id")?,
            )),
            prev_state: digest("prev_state")?,
            state: digest("state")?,
        })
    }
}

/// One sealed segment: the stored bytes, their blob object and the journal entry.
#[derive(Clone, Debug)]
pub struct SealedSegment {
    /// Compressed segment bytes to put in the blob store.
    pub bytes: Vec<u8>,
    /// Signed `id.blob/v1` object describing `bytes`.
    pub blob: OpenedBlobObject,
    /// Signed `id.journal.entry/v1` committing the blob and state.
    pub entry: OpenedJournalEntry,
    /// The decoded commitment.
    pub commit: SegmentCommit,
}

/// Append-only flat-file capture ring with a keyed MAC chain.
pub struct CaptureRing {
    path: PathBuf,
    writer: BufWriter<File>,
    mac_key: [u8; 32],
    config: CaptureConfig,
    first_seq: u64,
    next_seq: u64,
    mac: [u8; 32],
    anchor: [u8; 32],
    state: [u8; 32],
    pending: Vec<Vec<u8>>,
    segment_started_ms: Option<u64>,
}

impl std::fmt::Debug for CaptureRing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CaptureRing")
            .field("path", &self.path)
            .field("config", &self.config)
            .field("first_seq", &self.first_seq)
            .field("next_seq", &self.next_seq)
            .field("pending", &self.pending.len())
            .finish_non_exhaustive()
    }
}

impl CaptureRing {
    /// Create (or truncate) a ring file whose first frame will carry
    /// `first_seq`, chained after public state `anchor`.
    ///
    /// For a fresh journal use `first_seq = 1` and [`genesis_state`].
    pub fn create(
        path: impl AsRef<Path>,
        mac_key: [u8; 32],
        config: CaptureConfig,
        first_seq: u64,
        anchor: [u8; 32],
    ) -> Result<Self, CaptureError> {
        let path = path.as_ref().to_path_buf();
        let file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&path)?;
        let mut ring = Self {
            path,
            writer: BufWriter::new(file),
            mac_key,
            config,
            first_seq,
            next_seq: first_seq,
            mac: mac_start(&mac_key, first_seq, &anchor),
            anchor,
            state: anchor,
            pending: Vec::new(),
            segment_started_ms: None,
        };
        ring.write_header()?;
        Ok(ring)
    }

    /// Reopen a ring file after a crash, keeping every verified frame.
    ///
    /// `now_ms` restarts the segment timer when frames were recovered.
    pub fn recover(
        path: impl AsRef<Path>,
        mac_key: [u8; 32],
        config: CaptureConfig,
        now_ms: u64,
    ) -> Result<(Self, Recovery), CaptureError> {
        let path = path.as_ref().to_path_buf();
        let data = std::fs::read(&path)?;
        let mut file = OpenOptions::new().write(true).open(&path)?;
        let header = data.get(..RING_HEADER_LEN).ok_or(CaptureError::BadHeader)?;
        if header.get(..8) != Some(RING_MAGIC) {
            return Err(CaptureError::BadHeader);
        }
        let first_seq = u64::from_le_bytes(
            header
                .get(8..16)
                .and_then(|slice| slice.try_into().ok())
                .ok_or(CaptureError::BadHeader)?,
        );
        let anchor: [u8; 32] = header
            .get(16..48)
            .and_then(|slice| slice.try_into().ok())
            .ok_or(CaptureError::BadHeader)?;

        let mut mac = mac_start(&mac_key, first_seq, &anchor);
        let mut state = anchor;
        let mut pending = Vec::new();
        let mut seq = first_seq;
        let mut pos = RING_HEADER_LEN;
        let end = data.len();
        while pos < end {
            let remaining = data.get(pos..).unwrap_or_default();
            let Some((frame, record_mac, used)) = parse_record(remaining, &mac_key, &mac, seq)
            else {
                // A torn final record is dropped; a bad record with
                // anything after it means the ring was altered.
                let declared = record_len(remaining);
                if declared.is_some_and(|len| pos.checked_add(len).is_some_and(|next| next < end)) {
                    return Err(CaptureError::Tampered { seq });
                }
                break;
            };
            state = advance_state(&state, seq, frame);
            mac = record_mac;
            pending.push(frame.to_vec());
            pos = pos.saturating_add(used);
            seq = seq.checked_add(1).ok_or(CaptureError::SeqOverflow)?;
        }
        let torn = end.saturating_sub(pos) as u64;
        if torn > 0 {
            file.set_len(pos as u64)?;
            file.sync_data()?;
        }
        file.seek(SeekFrom::Start(pos as u64))?;
        let frames_recovered =
            u32::try_from(pending.len()).map_err(|_e| CaptureError::SegmentFull)?;
        let ring = Self {
            path,
            writer: BufWriter::new(file),
            mac_key,
            config,
            first_seq,
            next_seq: seq,
            mac,
            anchor,
            state,
            segment_started_ms: (!pending.is_empty()).then_some(now_ms),
            pending,
        };
        Ok((
            ring,
            Recovery {
                frames_recovered,
                torn_bytes_dropped: torn,
            },
        ))
    }

    /// Append one frame and return its sequence number.
    ///
    /// The frame is written to the ring buffer only; call [`Self::flush`]
    /// or [`Self::sync`] to make it survive a crash.
    pub fn append(&mut self, frame: &[u8], now_ms: u64) -> Result<u64, CaptureError> {
        if frame.len() > MAX_FRAME_BYTES {
            return Err(CaptureError::FrameTooLarge { len: frame.len() });
        }
        if self.pending.len() >= MAX_SEGMENT_FRAMES as usize {
            return Err(CaptureError::SegmentFull);
        }
        let seq = self.next_seq;
        let next = seq.checked_add(1).ok_or(CaptureError::SeqOverflow)?;
        let mac = mac_next(&self.mac_key, &self.mac, seq, frame);
        let len = u32::try_from(frame.len())
            .map_err(|_e| CaptureError::FrameTooLarge { len: frame.len() })?;
        self.writer.write_all(&seq.to_le_bytes())?;
        self.writer.write_all(&len.to_le_bytes())?;
        self.writer.write_all(frame)?;
        self.writer.write_all(&mac)?;
        self.mac = mac;
        self.state = advance_state(&self.state, seq, frame);
        self.pending.push(frame.to_vec());
        self.next_seq = next;
        self.segment_started_ms.get_or_insert(now_ms);
        Ok(seq)
    }

    /// Push buffered records to the operating system.
    pub fn flush(&mut self) -> Result<(), CaptureError> {
        self.writer.flush()?;
        Ok(())
    }

    /// Flush and `fsync` the ring file.
    pub fn sync(&mut self) -> Result<(), CaptureError> {
        self.writer.flush()?;
        self.writer.get_ref().sync_data()?;
        Ok(())
    }

    /// Whether the pending segment has reached its frame or time bound.
    #[must_use]
    pub fn should_seal(&self, now_ms: u64) -> bool {
        if self.pending.is_empty() {
            return false;
        }
        self.pending.len() >= self.config.seal_every_frames as usize
            || self
                .segment_started_ms
                .is_some_and(|start| now_ms.saturating_sub(start) >= self.config.seal_every_ms)
    }

    /// Frames waiting to be sealed.
    #[must_use]
    pub fn pending(&self) -> &[Vec<u8>] {
        &self.pending
    }

    /// Sequence number the next appended frame will carry.
    #[must_use]
    pub const fn next_seq(&self) -> u64 {
        self.next_seq
    }

    /// Public state hash after the last appended frame.
    #[must_use]
    pub const fn state(&self) -> [u8; 32] {
        self.state
    }

    /// Path of the ring file.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Seal the pending frames into one blob object and one journal entry,
    /// then restart the ring file after them.
    ///
    /// The ring is reset only after both signatures succeed, so a failed
    /// seal leaves every pending frame in place.
    pub fn seal(&mut self, sealer: &mut SegmentSealer) -> Result<SealedSegment, CaptureError> {
        self.seal_with_body_limit(sealer, MAX_SEGMENT_BODY_BYTES)
    }

    /// Seal with an explicit uncompressed-body limit (#25095): replay
    /// refuses to inflate a body past [`MAX_SEGMENT_BODY_BYTES`], so a
    /// body that would cross the limit is refused here, before anything
    /// is compressed, signed or committed, and the pending frames stay
    /// in place for a retry or explicit handling.
    fn seal_with_body_limit(
        &mut self,
        sealer: &mut SegmentSealer,
        replay_body_limit: u64,
    ) -> Result<SealedSegment, CaptureError> {
        if self.pending.is_empty() {
            return Err(CaptureError::EmptySegment);
        }
        if uncompressed_body_bytes(self.pending.iter().map(Vec::len))? > replay_body_limit {
            return Err(CaptureError::SegmentTooLarge);
        }
        let frame_count =
            u32::try_from(self.pending.len()).map_err(|_e| CaptureError::SegmentFull)?;
        let bytes = compress_body(self.first_seq, frame_count, &self.pending)?;
        if bytes.len() as u64 > MAX_BLOB_BYTE_LEN {
            return Err(CaptureError::SegmentTooLarge);
        }
        let blob = BlobObjectV1 {
            logical_id: segment_logical_id(&sealer.journal_id, self.first_seq),
            content_id: raw_content_id(&bytes),
            bao_chunk_log: DEFAULT_BAO_CHUNK_LOG,
            byte_len: bytes.len() as u64,
            media_type: CAPTURE_SEGMENT_MEDIA_TYPE.to_owned(),
            encryption: sealer.encryption,
            residency_scope: sealer.residency_scope.clone(),
            metadata: Some(BlobMetadata {
                codec: Some(CAPTURE_SEGMENT_CODEC.to_owned()),
                ..BlobMetadata::default()
            }),
        }
        .sign(
            sealer.graph,
            sealer.context.clone(),
            sealer.signer_id.clone(),
            &sealer.key,
        )?;
        let commit = SegmentCommit {
            first_seq: self.first_seq,
            frame_count,
            blob_id: blob.id,
            prev_state: self.anchor,
            state: self.state,
        };
        let entry = JournalEntry {
            journal_id: sealer.journal_id,
            seq: sealer.next_entry_seq,
            prev: vec![sealer.head],
            skip_prev: None,
            writer_set_epoch: sealer.writer_set.epoch,
            payload: JournalPayload::InlineCbor(commit.to_cbor_bytes()?),
        }
        .sign_checked(
            sealer.graph,
            sealer.context.clone(),
            sealer.signer_id.clone(),
            &sealer.key,
            sealer.mode,
            &sealer.writer_set,
        )?;
        sealer.next_entry_seq = sealer.next_entry_seq.saturating_add(1);
        sealer.head = entry.id;

        self.first_seq = self.next_seq;
        self.anchor = self.state;
        self.mac = mac_start(&self.mac_key, self.first_seq, &self.anchor);
        self.pending.clear();
        self.segment_started_ms = None;
        self.writer.flush()?;
        let file = self.writer.get_mut();
        file.set_len(0)?;
        file.seek(SeekFrom::Start(0))?;
        self.write_header()?;
        self.sync()?;

        Ok(SealedSegment {
            bytes,
            blob,
            entry,
            commit,
        })
    }

    fn write_header(&mut self) -> Result<(), CaptureError> {
        self.writer.write_all(RING_MAGIC)?;
        self.writer.write_all(&self.first_seq.to_le_bytes())?;
        self.writer.write_all(&self.anchor)?;
        self.writer.flush()?;
        Ok(())
    }
}

/// Declared full length of the record starting at `data`, if its header is complete.
fn record_len(data: &[u8]) -> Option<usize> {
    let len_bytes: [u8; 4] = data.get(8..12)?.try_into().ok()?;
    let len = u32::from_le_bytes(len_bytes) as usize;
    if len > MAX_FRAME_BYTES {
        // An impossible length cannot be a torn write of a valid record.
        return Some(0);
    }
    RECORD_OVERHEAD.checked_add(len)
}

/// Parse and verify one record; `None` if it is incomplete or does not verify.
fn parse_record<'a>(
    data: &'a [u8],
    key: &[u8; 32],
    prev_mac: &[u8; 32],
    expected_seq: u64,
) -> Option<(&'a [u8], [u8; 32], usize)> {
    let total = record_len(data)?;
    if total == 0 || data.len() < total {
        return None;
    }
    let seq = u64::from_le_bytes(data.get(..8)?.try_into().ok()?);
    let mac_start = total.checked_sub(32)?;
    let frame = data.get(12..mac_start)?;
    let mac: [u8; 32] = data.get(mac_start..total)?.try_into().ok()?;
    if seq != expected_seq {
        return None;
    }
    let want = mac_next(key, prev_mac, seq, frame);
    if !bool::from(subtle::ConstantTimeEq::ct_eq(&want[..], &mac[..])) {
        return None;
    }
    Some((frame, mac, total))
}

fn segment_logical_id(journal_id: &JournalId, first_seq: u64) -> LogicalBlobId {
    let mut hasher = blake3::Hasher::new_derive_key(LOGICAL_BLOB_DOMAIN);
    hasher.update(journal_id.content_id().digest());
    hasher.update(&first_seq.to_le_bytes());
    LogicalBlobId::new(*hasher.finalize().as_bytes())
}

/// Uncompressed length of the segment body for frames of the given
/// lengths: the [`BODY_HEADER_LEN`] header plus a 4-byte length prefix
/// and the payload of every frame (#25095). This is the length replay's
/// inflation bound ([`MAX_SEGMENT_BODY_BYTES`]) is measured against.
fn uncompressed_body_bytes(
    frame_lengths: impl IntoIterator<Item = usize>,
) -> Result<u64, CaptureError> {
    let mut bytes = BODY_HEADER_LEN as u64;
    for frame_len in frame_lengths {
        if frame_len > MAX_FRAME_BYTES {
            return Err(CaptureError::FrameTooLarge { len: frame_len });
        }
        let frame_len = u64::try_from(frame_len).map_err(|_error| CaptureError::SegmentTooLarge)?;
        bytes = bytes
            .checked_add(4)
            .and_then(|total| total.checked_add(frame_len))
            .ok_or(CaptureError::SegmentTooLarge)?;
    }
    Ok(bytes)
}

fn compress_body(
    first_seq: u64,
    frame_count: u32,
    frames: &[Vec<u8>],
) -> Result<Vec<u8>, CaptureError> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(&first_seq.to_le_bytes())?;
    encoder.write_all(&frame_count.to_le_bytes())?;
    for frame in frames {
        let len = u32::try_from(frame.len())
            .map_err(|_e| CaptureError::FrameTooLarge { len: frame.len() })?;
        encoder.write_all(&len.to_le_bytes())?;
        encoder.write_all(frame)?;
    }
    Ok(encoder.finish()?)
}

struct DecodedSegmentBody {
    frames: Vec<Vec<u8>>,
    state: [u8; 32],
}

fn decompress_body(
    bytes: &[u8],
    commit: &SegmentCommit,
    retain_frames: bool,
) -> Result<DecodedSegmentBody, CaptureError> {
    let limit = (BODY_HEADER_LEN as u64)
        .saturating_add(u64::from(commit.frame_count) * (4 + MAX_FRAME_BYTES as u64))
        .min(MAX_SEGMENT_BODY_BYTES);
    let mut body = ZlibDecoder::new(bytes).take(limit.saturating_add(1));
    let mut first = [0u8; 8];
    let mut count = [0u8; 4];
    read_segment_bytes(&mut body, &mut first)?;
    read_segment_bytes(&mut body, &mut count)?;
    let first_seq = u64::from_le_bytes(first);
    let count = u32::from_le_bytes(count);
    if first_seq != commit.first_seq || count != commit.frame_count {
        return Err(CaptureError::Mismatch(
            "segment body range differs from commit",
        ));
    }

    let mut frames = Vec::with_capacity(if retain_frames { count as usize } else { 0 });
    let mut frame = Vec::new();
    let mut state = commit.prev_state;
    for offset in 0..u64::from(count) {
        let mut encoded_len = [0u8; 4];
        read_segment_bytes(&mut body, &mut encoded_len)?;
        let len = u32::from_le_bytes(encoded_len) as usize;
        if len > MAX_FRAME_BYTES {
            return Err(CaptureError::Mismatch(
                "segment frame exceeds the frame limit",
            ));
        }
        // Reserve the final byte for an EOF check. Read the payload directly
        // into its returned buffer instead of retaining a second full body.
        if len as u64 >= body.limit() {
            return Err(CaptureError::Mismatch(
                "segment body exceeds its declared bound",
            ));
        }
        frame.resize(len, 0);
        read_segment_bytes(&mut body, &mut frame)?;
        let frame_seq = first_seq
            .checked_add(offset)
            .ok_or(CaptureError::SeqOverflow)?;
        state = advance_state(&state, frame_seq, &frame);
        if retain_frames {
            frames.push(std::mem::take(&mut frame));
        }
    }

    let mut trailing = [0u8; 1];
    loop {
        match body.read(&mut trailing) {
            Ok(0) => return Ok(DecodedSegmentBody { frames, state }),
            Ok(_) if body.limit() == 0 => {
                return Err(CaptureError::Mismatch(
                    "segment body exceeds its declared bound",
                ));
            }
            Ok(_) => return Err(CaptureError::Mismatch("segment body has trailing bytes")),
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return Err(CaptureError::Mismatch("segment body does not decompress")),
        }
    }
}

fn read_segment_bytes(reader: &mut impl Read, bytes: &mut [u8]) -> Result<(), CaptureError> {
    reader.read_exact(bytes).map_err(|error| {
        if error.kind() == std::io::ErrorKind::UnexpectedEof {
            CaptureError::Mismatch("segment body is truncated")
        } else {
            CaptureError::Mismatch("segment body does not decompress")
        }
    })
}

/// A replayed segment: its commitment and the exact frames it sealed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplayedSegment {
    /// The verified commitment.
    pub commit: SegmentCommit,
    /// Frames in sequence order, starting at `commit.first_seq`.
    pub frames: Vec<Vec<u8>>,
}

/// Maximum segments accepted by a single all-or-nothing verification call.
pub const MAX_VERIFY_BATCH_SEGMENTS: usize = 8;

/// Borrowed inputs for one segment of a verified replay batch.
#[derive(Clone, Copy)]
pub struct ReplaySegmentRef<'a> {
    /// The journal entry already opened by the caller.
    pub entry: &'a OpenedJournalEntry,
    /// The blob object described by that entry.
    pub blob: &'a OpenedBlobObject,
    /// The compressed bytes to verify.
    pub bytes: &'a [u8],
}

impl std::fmt::Debug for ReplaySegmentRef<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReplaySegmentRef")
            .field("bytes_len", &self.bytes.len())
            .finish_non_exhaustive()
    }
}

/// An all-or-nothing replay batch could not be verified.
#[derive(Debug, Error)]
pub enum ReplayBatchError {
    /// More segments were supplied than the batch accepts.
    #[error("replay batch exceeds the segment count limit")]
    TooManySegments,
    /// The supplied compressed bytes exceed the caller's budget.
    #[error("replay batch exceeds its compressed byte budget")]
    ByteBudget,
    /// An individual segment was refused.
    #[error("replay batch segment {index}: {error}")]
    Segment {
        /// Zero-based index in the supplied batch.
        index: usize,
        /// The same verification error as for an individual segment.
        #[source]
        error: CaptureError,
    },
}

/// Replays sealed segments in journal order, checking continuity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReplayCursor {
    next_seq: u64,
    state: [u8; 32],
}

impl ReplayCursor {
    /// A cursor at the start of a journal's capture stream (`seq = 1`).
    #[must_use]
    pub fn new(journal_id: &JournalId) -> Self {
        Self {
            next_seq: 1,
            state: genesis_state(journal_id),
        }
    }

    /// A cursor that resumes at `next_seq` after public state `state`.
    #[must_use]
    pub const fn resume(next_seq: u64, state: [u8; 32]) -> Self {
        Self { next_seq, state }
    }

    /// Sequence number the next segment must start at.
    #[must_use]
    pub const fn next_seq(&self) -> u64 {
        self.next_seq
    }

    /// Public state hash after the last replayed frame.
    #[must_use]
    pub const fn state(&self) -> [u8; 32] {
        self.state
    }

    /// Verify one segment against its entry and blob object and advance.
    ///
    /// The caller is responsible for the entry's place in the journal fold
    /// (signature, writer set and chain); this checks that the stored bytes
    /// are exactly what the entry committed.
    pub fn apply(
        &mut self,
        entry: &OpenedJournalEntry,
        blob: &OpenedBlobObject,
        bytes: &[u8],
    ) -> Result<ReplayedSegment, CaptureError> {
        self.apply_inner(entry, blob, bytes, true)
    }

    /// Verify one segment and advance without storing decoded frames.
    ///
    /// The caller still verifies the entry's place in the journal, as with
    /// [Self::apply]. Verification reuses one bounded frame buffer.
    ///
    /// # Errors
    /// Refuses the same blob, commitment, and continuity errors as replay.
    pub fn verify(
        &mut self,
        entry: &OpenedJournalEntry,
        blob: &OpenedBlobObject,
        bytes: &[u8],
    ) -> Result<SegmentCommit, CaptureError> {
        self.apply_inner(entry, blob, bytes, false)
            .map(|segment| segment.commit)
    }

    /// Verify a bounded batch without retaining frames. Commit cursor state
    /// only if every segment is valid, in order, and within the byte budget.
    /// The caller still verifies the entries' place in the journal fold.
    ///
    /// # Errors
    /// Refuses excessive count or input bytes before decoding, and reports
    /// the first refused segment and its zero-based input index.
    pub fn verify_batch(
        &mut self,
        segments: &[ReplaySegmentRef<'_>],
        compressed_byte_budget: usize,
    ) -> Result<Vec<SegmentCommit>, ReplayBatchError> {
        if segments.len() > MAX_VERIFY_BATCH_SEGMENTS {
            return Err(ReplayBatchError::TooManySegments);
        }
        let mut remaining = compressed_byte_budget;
        for segment in segments {
            remaining = remaining
                .checked_sub(segment.bytes.len())
                .ok_or(ReplayBatchError::ByteBudget)?;
        }
        let mut candidate = *self;
        let mut commits = Vec::with_capacity(segments.len());
        for (index, segment) in segments.iter().enumerate() {
            commits.push(
                candidate
                    .verify(segment.entry, segment.blob, segment.bytes)
                    .map_err(|error| ReplayBatchError::Segment { index, error })?,
            );
        }
        *self = candidate;
        Ok(commits)
    }

    fn apply_inner(
        &mut self,
        entry: &OpenedJournalEntry,
        blob: &OpenedBlobObject,
        bytes: &[u8],
        retain_frames: bool,
    ) -> Result<ReplayedSegment, CaptureError> {
        let commit = SegmentCommit::from_entry(&entry.entry)?;
        if commit.blob_id != blob.id {
            return Err(CaptureError::Mismatch("entry commits a different blob"));
        }
        if blob.blob.media_type != CAPTURE_SEGMENT_MEDIA_TYPE {
            return Err(CaptureError::Mismatch("blob is not a capture segment"));
        }
        blob.blob.verify_bytes(bytes)?;
        if commit.first_seq != self.next_seq {
            return Err(CaptureError::Discontinuous {
                expected: self.next_seq,
                found: commit.first_seq,
            });
        }
        if commit.prev_state != self.state {
            return Err(CaptureError::Mismatch(
                "segment starts from a different state",
            ));
        }
        let DecodedSegmentBody { frames, state } = decompress_body(bytes, &commit, retain_frames)?;
        if state != commit.state {
            return Err(CaptureError::Mismatch("replayed state differs from commit"));
        }
        self.next_seq = commit
            .first_seq
            .checked_add(u64::from(commit.frame_count))
            .ok_or(CaptureError::SeqOverflow)?;
        self.state = state;
        Ok(ReplayedSegment { commit, frames })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use id_core::graph::journal::{JournalCheckpointPolicy, JournalGenesis, JournalScope};

    const MAC_KEY: [u8; 32] = [7; 32];

    fn graph() -> LogicalGraphId {
        LogicalGraphId::new([9; 32])
    }

    fn writer() -> SigningKey {
        SigningKey::from_bytes(&[41; 32])
    }

    fn writer_set() -> WriterSetSpec {
        WriterSetSpec {
            epoch: 0,
            writers: std::iter::once(writer().verifying_key().to_bytes()).collect(),
        }
    }

    fn genesis() -> id_core::graph::journal::OpenedJournalGenesis {
        JournalGenesis {
            scope: JournalScope::Session {
                session_id: "capture-limit".to_owned(),
            },
            mode: JournalMode::StrictChain,
            app_module_hash: raw_content_id(b"capture-limit"),
            initial_writer_set: writer_set(),
            checkpoint_policy: JournalCheckpointPolicy {
                max_entries: 8,
                quorum_m: 1,
                witness_keys: std::iter::once(writer().verifying_key().to_bytes()).collect(),
            },
        }
        .sign(graph(), "ctx", "writer", &writer())
        .unwrap()
    }

    fn zlib_header_with_fcheck(cmf: u8, flg: u8) -> [u8; 2] {
        let flags = flg & 0xe0;
        let header = (u16::from(cmf) << 8) | u16::from(flags);
        let fcheck = ((31 - header % 31) % 31) as u8;
        [cmf, flags | fcheck]
    }

    #[test]
    fn zlib_decoder_rejects_invalid_rfc1950_framing() {
        let first_seq = 7;
        let frames = vec![b"capture frame".to_vec()];
        let valid = compress_body(first_seq, 1, &frames).unwrap();
        let commit = SegmentCommit {
            first_seq,
            frame_count: 1,
            blob_id: EnvelopeId::from_content_id(ContentId::new(
                HashProfile::RawBlake3_256,
                [0; 32],
            )),
            prev_state: [0; 32],
            state: [0; 32],
        };
        assert_eq!(
            decompress_body(&valid, &commit, true).unwrap().frames,
            frames
        );

        let mut bad_fcheck = valid.clone();
        bad_fcheck[1] ^= 1;
        assert_ne!(u16::from_be_bytes([bad_fcheck[0], bad_fcheck[1]]) % 31, 0);

        let bad_cinfo_cmf = (valid[0] & 0x0f) | 0x80;
        let bad_cinfo_header = zlib_header_with_fcheck(bad_cinfo_cmf, valid[1]);
        assert_eq!(u16::from_be_bytes(bad_cinfo_header) % 31, 0);
        assert!(bad_cinfo_header[0] >> 4 > 7);
        let mut bad_cinfo = valid.clone();
        bad_cinfo[..2].copy_from_slice(&bad_cinfo_header);

        let fdict_header = zlib_header_with_fcheck(valid[0], valid[1] | 0x20);
        assert_ne!(fdict_header[1] & 0x20, 0);
        assert_eq!(u16::from_be_bytes(fdict_header) % 31, 0);
        let mut fdict = Vec::with_capacity(valid.len() + 4);
        fdict.extend_from_slice(&fdict_header);
        fdict.extend_from_slice(&0x1234_5678_u32.to_be_bytes());
        fdict.extend_from_slice(&valid[2..]);

        let mut bad_adler = valid.clone();
        *bad_adler
            .last_mut()
            .expect("zlib stream has an Adler-32 trailer") ^= 1;

        for (name, bytes) in [
            ("bad FCHECK", bad_fcheck),
            ("CINFO above seven with valid FCHECK", bad_cinfo),
            ("FDICT with a big-endian DICTID", fdict),
            ("Adler-32 mismatch", bad_adler),
        ] {
            assert!(
                matches!(
                    decompress_body(&bytes, &commit, true),
                    Err(CaptureError::Mismatch(_))
                ),
                "decoder accepted invalid zlib framing: {name}"
            );
        }
    }

    #[test]
    fn replay_body_length_counts_header_and_each_frame_prefix_at_the_real_limit() {
        // Oracle: the body is a 12-byte header plus a 4-byte prefix and payload
        // for every frame. 4095 max frames plus this final payload is exactly
        // 256 MiB; one more payload byte crosses the replay limit.
        let full_frames = std::iter::repeat_n(MAX_FRAME_BYTES, 4095);
        let exact = full_frames.clone().chain(std::iter::once(49_140));
        assert_eq!(
            uncompressed_body_bytes(exact).unwrap(),
            MAX_SEGMENT_BODY_BYTES
        );

        let over = std::iter::repeat_n(MAX_FRAME_BYTES, 4095).chain(std::iter::once(49_141));
        assert_eq!(
            uncompressed_body_bytes(over).unwrap(),
            MAX_SEGMENT_BODY_BYTES + 1
        );
        let all_full = std::iter::repeat_n(MAX_FRAME_BYTES, 4096);
        assert!(uncompressed_body_bytes(all_full).unwrap() > MAX_SEGMENT_BODY_BYTES);
    }

    #[test]
    fn over_limit_seal_refuses_before_commit_and_keeps_frames_for_boundary_retry() {
        let dir = tempfile::tempdir().unwrap();
        let genesis = genesis();
        let mut journal = SegmentSealer::new(
            graph(),
            genesis.id,
            JournalMode::StrictChain,
            writer_set(),
            writer(),
        );
        let frames = vec![b"first".to_vec(), b"second".to_vec()];
        let body_bytes = uncompressed_body_bytes(frames.iter().map(Vec::len)).unwrap();
        let mut ring = CaptureRing::create(
            dir.path().join("ring"),
            MAC_KEY,
            CaptureConfig::DEFAULT,
            1,
            genesis_state(&genesis.id),
        )
        .unwrap();
        for (index, frame) in frames.iter().enumerate() {
            assert_eq!(
                ring.append(frame, index as u64 + 1).unwrap(),
                index as u64 + 1
            );
        }

        let refused = ring.seal_with_body_limit(&mut journal, body_bytes - 1);
        assert!(
            matches!(refused, Err(CaptureError::SegmentTooLarge)),
            "one byte over the configured body limit must refuse before sealing"
        );
        assert_eq!(ring.pending(), frames.as_slice());
        assert_eq!(ring.next_seq(), 3);
        assert_eq!(journal.next_entry_seq(), 1);
        assert_eq!(journal.head(), genesis.id);

        let sealed = ring.seal_with_body_limit(&mut journal, body_bytes).unwrap();
        let mut replay = ReplayCursor::new(&genesis.id);
        let verified = replay
            .apply(&sealed.entry, &sealed.blob, &sealed.bytes)
            .unwrap();
        assert_eq!(verified.frames, frames);
        assert_eq!(replay.next_seq(), 3);
    }

    mod capture_bridge_proptests {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            #[test]
            fn segment_commit_last_seq_never_panics_and_matches_exact_range(
                first_seq in any::<u64>(),
                frame_count in any::<u32>(),
            ) {
                let commit = SegmentCommit {
                    first_seq,
                    frame_count,
                    blob_id: EnvelopeId::from_content_id(ContentId::new(
                        HashProfile::RawBlake3_256,
                        [0u8; 32],
                    )),
                    prev_state: [0u8; 32],
                    state: [0u8; 32],
                };
                let last = commit.last_seq();
                if frame_count == 0 {
                    prop_assert_eq!(last, first_seq);
                } else if let Some(exact) = first_seq.checked_add(u64::from(frame_count) - 1) {
                    prop_assert_eq!(last, exact);
                } else {
                    prop_assert_eq!(last, u64::MAX);
                }
            }

            #[test]
            fn record_len_and_parse_record_handle_arbitrary_untrusted_bytes_without_panicking(
                raw in proptest::collection::vec(any::<u8>(), 0..256),
                key in proptest::array::uniform32(any::<u8>()),
                prev_mac in proptest::array::uniform32(any::<u8>()),
                seq in any::<u64>(),
            ) {
                let _ = record_len(&raw);
                let _ = parse_record(&raw, &key, &prev_mac, seq);
            }

            #[test]
            fn advance_state_is_deterministic_and_sensitive_to_seq_and_payload(
                anchor in proptest::array::uniform32(any::<u8>()),
                seq in 0u64..(u64::MAX - 1),
                frame in proptest::collection::vec(any::<u8>(), 1..128),
            ) {
                let s1 = advance_state(&anchor, seq, &frame);
                let s2 = advance_state(&anchor, seq, &frame);
                prop_assert_eq!(s1, s2);

                let s_next_seq = advance_state(&anchor, seq + 1, &frame);
                prop_assert_ne!(s1, s_next_seq);

                let mut flipped = frame;
                flipped[0] ^= 0xff;
                let s_flipped = advance_state(&anchor, seq, &flipped);
                prop_assert_ne!(s1, s_flipped);
            }
        }
    }
}
