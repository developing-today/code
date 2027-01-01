#![no_std]
//! Zero-dependency `#![no_std]` + `alloc` postcard-v1 wire codec for the
//! `WireProfile::Thin` microcontroller profile (`S3.16`, `#27689`, `#28004`).
//!
//! This crate is the single canonical compiled implementation of the thin
//! `FrameV1` envelope, TLV metadata (`0x0020..=0x0023`), [`ThinMessage`]
//! discriminants (`0..=6`), varint helpers, identifier hygiene checks, and
//! pinned golden hex vectors shared by `id-sync`, `id-hw-shell`, and
//! `id-firmware`.
//!
//! Because it uses only `core` and `alloc` with zero external dependencies,
//! firmware and hardware shells compile the exact same codec as `id-sync`
//! without pulling `std`, `tokio`, `iroh`, or `reqwest`.

extern crate alloc;

use alloc::borrow::ToOwned;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use core::str;

/// Schema major version carried in `FrameV1::major` (v1).
pub const SCHEMA_MAJOR: u16 = 1;

/// Hard maximum encoded `FrameV1` size for the `thin` profile (1 KiB).
pub const THIN_MAX_FRAME_BYTES: usize = 1024;

/// Maximum RGB565 payload bytes per single `DisplayStrip` frame so the
/// complete encoded `FrameV1` stays within [`THIN_MAX_FRAME_BYTES`].
pub const THIN_MAX_DISPLAY_STRIP_BYTES: usize = 768;

/// Documented multi-frame ESP32 display-strip RAM budget (9.6 KiB, e.g. 240x20 RGB565).
pub const ESP32_MAX_FRAME_RAM_STRIP_BYTES: usize = 9_600;

/// Maximum length of a thin resume token in bytes.
pub const THIN_MAX_RESUME_TOKEN_BYTES: usize = 64;

/// Maximum participants carried in a thin snapshot/delta presence list.
pub const THIN_MAX_PRESENCE_ITEMS: usize = 32;

/// Maximum byte length of a room identifier inside `InterestScope` / `ThinMessage`.
pub const THIN_MAX_ROOM_ID_BYTES: usize = 128;

/// Maximum byte length of a single thin string label (participant, `form_id`, `action_id`).
pub const THIN_MAX_LABEL_BYTES: usize = 48;

/// Maximum extension TLV entries permitted on a `Thin` frame.
pub const THIN_MAX_EXTENSIONS: usize = 6;

/// Maximum aggregate TLV value bytes permitted on a `Thin` frame.
pub const THIN_MAX_TLV_BYTES: usize = 256;

/// `FrameV1` TLV key carrying the 1-byte `WireProfile` discriminant.
pub const EXT_WIRE_PROFILE: u16 = 0x0020;

/// `FrameV1` TLV key carrying the 1-byte `QosTier` discriminant (`S3.21`).
pub const EXT_QOS_TIER: u16 = 0x0021;

/// `FrameV1` TLV key carrying the 1-byte `SyncState` discriminant (`S3.22`).
pub const EXT_SYNC_STATE: u16 = 0x0022;

/// `FrameV1` TLV key carrying a canonical postcard-encoded `InterestScope` (`S3.20`).
pub const EXT_INTEREST_SCOPE: u16 = 0x0023;

/// `FrameKind::Direct` wire discriminant in `FrameV1`.
pub const FRAME_KIND_DIRECT: u16 = 2;

/// `WireProfile::Thin` wire discriminant stored in [`EXT_WIRE_PROFILE`].
pub const WIRE_PROFILE_THIN: u8 = 0;

/// Pinned cross-crate golden hex vector for `ThinMessage::SubscribeRoom`.
pub const THIN_VEC_SUBSCRIBE: &str = "01000200111111111111111111111111111111111111111111111111111111111111111100010180d095ffbc3104200100210100220100230700056c6f6262790b00056c6f6262790102aabb";

/// Pinned cross-crate golden hex vector for `ThinMessage::ConfirmAct`.
pub const THIN_VEC_CONFIRM: &str = "010002001111111111111111111111111111111111111111111111111111111111111111000102e8d795ffbc3104200100210100220102230700056c6f6262791205056c6f6262790704646f6f72046f70656e";

/// Pinned cross-crate golden hex vector for `ThinMessage::JournalHead`.
pub const THIN_VEC_HEAD: &str = "010002002222222222222222222222222222222222222222222222222222222222222222000103d0df95ffbc3104200100210101220100230700056c6f6262790a04056c6f626279022a00";

/// Pinned cross-crate golden hex vector for `ThinMessage::DisplayStrip`.
pub const THIN_VEC_STRIP: &str = "010002002222222222222222222222222222222222222222222222222222222222222222000104b8e795ffbc3104200100210102220101230700056c6f6262792e06056c6f62627909001000080220f800f800f800f800f800f800f800f800f800f800f800f800f800f800f800f800";

/// `QosTier` wire byte values permitted on `WireProfile::Thin` (`S3.21`).
///
/// `BulkBackfill` (`3`) is forbidden on `Thin` and rejected by [`Self::from_wire`].
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum ThinQos {
    /// 0: authoritative inputs, control, confirm/act.
    ControlCritical = 0,
    /// 1: reliable state deltas / journal head.
    StateReliable = 1,
    /// 2: best-effort presence / display strip.
    PresenceBestEffort = 2,
}

impl ThinQos {
    /// Wire byte representation.
    #[must_use]
    pub const fn wire(self) -> u8 {
        self as u8
    }

    /// Decode from wire byte (`BulkBackfill = 3` is forbidden on `Thin`).
    #[must_use]
    pub const fn from_wire(v: u8) -> Option<Self> {
        Some(match v {
            0 => Self::ControlCritical,
            1 => Self::StateReliable,
            2 => Self::PresenceBestEffort,
            _ => return None,
        })
    }
}

/// `SyncState` wire byte values (`S3.22`).
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum ThinSyncState {
    /// 0: live authoritative state.
    Live = 0,
    /// 1: stale cached state.
    Stale = 1,
    /// 2: offline-authored state (`*` badge).
    OfflineAuthored = 2,
}

impl ThinSyncState {
    /// Wire byte representation.
    #[must_use]
    pub const fn wire(self) -> u8 {
        self as u8
    }

    /// Decode from wire byte.
    #[must_use]
    pub const fn from_wire(v: u8) -> Option<Self> {
        Some(match v {
            0 => Self::Live,
            1 => Self::Stale,
            2 => Self::OfflineAuthored,
            _ => return None,
        })
    }
}

/// Wire payloads for `WireProfile::Thin`. Variant declaration order is the
/// exact postcard-v1 enum discriminant (`0..=6`).
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum ThinMessage {
    /// 0: subscribe to one room (with optional opaque resume token).
    SubscribeRoom {
        /// Target room identifier.
        room_id: String,
        /// Optional opaque resume token returned by an earlier snapshot.
        resume_token: Option<Vec<u8>>,
    },
    /// 1: unsubscribe from the currently subscribed room.
    UnsubscribeRoom {
        /// Room identifier to leave.
        room_id: String,
    },
    /// 2: compact snapshot sent on join with presence and resume token.
    SnapshotJoin {
        /// Subscribed room identifier.
        room_id: String,
        /// Room epoch (resets sequence numbering when incremented).
        epoch: u64,
        /// Durable journal head at snapshot time.
        head_seq: u64,
        /// Active participant names (server-filtered).
        presence: Vec<String>,
        /// Opaque resume token for subsequent wake.
        resume_token: Vec<u8>,
    },
    /// 3: server-filtered presence delta.
    PresenceDelta {
        /// Subscribed room identifier.
        room_id: String,
        /// Room epoch.
        epoch: u64,
        /// Monotonic delta sequence.
        seq: u64,
        /// Joined participants.
        joined: Vec<String>,
        /// Departed participants.
        left: Vec<String>,
        /// [`ThinSyncState`] wire byte (`0=Live`, `1=Stale`, `2=OfflineAuthored`).
        sync_state: u8,
    },
    /// 4: compressed journal-head update.
    JournalHead {
        /// Subscribed room identifier.
        room_id: String,
        /// Room epoch.
        epoch: u64,
        /// Latest durable journal sequence.
        head_seq: u64,
        /// [`ThinSyncState`] wire byte.
        sync_state: u8,
    },
    /// 5: deliberate confirm/act input with correlation sequence.
    ConfirmAct {
        /// Subscribed room identifier.
        room_id: String,
        /// Monotonic client correlation sequence.
        correlation_seq: u64,
        /// Form identifier being answered.
        form_id: String,
        /// Selected action identifier.
        action_id: String,
    },
    /// 6: bounded RGB565 display strip chunk (`<= 768` B per frame).
    DisplayStrip {
        /// Subscribed room identifier.
        room_id: String,
        /// Logical display frame identifier.
        frame_id: u32,
        /// Zero-based strip index (`< strip_count`).
        strip_index: u16,
        /// Total strip count for `frame_id` (`>= 1`).
        strip_count: u16,
        /// Vertical pixel offset of this strip.
        y_offset: u16,
        /// Strip width in pixels.
        width: u16,
        /// Strip height in pixels.
        height: u16,
        /// Raw RGB565 big-endian pixel bytes (`width * height * 2`, `<= 768` B).
        rgb565_bytes: Vec<u8>,
    },
}

impl ThinMessage {
    /// Room identifier carried by this message.
    #[must_use]
    pub fn room_id(&self) -> &str {
        match self {
            Self::SubscribeRoom { room_id, .. }
            | Self::UnsubscribeRoom { room_id }
            | Self::SnapshotJoin { room_id, .. }
            | Self::PresenceDelta { room_id, .. }
            | Self::JournalHead { room_id, .. }
            | Self::ConfirmAct { room_id, .. }
            | Self::DisplayStrip { room_id, .. } => room_id,
        }
    }

    /// Validate MCU-class payload bounds before encoding or after decoding.
    pub fn validate(&self) -> Result<(), ThinWireError> {
        validate_message(self)
    }
}

/// Decoded `Thin` frame envelope, metadata, and payload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThinFrame {
    /// Sender endpoint public key bytes.
    pub sender: [u8; 32],
    /// Optional recipient endpoint public key bytes.
    pub recipient: Option<[u8; 32]>,
    /// Stream identifier.
    pub stream_id: u64,
    /// Per-stream sequence number.
    pub sequence: u64,
    /// Timestamp in Unix milliseconds.
    pub timestamp_ms: u64,
    /// `QoS` tier metadata.
    pub qos: ThinQos,
    /// Sync-state metadata.
    pub sync_state: ThinSyncState,
    /// Decoded thin message.
    pub message: ThinMessage,
}

/// Errors returned by the `#![no_std]` thin wire codec.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThinWireError {
    /// Encoded or raw input exceeded the `1024`-byte frame cap (or `768`-byte strip cap).
    Oversized(usize),
    /// Input ended before the frame completed.
    Truncated,
    /// Trailing bytes remained after decode.
    Trailing(usize),
    /// Varint or frame was not canonically encoded.
    NonCanonical,
    /// Presence list exceeded [`THIN_MAX_PRESENCE_ITEMS`].
    PresenceFull,
    /// Invalid field, header, TLV, or constraint violation.
    Invalid(&'static str),
}

impl fmt::Display for ThinWireError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Oversized(len) => write!(f, "thin payload/frame of {len} bytes exceeds limit"),
            Self::Truncated => f.write_str("thin frame is truncated"),
            Self::Trailing(len) => write!(f, "{len} trailing bytes after thin payload"),
            Self::NonCanonical => f.write_str("thin frame is not canonically encoded"),
            Self::PresenceFull => f.write_str("presence list exceeds limit"),
            Self::Invalid(msg) => write!(f, "invalid thin message: {msg}"),
        }
    }
}

impl core::error::Error for ThinWireError {}

/// Returns true if `ch` is an ASCII/Unicode control, soft-hyphen, `BiDi`
/// override/isolate, zero-width joiner/space, word joiner, or BOM character
/// forbidden in wire identifiers.
#[must_use]
pub fn is_forbidden_id_char(ch: char) -> bool {
    ch.is_control()
        || matches!(
            ch,
            '\u{00ad}'
                | '\u{061c}'
                | '\u{200b}'
                | '\u{200c}'
                | '\u{200d}'
                | '\u{200e}'
                | '\u{200f}'
                | '\u{202a}'..='\u{202e}'
                | '\u{2060}'
                | '\u{2066}'..='\u{2069}'
                | '\u{feff}'
        )
}

/// Validate a room identifier for bounded length and safe characters.
pub fn validate_room_id(room_id: &str) -> Result<(), ThinWireError> {
    if room_id.is_empty() || room_id.len() > THIN_MAX_ROOM_ID_BYTES {
        return Err(ThinWireError::Invalid("room_id length out of bounds"));
    }
    if room_id
        .chars()
        .any(|ch| is_forbidden_id_char(ch) || ch.is_whitespace())
    {
        return Err(ThinWireError::Invalid("room_id has invalid characters"));
    }
    Ok(())
}

/// Validate a thin label (participant, `form_id`, `action_id`).
pub fn validate_label(label: &str) -> Result<(), ThinWireError> {
    if label.is_empty() || label.len() > THIN_MAX_LABEL_BYTES {
        return Err(ThinWireError::Invalid("label length out of bounds"));
    }
    if label.trim().is_empty() {
        return Err(ThinWireError::Invalid("label must not be whitespace-only"));
    }
    if label.chars().any(is_forbidden_id_char) {
        return Err(ThinWireError::Invalid("label has invalid chars"));
    }
    Ok(())
}

/// Validate MCU-class bounds on a [`ThinMessage`].
pub fn validate_message(msg: &ThinMessage) -> Result<(), ThinWireError> {
    validate_room_id(msg.room_id())?;
    match msg {
        ThinMessage::SubscribeRoom { resume_token, .. } => {
            if let Some(tok) = resume_token
                && tok.len() > THIN_MAX_RESUME_TOKEN_BYTES
            {
                return Err(ThinWireError::Invalid("resume_token too long"));
            }
        }
        ThinMessage::UnsubscribeRoom { .. } => {}
        ThinMessage::SnapshotJoin {
            presence,
            resume_token,
            ..
        } => {
            if presence.len() > THIN_MAX_PRESENCE_ITEMS {
                return Err(ThinWireError::PresenceFull);
            }
            for name in presence {
                validate_label(name)?;
            }
            if resume_token.len() > THIN_MAX_RESUME_TOKEN_BYTES {
                return Err(ThinWireError::Invalid("resume_token too long"));
            }
        }
        ThinMessage::PresenceDelta {
            joined,
            left,
            sync_state,
            ..
        } => {
            if ThinSyncState::from_wire(*sync_state).is_none() {
                return Err(ThinWireError::Invalid("unknown sync_state"));
            }
            if joined.len().saturating_add(left.len()) > THIN_MAX_PRESENCE_ITEMS {
                return Err(ThinWireError::PresenceFull);
            }
            for name in joined.iter().chain(left.iter()) {
                validate_label(name)?;
            }
        }
        ThinMessage::JournalHead { sync_state, .. } => {
            if ThinSyncState::from_wire(*sync_state).is_none() {
                return Err(ThinWireError::Invalid("unknown sync_state"));
            }
        }
        ThinMessage::ConfirmAct {
            form_id, action_id, ..
        } => {
            validate_label(form_id)?;
            validate_label(action_id)?;
        }
        ThinMessage::DisplayStrip {
            strip_index,
            strip_count,
            width,
            height,
            rgb565_bytes,
            ..
        } => {
            if *strip_count == 0 || *strip_index >= *strip_count {
                return Err(ThinWireError::Invalid("invalid strip index/count"));
            }
            if *width == 0 || *height == 0 || rgb565_bytes.is_empty() {
                return Err(ThinWireError::Invalid("display strip must be non-empty"));
            }
            if rgb565_bytes.len() > THIN_MAX_DISPLAY_STRIP_BYTES {
                return Err(ThinWireError::Oversized(rgb565_bytes.len()));
            }
            let expected = usize::from(*width)
                .saturating_mul(usize::from(*height))
                .saturating_mul(2);
            if expected != rgb565_bytes.len() {
                return Err(ThinWireError::Invalid("RGB565 length != width*height*2"));
            }
        }
    }
    Ok(())
}

/// Append a canonical postcard-v1 unsigned LEB128 varint to `out`.
pub fn push_varint(mut v: u64, out: &mut Vec<u8>) {
    while v >= 0x80 {
        out.push(u8::try_from(v & 0x7f).unwrap_or(0) | 0x80);
        v >>= 7;
    }
    out.push(u8::try_from(v).unwrap_or(0));
}

/// Append a length-prefixed byte slice in postcard-v1 format to `out`.
pub fn push_bytes(bytes: &[u8], out: &mut Vec<u8>) {
    push_varint(u64::try_from(bytes.len()).unwrap_or(u64::MAX), out);
    out.extend_from_slice(bytes);
}

/// Append a length-prefixed UTF-8 string in postcard-v1 format to `out`.
pub fn push_str(s: &str, out: &mut Vec<u8>) {
    push_bytes(s.as_bytes(), out);
}

/// Append a length-prefixed sequence of UTF-8 strings in postcard-v1 format to `out`.
pub fn push_str_vec(items: &[String], out: &mut Vec<u8>) {
    push_varint(u64::try_from(items.len()).unwrap_or(u64::MAX), out);
    for item in items {
        push_str(item, out);
    }
}

/// Encode a [`ThinMessage`] payload in canonical postcard-v1 wire bytes.
pub fn encode_thin_message(msg: &ThinMessage, out: &mut Vec<u8>) {
    match msg {
        ThinMessage::SubscribeRoom {
            room_id,
            resume_token,
        } => {
            push_varint(0, out);
            push_str(room_id, out);
            match resume_token {
                None => out.push(0),
                Some(tok) => {
                    out.push(1);
                    push_bytes(tok, out);
                }
            }
        }
        ThinMessage::UnsubscribeRoom { room_id } => {
            push_varint(1, out);
            push_str(room_id, out);
        }
        ThinMessage::SnapshotJoin {
            room_id,
            epoch,
            head_seq,
            presence,
            resume_token,
        } => {
            push_varint(2, out);
            push_str(room_id, out);
            push_varint(*epoch, out);
            push_varint(*head_seq, out);
            push_str_vec(presence, out);
            push_bytes(resume_token, out);
        }
        ThinMessage::PresenceDelta {
            room_id,
            epoch,
            seq,
            joined,
            left,
            sync_state,
        } => {
            push_varint(3, out);
            push_str(room_id, out);
            push_varint(*epoch, out);
            push_varint(*seq, out);
            push_str_vec(joined, out);
            push_str_vec(left, out);
            out.push(*sync_state);
        }
        ThinMessage::JournalHead {
            room_id,
            epoch,
            head_seq,
            sync_state,
        } => {
            push_varint(4, out);
            push_str(room_id, out);
            push_varint(*epoch, out);
            push_varint(*head_seq, out);
            out.push(*sync_state);
        }
        ThinMessage::ConfirmAct {
            room_id,
            correlation_seq,
            form_id,
            action_id,
        } => {
            push_varint(5, out);
            push_str(room_id, out);
            push_varint(*correlation_seq, out);
            push_str(form_id, out);
            push_str(action_id, out);
        }
        ThinMessage::DisplayStrip {
            room_id,
            frame_id,
            strip_index,
            strip_count,
            y_offset,
            width,
            height,
            rgb565_bytes,
        } => {
            push_varint(6, out);
            push_str(room_id, out);
            push_varint(u64::from(*frame_id), out);
            push_varint(u64::from(*strip_index), out);
            push_varint(u64::from(*strip_count), out);
            push_varint(u64::from(*y_offset), out);
            push_varint(u64::from(*width), out);
            push_varint(u64::from(*height), out);
            push_bytes(rgb565_bytes, out);
        }
    }
}

/// Encode a [`ThinMessage`] and header fields into canonical postcard-v1
/// `FrameV1` bytes (`<= 1024` B) without cloning `msg`.
pub fn encode_thin_frame_ref(
    sender: [u8; 32],
    recipient: Option<[u8; 32]>,
    stream_id: u64,
    sequence: u64,
    timestamp_ms: u64,
    qos: ThinQos,
    sync_state: ThinSyncState,
    msg: &ThinMessage,
) -> Result<Vec<u8>, ThinWireError> {
    validate_message(msg)?;
    let mut payload = Vec::with_capacity(64);
    encode_thin_message(msg, &mut payload);

    let mut interest = Vec::with_capacity(msg.room_id().len() + 4);
    push_varint(0, &mut interest); // InterestScope::SingleRoom
    push_str(msg.room_id(), &mut interest);

    let mut out = Vec::with_capacity(payload.len() + 96);
    push_varint(u64::from(SCHEMA_MAJOR), &mut out);
    push_varint(0, &mut out); // minor = 0
    push_varint(u64::from(FRAME_KIND_DIRECT), &mut out);
    out.push(0); // flags = 0
    out.extend_from_slice(&sender);
    match recipient {
        None => out.push(0),
        Some(r) => {
            out.push(1);
            out.extend_from_slice(&r);
        }
    }
    push_varint(stream_id, &mut out);
    push_varint(sequence, &mut out);
    push_varint(timestamp_ms, &mut out);

    // 4 canonical extensions matching id_sync::profile_negotiation::FrameMetadata
    push_varint(4, &mut out);
    push_varint(u64::from(EXT_WIRE_PROFILE), &mut out);
    push_bytes(&[WIRE_PROFILE_THIN], &mut out);
    push_varint(u64::from(EXT_QOS_TIER), &mut out);
    push_bytes(&[qos.wire()], &mut out);
    push_varint(u64::from(EXT_SYNC_STATE), &mut out);
    push_bytes(&[sync_state.wire()], &mut out);
    push_varint(u64::from(EXT_INTEREST_SCOPE), &mut out);
    push_bytes(&interest, &mut out);

    push_bytes(&payload, &mut out);
    if out.len() > THIN_MAX_FRAME_BYTES {
        return Err(ThinWireError::Oversized(out.len()));
    }
    Ok(out)
}

/// Encode a [`ThinFrame`] in canonical postcard-v1 `FrameV1` bytes (`<= 1024` B).
pub fn encode_thin_frame(frame: &ThinFrame) -> Result<Vec<u8>, ThinWireError> {
    encode_thin_frame_ref(
        frame.sender,
        frame.recipient,
        frame.stream_id,
        frame.sequence,
        frame.timestamp_ms,
        frame.qos,
        frame.sync_state,
        &frame.message,
    )
}

/// Bounds-checked canonical postcard-v1 reader cursor.
#[derive(Clone, Copy, Debug)]
pub struct Cursor<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    /// Create a cursor positioned at the start of `buf`.
    #[must_use]
    pub const fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    /// Number of unread bytes remaining in `buf`.
    #[must_use]
    pub const fn remaining(&self) -> usize {
        self.buf.len().saturating_sub(self.pos)
    }

    /// Consume one byte.
    pub fn take_u8(&mut self) -> Result<u8, ThinWireError> {
        let Some(&b) = self.buf.get(self.pos) else {
            return Err(ThinWireError::Truncated);
        };
        self.pos += 1;
        Ok(b)
    }

    /// Consume exactly `len` bytes.
    pub fn take_exact(&mut self, len: usize) -> Result<&'a [u8], ThinWireError> {
        let end = self.pos.checked_add(len).ok_or(ThinWireError::Truncated)?;
        let Some(slice) = self.buf.get(self.pos..end) else {
            return Err(ThinWireError::Truncated);
        };
        self.pos = end;
        Ok(slice)
    }

    /// Consume a canonical unsigned LEB128 varint bounded to `max_bits`.
    pub fn take_varint(&mut self, max_bits: u32) -> Result<u64, ThinWireError> {
        let mut val = 0_u64;
        let mut shift = 0_u32;
        loop {
            let b = self.take_u8()?;
            let low = u64::from(b & 0x7f);
            if shift == 0 && b == 0 {
                return Ok(0);
            }
            if shift > 0 && b == 0 {
                return Err(ThinWireError::NonCanonical);
            }
            if shift >= max_bits {
                return Err(ThinWireError::Invalid("varint overflow"));
            }
            if max_bits == 64 && shift == 63 && b > 0x01 {
                return Err(ThinWireError::Invalid("varint overflow"));
            }
            let part = low
                .checked_shl(shift)
                .ok_or(ThinWireError::Invalid("varint shift"))?;
            val |= part;
            if max_bits < 64 && val >= (1_u64 << max_bits) {
                return Err(ThinWireError::Invalid("varint exceeds field width"));
            }
            if (b & 0x80) == 0 {
                return Ok(val);
            }
            shift += 7;
        }
    }

    /// Consume a length-prefixed byte slice capped at `max_len`.
    pub fn take_bytes(&mut self, max_len: usize) -> Result<&'a [u8], ThinWireError> {
        let len_u64 = self.take_varint(64)?;
        let len = usize::try_from(len_u64).map_err(|_| ThinWireError::Oversized(usize::MAX))?;
        if len > max_len {
            return Err(ThinWireError::Oversized(len));
        }
        self.take_exact(len)
    }

    /// Consume a length-prefixed UTF-8 string capped at `max_len` bytes.
    pub fn take_string(&mut self, max_len: usize) -> Result<String, ThinWireError> {
        let raw = self.take_bytes(max_len)?;
        let s = str::from_utf8(raw).map_err(|_| ThinWireError::Invalid("invalid utf-8"))?;
        Ok(s.to_owned())
    }

    /// Consume a length-prefixed sequence of UTF-8 strings capped at `max_items`
    /// items and `max_len` bytes per item.
    pub fn take_string_vec(
        &mut self,
        max_items: usize,
        max_len: usize,
    ) -> Result<Vec<String>, ThinWireError> {
        let count_u64 = self.take_varint(64)?;
        let count =
            usize::try_from(count_u64).map_err(|_| ThinWireError::Invalid("vec too large"))?;
        if count > max_items {
            return Err(ThinWireError::PresenceFull);
        }
        let mut out = Vec::with_capacity(count);
        for _ in 0..count {
            out.push(self.take_string(max_len)?);
        }
        Ok(out)
    }
}

/// Decode and validate a canonical postcard-v1 [`ThinMessage`] payload.
pub fn decode_thin_message(bytes: &[u8]) -> Result<ThinMessage, ThinWireError> {
    let mut c = Cursor::new(bytes);
    let tag = c.take_varint(32)?;
    let msg = match tag {
        0 => {
            let room_id = c.take_string(THIN_MAX_ROOM_ID_BYTES)?;
            let resume_token = match c.take_u8()? {
                0 => None,
                1 => Some(c.take_bytes(THIN_MAX_RESUME_TOKEN_BYTES)?.to_vec()),
                _ => return Err(ThinWireError::Invalid("bad Option tag")),
            };
            ThinMessage::SubscribeRoom {
                room_id,
                resume_token,
            }
        }
        1 => ThinMessage::UnsubscribeRoom {
            room_id: c.take_string(THIN_MAX_ROOM_ID_BYTES)?,
        },
        2 => ThinMessage::SnapshotJoin {
            room_id: c.take_string(THIN_MAX_ROOM_ID_BYTES)?,
            epoch: c.take_varint(64)?,
            head_seq: c.take_varint(64)?,
            presence: c.take_string_vec(THIN_MAX_PRESENCE_ITEMS, THIN_MAX_LABEL_BYTES)?,
            resume_token: c.take_bytes(THIN_MAX_RESUME_TOKEN_BYTES)?.to_vec(),
        },
        3 => ThinMessage::PresenceDelta {
            room_id: c.take_string(THIN_MAX_ROOM_ID_BYTES)?,
            epoch: c.take_varint(64)?,
            seq: c.take_varint(64)?,
            joined: c.take_string_vec(THIN_MAX_PRESENCE_ITEMS, THIN_MAX_LABEL_BYTES)?,
            left: c.take_string_vec(THIN_MAX_PRESENCE_ITEMS, THIN_MAX_LABEL_BYTES)?,
            sync_state: c.take_u8()?,
        },
        4 => ThinMessage::JournalHead {
            room_id: c.take_string(THIN_MAX_ROOM_ID_BYTES)?,
            epoch: c.take_varint(64)?,
            head_seq: c.take_varint(64)?,
            sync_state: c.take_u8()?,
        },
        5 => ThinMessage::ConfirmAct {
            room_id: c.take_string(THIN_MAX_ROOM_ID_BYTES)?,
            correlation_seq: c.take_varint(64)?,
            form_id: c.take_string(THIN_MAX_LABEL_BYTES)?,
            action_id: c.take_string(THIN_MAX_LABEL_BYTES)?,
        },
        6 => ThinMessage::DisplayStrip {
            room_id: c.take_string(THIN_MAX_ROOM_ID_BYTES)?,
            frame_id: u32::try_from(c.take_varint(32)?)
                .map_err(|_| ThinWireError::Invalid("frame_id overflow"))?,
            strip_index: u16::try_from(c.take_varint(16)?)
                .map_err(|_| ThinWireError::Invalid("strip_index overflow"))?,
            strip_count: u16::try_from(c.take_varint(16)?)
                .map_err(|_| ThinWireError::Invalid("strip_count overflow"))?,
            y_offset: u16::try_from(c.take_varint(16)?)
                .map_err(|_| ThinWireError::Invalid("y_offset overflow"))?,
            width: u16::try_from(c.take_varint(16)?)
                .map_err(|_| ThinWireError::Invalid("width overflow"))?,
            height: u16::try_from(c.take_varint(16)?)
                .map_err(|_| ThinWireError::Invalid("height overflow"))?,
            rgb565_bytes: c.take_bytes(THIN_MAX_DISPLAY_STRIP_BYTES)?.to_vec(),
        },
        _ => return Err(ThinWireError::Invalid("unknown ThinMessage variant")),
    };
    if c.remaining() != 0 {
        return Err(ThinWireError::Trailing(c.remaining()));
    }
    validate_message(&msg)?;
    Ok(msg)
}

/// Decode a [`ThinFrame`], rejecting `> 1024` bytes BEFORE parsing or allocating.
pub fn decode_thin_frame(bytes: &[u8]) -> Result<ThinFrame, ThinWireError> {
    if bytes.len() > THIN_MAX_FRAME_BYTES {
        return Err(ThinWireError::Oversized(bytes.len()));
    }
    let mut c = Cursor::new(bytes);
    let major = c.take_varint(16)?;
    if major != u64::from(SCHEMA_MAJOR) {
        return Err(ThinWireError::Invalid("unsupported schema major"));
    }
    let minor = c.take_varint(16)?;
    if minor != 0 {
        return Err(ThinWireError::Invalid("unsupported schema minor"));
    }
    let kind = c.take_varint(16)?;
    if kind != u64::from(FRAME_KIND_DIRECT) {
        return Err(ThinWireError::Invalid("thin frame must be Direct (2)"));
    }
    let flags = c.take_u8()?;
    if flags != 0 {
        return Err(ThinWireError::Invalid("thin frame must have flags == 0"));
    }
    let mut sender = [0_u8; 32];
    sender.copy_from_slice(c.take_exact(32)?);
    let rec_tag = c.take_u8()?;
    let recipient = match rec_tag {
        0 => None,
        1 => {
            let mut r = [0_u8; 32];
            r.copy_from_slice(c.take_exact(32)?);
            Some(r)
        }
        _ => return Err(ThinWireError::Invalid("bad recipient Option tag")),
    };
    let stream_id = c.take_varint(64)?;
    let sequence = c.take_varint(64)?;
    let timestamp_ms = c.take_varint(64)?;

    let ext_count_u64 = c.take_varint(64)?;
    let ext_count =
        usize::try_from(ext_count_u64).map_err(|_| ThinWireError::Invalid("ext overflow"))?;
    if ext_count > THIN_MAX_EXTENSIONS {
        return Err(ThinWireError::Invalid(
            "too many extensions for Thin profile",
        ));
    }
    let mut profile = None;
    let mut qos = None;
    let mut sync_state = None;
    let mut interest_room = None;
    let mut total_tlv_bytes = 0_usize;
    let mut prev_key: Option<u16> = None;
    for _ in 0..ext_count {
        let key =
            u16::try_from(c.take_varint(16)?).map_err(|_| ThinWireError::Invalid("ext key"))?;
        if key == 0 {
            return Err(ThinWireError::Invalid("reserved extension 0x0000"));
        }
        if prev_key.is_some_and(|prev| key <= prev) {
            return Err(ThinWireError::Invalid(
                "extensions must be sorted and unique",
            ));
        }
        prev_key = Some(key);
        let val = c.take_bytes(THIN_MAX_TLV_BYTES)?;
        total_tlv_bytes = total_tlv_bytes.saturating_add(val.len());
        if total_tlv_bytes > THIN_MAX_TLV_BYTES {
            return Err(ThinWireError::Invalid("total Thin TLV bytes exceed 256"));
        }
        match key {
            EXT_WIRE_PROFILE => {
                if profile.is_some() || val.len() != 1 || val[0] != WIRE_PROFILE_THIN {
                    return Err(ThinWireError::Invalid(
                        "invalid or duplicate WireProfile TLV",
                    ));
                }
                profile = Some(val[0]);
            }
            EXT_QOS_TIER => {
                if qos.is_some() || val.len() != 1 {
                    return Err(ThinWireError::Invalid("invalid or duplicate QosTier TLV"));
                }
                qos = Some(
                    ThinQos::from_wire(val[0]).ok_or(ThinWireError::Invalid("invalid QosTier"))?,
                );
            }
            EXT_SYNC_STATE => {
                if sync_state.is_some() || val.len() != 1 {
                    return Err(ThinWireError::Invalid("invalid or duplicate SyncState TLV"));
                }
                sync_state = Some(
                    ThinSyncState::from_wire(val[0])
                        .ok_or(ThinWireError::Invalid("invalid SyncState"))?,
                );
            }
            EXT_INTEREST_SCOPE => {
                if interest_room.is_some() {
                    return Err(ThinWireError::Invalid("duplicate InterestScope TLV"));
                }
                let mut ic = Cursor::new(val);
                let variant = ic.take_varint(32)?;
                if variant != 0 {
                    return Err(ThinWireError::Invalid("Thin requires SingleRoom interest"));
                }
                let room = ic.take_string(THIN_MAX_ROOM_ID_BYTES)?;
                if ic.remaining() != 0 {
                    return Err(ThinWireError::Trailing(ic.remaining()));
                }
                validate_room_id(&room)?;
                interest_room = Some(room);
            }
            _ => {
                return Err(ThinWireError::Invalid(
                    "unexpected extension TLV on Thin frame",
                ));
            }
        }
    }
    if profile.is_none() {
        return Err(ThinWireError::Invalid("missing WireProfile TLV"));
    }
    let qos = qos.ok_or(ThinWireError::Invalid("missing QosTier TLV"))?;
    let sync_state = sync_state.ok_or(ThinWireError::Invalid("missing SyncState TLV"))?;
    let interest_room = interest_room.ok_or(ThinWireError::Invalid("missing InterestScope TLV"))?;

    let payload = c.take_bytes(THIN_MAX_FRAME_BYTES)?;
    if c.remaining() != 0 {
        return Err(ThinWireError::Trailing(c.remaining()));
    }
    let message = decode_thin_message(payload)?;
    if message.room_id() != interest_room {
        return Err(ThinWireError::Invalid(
            "InterestScope room mismatches payload room",
        ));
    }
    match &message {
        ThinMessage::PresenceDelta {
            sync_state: msg_sync,
            ..
        }
        | ThinMessage::JournalHead {
            sync_state: msg_sync,
            ..
        } if ThinSyncState::from_wire(*msg_sync) != Some(sync_state) => {
            return Err(ThinWireError::Invalid("sync_state mismatch"));
        }
        _ => {}
    }

    let frame = ThinFrame {
        sender,
        recipient,
        stream_id,
        sequence,
        timestamp_ms,
        qos,
        sync_state,
        message,
    };
    if encode_thin_frame(&frame)? != bytes {
        return Err(ThinWireError::NonCanonical);
    }
    Ok(frame)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use alloc::format;
    use alloc::vec;
    use core::fmt::Write as _;
    use proptest::prelude::*;

    fn room_strategy() -> impl Strategy<Value = String> {
        "[a-z]{1,16}".prop_map(str::to_owned)
    }

    fn label_strategy() -> impl Strategy<Value = String> {
        "[a-z]{1,12}".prop_map(str::to_owned)
    }

    fn message_strategy() -> impl Strategy<Value = ThinMessage> {
        let room = room_strategy();
        let label = label_strategy();
        prop_oneof![
            (room.clone(), prop::option::of(prop::collection::vec(any::<u8>(), 0..=16)))
                .prop_map(|(room_id, resume_token)| ThinMessage::SubscribeRoom { room_id, resume_token }),
            room.clone().prop_map(|room_id| ThinMessage::UnsubscribeRoom { room_id }),
            (
                room.clone(),
                any::<u64>(),
                any::<u64>(),
                prop::collection::vec(label.clone(), 0..=4),
                prop::collection::vec(any::<u8>(), 0..=16),
            )
                .prop_map(|(room_id, epoch, head_seq, presence, resume_token)| ThinMessage::SnapshotJoin {
                    room_id, epoch, head_seq, presence, resume_token,
                }),
            (
                room.clone(),
                any::<u64>(),
                any::<u64>(),
                prop::collection::vec(label.clone(), 0..=4),
                prop::collection::vec(label.clone(), 0..=4),
                0_u8..=2,
            )
                .prop_map(|(room_id, epoch, seq, joined, left, sync_state)| ThinMessage::PresenceDelta {
                    room_id, epoch, seq, joined, left, sync_state,
                }),
            (room.clone(), any::<u64>(), any::<u64>(), 0_u8..=2)
                .prop_map(|(room_id, epoch, head_seq, sync_state)| ThinMessage::JournalHead {
                    room_id, epoch, head_seq, sync_state,
                }),
            (room.clone(), any::<u64>(), label.clone(), label)
                .prop_map(|(room_id, correlation_seq, form_id, action_id)| ThinMessage::ConfirmAct {
                    room_id, correlation_seq, form_id, action_id,
                }),
            (
                room,
                any::<u32>(),
                0_u16..=31,
                1_u16..=8,
                1_u16..=8,
            )
                .prop_flat_map(|(room_id, frame_id, y_offset, width, height)| {
                    let len = usize::from(width) * usize::from(height) * 2;
                    prop::collection::vec(any::<u8>(), len..=len).prop_map(move |rgb565_bytes| {
                        ThinMessage::DisplayStrip {
                            room_id: room_id.clone(), frame_id, strip_index: 0, strip_count: 1,
                            y_offset, width, height, rgb565_bytes,
                        }
                    })
                }),
        ]
    }

    fn frame_strategy() -> impl Strategy<Value = ThinFrame> {
        (
            any::<[u8; 32]>(),
            prop::option::of(any::<[u8; 32]>()),
            any::<u64>(),
            any::<u64>(),
            any::<u64>(),
            0_u8..=2,
            message_strategy(),
        )
            .prop_map(|(sender, recipient, stream_id, sequence, timestamp_ms, qos, message)| {
                let sync_state = match &message {
                    ThinMessage::PresenceDelta { sync_state, .. }
                    | ThinMessage::JournalHead { sync_state, .. } => {
                        ThinSyncState::from_wire(*sync_state).unwrap_or(ThinSyncState::Live)
                    }
                    _ => ThinSyncState::Live,
                };
                ThinFrame {
                    sender, recipient, stream_id, sequence, timestamp_ms,
                    qos: ThinQos::from_wire(qos).unwrap_or(ThinQos::ControlCritical),
                    sync_state, message,
                }
            })
    }

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().fold(String::new(), |mut out, b| {
            let _ = write!(out, "{b:02x}");
            out
        })
    }

    /// Oracle: arbitrary byte slices either decode or return an error; panic is failure.
    proptest! {
        #[test]
        fn oracle_untrusted_bytes_never_panic(bytes in prop::collection::vec(any::<u8>(), 0..=1100)) {
            let _ = decode_thin_frame(&bytes);
            let _ = decode_thin_message(&bytes);
        }
    }

    /// Oracle: generated valid model values are preserved by encode then decode.
    proptest! {
        #[test]
        fn oracle_generated_messages_roundtrip(message in message_strategy()) {
            let mut bytes = Vec::new();
            encode_thin_message(&message, &mut bytes);
            prop_assert_eq!(decode_thin_message(&bytes), Ok(message));
        }

        #[test]
        fn oracle_generated_frames_roundtrip(frame in frame_strategy()) {
            let bytes = encode_thin_frame(&frame).map_err(|err| TestCaseError::fail(format!("valid generated frame should encode: {err:?}")))?;
            prop_assert_eq!(decode_thin_frame(&bytes), Ok(frame));
        }
    }

    /// Oracle: a valid canonical encoding consumes all bytes, so any non-empty suffix is rejected.
    proptest! {
        #[test]
        fn oracle_trailing_bytes_are_rejected(message in message_strategy(), suffix in prop::collection::vec(any::<u8>(), 1..=16)) {
            let mut message_bytes = Vec::new();
            encode_thin_message(&message, &mut message_bytes);
            message_bytes.extend_from_slice(&suffix);
            prop_assert!(decode_thin_message(&message_bytes).is_err(), "message trailing suffix was accepted: {suffix:?}");

            let frame = ThinFrame {
                sender: [0x31; 32], recipient: None, stream_id: 1, sequence: 1,
                timestamp_ms: 1, qos: ThinQos::StateReliable,
                sync_state: ThinSyncState::Live, message,
            };
            let mut frame_bytes = encode_thin_frame(&frame)
                .map_err(|err| TestCaseError::fail(format!("generated valid frame should encode: {err:?}")))?;
            frame_bytes.extend_from_slice(&suffix);
            prop_assert!(decode_thin_frame(&frame_bytes).is_err(), "frame trailing suffix was accepted: {suffix:?}");
        }
    }

    /// Oracle: canonical varints decode to their input; extending their final byte with a zero group is non-canonical.
    proptest! {
        #[test]
        fn oracle_varint_canonicality_matches_encoded_value(value in 0_u64..=(u64::MAX >> 7)) {
            let mut canonical = Vec::new();
            push_varint(value, &mut canonical);
            let mut cursor = Cursor::new(&canonical);
            prop_assert_eq!(cursor.take_varint(64), Ok(value), "canonical encoding failed: {canonical:?}");
            prop_assert_eq!(cursor.remaining(), 0, "canonical encoding left bytes: {canonical:?}");

            let mut overlong = canonical.clone();
            let final_index = overlong.len() - 1;
            overlong[final_index] |= 0x80;
            overlong.push(0);
            prop_assert_eq!(Cursor::new(&overlong).take_varint(64), Err(ThinWireError::NonCanonical), "overlong encoding accepted: {overlong:?}");
        }
    }

    /// Oracle: length prefixes describe the whole room-id body; short prefixes trail and long prefixes truncate.
    proptest! {
        #[test]
        fn oracle_room_length_prefix_must_match_body(room_id in room_strategy(), declare_longer in any::<bool>()) {
            let actual = room_id.as_bytes();
            let declared = if declare_longer { actual.len() + 1 } else { actual.len().saturating_sub(1) };
            let mut bytes = vec![1_u8];
            push_varint(u64::try_from(declared).unwrap_or(u64::MAX), &mut bytes);
            bytes.extend_from_slice(actual);
            let decoded = decode_thin_message(&bytes);
            if declare_longer {
                prop_assert_eq!(decoded, Err(ThinWireError::Truncated), "long length prefix accepted for body {actual:?}");
            } else {
                prop_assert_eq!(decoded, Err(ThinWireError::Trailing(1)), "short length prefix did not reject remaining body byte: {actual:?}");
            }
        }
    }

    /// Oracle: all four pinned cross-crate golden hex vectors match byte-for-byte
    /// on encode and decode under `#![no_std]` + `alloc`.
    #[test]
    fn oracle_golden_vectors_roundtrip_byte_for_byte() {
        let cases = [
            (
                "THIN_VEC_SUBSCRIBE",
                THIN_VEC_SUBSCRIBE,
                ThinFrame {
                    sender: [0x11; 32],
                    recipient: None,
                    stream_id: 1,
                    sequence: 1,
                    timestamp_ms: 1_700_000_000_000,
                    qos: ThinQos::ControlCritical,
                    sync_state: ThinSyncState::Live,
                    message: ThinMessage::SubscribeRoom {
                        room_id: "lobby".to_owned(),
                        resume_token: Some(vec![0xAA, 0xBB]),
                    },
                },
            ),
            (
                "THIN_VEC_CONFIRM",
                THIN_VEC_CONFIRM,
                ThinFrame {
                    sender: [0x11; 32],
                    recipient: None,
                    stream_id: 1,
                    sequence: 2,
                    timestamp_ms: 1_700_000_001_000,
                    qos: ThinQos::ControlCritical,
                    sync_state: ThinSyncState::OfflineAuthored,
                    message: ThinMessage::ConfirmAct {
                        room_id: "lobby".to_owned(),
                        correlation_seq: 7,
                        form_id: "door".to_owned(),
                        action_id: "open".to_owned(),
                    },
                },
            ),
            (
                "THIN_VEC_HEAD",
                THIN_VEC_HEAD,
                ThinFrame {
                    sender: [0x22; 32],
                    recipient: None,
                    stream_id: 1,
                    sequence: 3,
                    timestamp_ms: 1_700_000_002_000,
                    qos: ThinQos::StateReliable,
                    sync_state: ThinSyncState::Live,
                    message: ThinMessage::JournalHead {
                        room_id: "lobby".to_owned(),
                        epoch: 2,
                        head_seq: 42,
                        sync_state: ThinSyncState::Live.wire(),
                    },
                },
            ),
            (
                "THIN_VEC_STRIP",
                THIN_VEC_STRIP,
                ThinFrame {
                    sender: [0x22; 32],
                    recipient: None,
                    stream_id: 1,
                    sequence: 4,
                    timestamp_ms: 1_700_000_003_000,
                    qos: ThinQos::PresenceBestEffort,
                    sync_state: ThinSyncState::Stale,
                    message: ThinMessage::DisplayStrip {
                        room_id: "lobby".to_owned(),
                        frame_id: 9,
                        strip_index: 0,
                        strip_count: 16,
                        y_offset: 0,
                        width: 8,
                        height: 2,
                        rgb565_bytes: [0xF8, 0x00].repeat(16),
                    },
                },
            ),
        ];

        for (name, expected_hex, frame) in cases {
            let encoded = encode_thin_frame(&frame).unwrap();
            assert!(encoded.len() <= THIN_MAX_FRAME_BYTES, "{name} exceeded cap");
            assert_eq!(hex(&encoded), expected_hex, "{name} encode mismatch");
            let decoded = decode_thin_frame(&encoded).unwrap();
            assert_eq!(decoded, frame, "{name} decode mismatch");
        }
    }

    /// Oracle: every `ThinMessage` variant (`0..=6`) round-trips canonically
    /// with both `recipient = None` and `recipient = Some(_)`.
    #[test]
    fn oracle_all_thin_message_variants_roundtrip() {
        let messages = [
            ThinMessage::SubscribeRoom {
                room_id: "r1".to_owned(),
                resume_token: None,
            },
            ThinMessage::UnsubscribeRoom {
                room_id: "r1".to_owned(),
            },
            ThinMessage::SnapshotJoin {
                room_id: "r1".to_owned(),
                epoch: 5,
                head_seq: 120,
                presence: vec!["ada".to_owned(), "grace".to_owned()],
                resume_token: vec![1, 2, 3, 4],
            },
            ThinMessage::PresenceDelta {
                room_id: "r1".to_owned(),
                epoch: 5,
                seq: 121,
                joined: vec!["linus".to_owned()],
                left: vec!["ada".to_owned()],
                sync_state: ThinSyncState::Stale.wire(),
            },
            ThinMessage::JournalHead {
                room_id: "r1".to_owned(),
                epoch: 5,
                head_seq: 122,
                sync_state: ThinSyncState::OfflineAuthored.wire(),
            },
            ThinMessage::ConfirmAct {
                room_id: "r1".to_owned(),
                correlation_seq: 9,
                form_id: "confirm".to_owned(),
                action_id: "ok".to_owned(),
            },
            ThinMessage::DisplayStrip {
                room_id: "r1".to_owned(),
                frame_id: 3,
                strip_index: 1,
                strip_count: 2,
                y_offset: 8,
                width: 4,
                height: 4,
                rgb565_bytes: vec![0xAA; 32],
            },
        ];

        for (idx, message) in messages.into_iter().enumerate() {
            let sync_state = match &message {
                ThinMessage::PresenceDelta { sync_state, .. }
                | ThinMessage::JournalHead { sync_state, .. } => {
                    ThinSyncState::from_wire(*sync_state).unwrap()
                }
                _ => ThinSyncState::Live,
            };
            let recipient = if idx % 2 == 0 { None } else { Some([0x33; 32]) };
            let frame = ThinFrame {
                sender: [0x11; 32],
                recipient,
                stream_id: 7,
                sequence: u64::try_from(idx).unwrap() + 1,
                timestamp_ms: 1_700_000_010_000,
                qos: ThinQos::StateReliable,
                sync_state,
                message,
            };
            let bytes = encode_thin_frame(&frame).unwrap();
            assert_eq!(decode_thin_frame(&bytes).unwrap(), frame);
        }
    }

    /// Oracle: varint decoder rejects overflowed 10th byte, overlong spellings,
    /// and width overflows while accepting canonical `u64::MAX`.
    #[test]
    fn oracle_varint_rejects_overflow_and_non_canonical_encodings() {
        let mut max_bytes = [0xFF_u8; 10];
        max_bytes[9] = 0x01;
        let mut c = Cursor::new(&max_bytes);
        assert_eq!(c.take_varint(64), Ok(u64::MAX));
        assert_eq!(c.remaining(), 0);

        for bad in [0x02_u8, 0x7f, 0x80, 0x81] {
            let mut buf = [0xFF_u8; 10];
            buf[9] = bad;
            let mut cur = Cursor::new(&buf);
            assert_eq!(
                cur.take_varint(64),
                Err(ThinWireError::Invalid("varint overflow"))
            );
        }
        for overlong in [[0x80_u8, 0x00], [0x81_u8, 0x00]] {
            let mut cur = Cursor::new(&overlong);
            assert_eq!(cur.take_varint(64), Err(ThinWireError::NonCanonical));
        }
        assert_eq!(
            Cursor::new(&[0x80, 0x02]).take_varint(8),
            Err(ThinWireError::Invalid("varint exceeds field width"))
        );
        assert_eq!(
            Cursor::new(&[0x80, 0x80, 0x04]).take_varint(16),
            Err(ThinWireError::Invalid("varint exceeds field width"))
        );
        assert_eq!(
            Cursor::new(&[0x80, 0x80, 0x80, 0x80, 0x10]).take_varint(32),
            Err(ThinWireError::Invalid("varint exceeds field width"))
        );
    }

    /// Oracle: decoder rejects oversized (>1024 B), truncated, trailing,
    /// non-canonical, `BulkBackfill` `QoS`, unknown variant, mismatched `room/sync_state`,
    /// unsorted/duplicate/unknown TLVs, bad minor/flags, and forbidden ID chars.
    #[test]
    fn oracle_malformed_inputs_and_forbidden_chars_rejected() {
        assert_eq!(
            decode_thin_frame(&vec![0_u8; THIN_MAX_FRAME_BYTES + 1]),
            Err(ThinWireError::Oversized(THIN_MAX_FRAME_BYTES + 1))
        );
        assert_eq!(decode_thin_frame(&[]), Err(ThinWireError::Truncated));

        assert_eq!(ThinQos::from_wire(3), None);
        assert_eq!(ThinSyncState::from_wire(3), None);

        let valid = encode_thin_frame(&ThinFrame {
            sender: [0x11; 32],
            recipient: None,
            stream_id: 1,
            sequence: 1,
            timestamp_ms: 1_700_000_000_000,
            qos: ThinQos::ControlCritical,
            sync_state: ThinSyncState::Live,
            message: ThinMessage::UnsubscribeRoom {
                room_id: "lobby".to_owned(),
            },
        })
        .unwrap();

        assert_eq!(
            decode_thin_frame(&valid[..valid.len() - 1]),
            Err(ThinWireError::Truncated)
        );
        let mut trailing = valid.clone();
        trailing.push(0x00);
        assert_eq!(
            decode_thin_frame(&trailing),
            Err(ThinWireError::Trailing(1))
        );

        let mut non_canon = valid.clone();
        non_canon.splice(37..38, [0x81, 0x00]);
        assert_eq!(
            decode_thin_frame(&non_canon),
            Err(ThinWireError::NonCanonical)
        );

        let mut bad_minor = valid.clone();
        bad_minor[1] = 1;
        assert_eq!(
            decode_thin_frame(&bad_minor),
            Err(ThinWireError::Invalid("unsupported schema minor"))
        );

        let mut bad_flags = valid.clone();
        bad_flags[3] = 1;
        assert_eq!(
            decode_thin_frame(&bad_flags),
            Err(ThinWireError::Invalid("thin frame must have flags == 0"))
        );

        let mut room_mismatch = valid;
        let pos = room_mismatch
            .windows(5)
            .position(|w| w == b"lobby")
            .unwrap();
        room_mismatch[pos..pos + 5].copy_from_slice(b"other");
        assert_eq!(
            decode_thin_frame(&room_mismatch),
            Err(ThinWireError::Invalid(
                "InterestScope room mismatches payload room"
            ))
        );

        let mut bad_disc = encode_thin_frame(&ThinFrame {
            sender: [0x22; 32],
            recipient: None,
            stream_id: 1,
            sequence: 3,
            timestamp_ms: 1_700_000_002_000,
            qos: ThinQos::StateReliable,
            sync_state: ThinSyncState::Live,
            message: ThinMessage::JournalHead {
                room_id: "lobby".to_owned(),
                epoch: 2,
                head_seq: 42,
                sync_state: ThinSyncState::Live.wire(),
            },
        })
        .unwrap();
        bad_disc[65] = 0x07;
        assert_eq!(
            decode_thin_frame(&bad_disc),
            Err(ThinWireError::Invalid("unknown ThinMessage variant"))
        );

        let bad_sync = encode_thin_frame(&ThinFrame {
            sender: [0x22; 32],
            recipient: None,
            stream_id: 1,
            sequence: 1,
            timestamp_ms: 1,
            qos: ThinQos::StateReliable,
            sync_state: ThinSyncState::Live,
            message: ThinMessage::JournalHead {
                room_id: "lobby".to_owned(),
                epoch: 1,
                head_seq: 1,
                sync_state: ThinSyncState::Stale.wire(),
            },
        })
        .unwrap();
        assert_eq!(
            decode_thin_frame(&bad_sync),
            Err(ThinWireError::Invalid("sync_state mismatch"))
        );

        for ch in [
            '\x07', '\u{00ad}', '\u{061c}', '\u{200b}', '\u{200c}', '\u{200d}', '\u{200e}',
            '\u{200f}', '\u{202e}', '\u{2060}', '\u{2066}', '\u{2069}', '\u{feff}',
        ] {
            let bad = format!("a{ch}b");
            assert!(validate_room_id(&bad).is_err(), "room_id allowed {ch:?}");
            assert!(validate_label(&bad).is_err(), "label allowed {ch:?}");
        }

        for blank in [" ", "   ", "\u{00a0}", "\u{2003}"] {
            assert_eq!(
                validate_label(blank),
                Err(ThinWireError::Invalid("label must not be whitespace-only"))
            );
        }
        assert!(validate_label("Alice Smith").is_ok());
    }
}
