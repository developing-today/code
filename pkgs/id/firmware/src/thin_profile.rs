//! Pure-Rust `WireProfile::Thin` postcard-v1 wire codec and `TICK_FLOOR_MS`-aware
//! single-room client for ESP32 firmware (`S3.16`, `#27689`).
//!
//! Zero new Cargo dependencies: matches `id_sync::thin_codec` and `id-hw-shell`
//! byte-for-byte (verified via shared pinned golden hex vectors in unit tests)
//! while enforcing [`crate::target::TICK_FLOOR_MS`] (`1_000` ms minimum interval).
//!
//! Note: this module currently uses `std` (`String`, `Vec`, `BTreeSet`,
//! `std::error::Error`) pending future extraction of a shared `#![no_std]` /
//! `alloc` crate, and is a standalone codec/client helper not yet wired over an
//! embedded radio, serial, or live iroh transport.

use std::collections::BTreeSet;
use std::fmt;

use crate::target::TICK_FLOOR_MS;

/// Hard maximum encoded `FrameV1` size for the `thin` profile (1 KiB).
pub const THIN_MAX_FRAME_BYTES: usize = 1024;
/// Maximum RGB565 bytes per single `DisplayStrip` frame.
pub const THIN_MAX_DISPLAY_STRIP_BYTES: usize = 768;
/// Documented multi-frame ESP32 display-strip RAM budget (9.6 KiB).
pub const ESP32_MAX_FRAME_RAM_STRIP_BYTES: usize = 9_600;
/// Maximum resume token bytes.
pub const THIN_MAX_RESUME_TOKEN_BYTES: usize = 64;
/// Maximum participants retained in MCU presence state.
pub const THIN_MAX_PRESENCE_ITEMS: usize = 32;
/// Maximum room identifier length in bytes.
pub const THIN_MAX_ROOM_ID_BYTES: usize = 128;
/// Maximum label length in bytes.
pub const THIN_MAX_LABEL_BYTES: usize = 48;

/// `FrameV1` TLV key for `WireProfile`.
pub const EXT_WIRE_PROFILE: u16 = 0x0020;
/// `FrameV1` TLV key for `QosTier`.
pub const EXT_QOS_TIER: u16 = 0x0021;
/// `FrameV1` TLV key for `SyncState`.
pub const EXT_SYNC_STATE: u16 = 0x0022;
/// `FrameV1` TLV key for `InterestScope`.
pub const EXT_INTEREST_SCOPE: u16 = 0x0023;

/// `QosTier` wire byte values (`S3.21`).
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThinQos {
    /// 0: authoritative inputs / confirm-act.
    ControlCritical = 0,
    /// 1: reliable deltas / journal head.
    StateReliable = 1,
    /// 2: best-effort presence / display strip.
    PresenceBestEffort = 2,
}

impl ThinQos {
    /// Decode from wire byte.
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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThinSyncState {
    /// 0: live authoritative state.
    Live = 0,
    /// 1: stale cached state.
    Stale = 1,
    /// 2: offline-authored state (`*` badge).
    OfflineAuthored = 2,
}

impl ThinSyncState {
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

/// Postcard-v1 wire payload matching `id_sync::thin_codec::ThinMessage`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ThinMessage {
    /// 0: subscribe to one room.
    SubscribeRoom {
        /// Target room identifier.
        room_id: String,
        /// Optional opaque resume token.
        resume_token: Option<Vec<u8>>,
    },
    /// 1: unsubscribe from subscribed room.
    UnsubscribeRoom {
        /// Target room identifier.
        room_id: String,
    },
    /// 2: compact snapshot on join.
    SnapshotJoin {
        /// Room identifier.
        room_id: String,
        /// Epoch number.
        epoch: u64,
        /// Durable journal head.
        head_seq: u64,
        /// Active participants.
        presence: Vec<String>,
        /// Opaque resume token.
        resume_token: Vec<u8>,
    },
    /// 3: server-filtered presence delta.
    PresenceDelta {
        /// Room identifier.
        room_id: String,
        /// Epoch number.
        epoch: u64,
        /// Monotonic delta sequence.
        seq: u64,
        /// Joined participants.
        joined: Vec<String>,
        /// Departed participants.
        left: Vec<String>,
        /// `ThinSyncState` wire byte.
        sync_state: u8,
    },
    /// 4: journal head update.
    JournalHead {
        /// Room identifier.
        room_id: String,
        /// Epoch number.
        epoch: u64,
        /// Latest journal head sequence.
        head_seq: u64,
        /// `ThinSyncState` wire byte.
        sync_state: u8,
    },
    /// 5: confirm/act input.
    ConfirmAct {
        /// Room identifier.
        room_id: String,
        /// Correlation sequence.
        correlation_seq: u64,
        /// Form identifier.
        form_id: String,
        /// Action identifier.
        action_id: String,
    },
    /// 6: bounded RGB565 display strip chunk.
    DisplayStrip {
        /// Room identifier.
        room_id: String,
        /// Logical frame identifier.
        frame_id: u32,
        /// Zero-based strip index.
        strip_index: u16,
        /// Total strip count.
        strip_count: u16,
        /// Vertical offset in pixels.
        y_offset: u16,
        /// Strip width in pixels.
        width: u16,
        /// Strip height in pixels.
        height: u16,
        /// Raw RGB565 bytes (`width * height * 2`, `<= 768`).
        rgb565_bytes: Vec<u8>,
    },
}

impl ThinMessage {
    /// Room identifier inside this message.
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
}

/// Decoded `Thin` frame envelope + metadata + payload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThinFrame {
    /// Sender endpoint key bytes.
    pub sender: [u8; 32],
    /// Optional recipient endpoint key bytes.
    pub recipient: Option<[u8; 32]>,
    /// Stream identifier.
    pub stream_id: u64,
    /// Per-stream sequence.
    pub sequence: u64,
    /// Timestamp in Unix milliseconds.
    pub timestamp_ms: u64,
    /// QoS tier metadata.
    pub qos: ThinQos,
    /// Sync-state metadata.
    pub sync_state: ThinSyncState,
    /// Message payload.
    pub message: ThinMessage,
}

/// Errors returned by firmware `thin` wire operations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ThinError {
    /// Input or encoded frame exceeded `1024` B (or strip exceeded `768` B).
    Oversized(usize),
    /// Input truncated.
    Truncated,
    /// Trailing bytes remained after decode.
    Trailing(usize),
    /// Non-canonical varint or encoding.
    NonCanonical,
    /// Invalid field or header.
    Invalid(&'static str),
    /// Already subscribed to one room.
    AlreadySubscribed,
    /// Frame targeted wrong room.
    WrongRoom,
    /// Epoch/head regressed.
    SequenceRegression,
    /// Cumulative display strips exceeded `ESP32_MAX_FRAME_RAM_STRIP_BYTES`.
    DisplayBudgetExceeded,
    /// Not currently subscribed to a room.
    NotSubscribed,
    /// Presence set reached `THIN_MAX_PRESENCE_ITEMS`.
    PresenceFull,
    /// Outbound tick attempted faster than [`TICK_FLOOR_MS`] (1 Hz floor).
    TickFloorViolation,
}

impl fmt::Display for ThinError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for ThinError {}

fn is_forbidden_id_char(ch: char) -> bool {
    ch.is_control()
        || matches!(
            ch,
            '\u{061c}'
                | '\u{200b}'
                | '\u{200e}'
                | '\u{200f}'
                | '\u{202a}'..='\u{202e}'
                | '\u{2066}'..='\u{2069}'
                | '\u{feff}'
        )
}

fn validate_room_id(room_id: &str) -> Result<(), ThinError> {
    if room_id.is_empty() || room_id.len() > THIN_MAX_ROOM_ID_BYTES {
        return Err(ThinError::Invalid("room_id length out of bounds"));
    }
    if room_id
        .chars()
        .any(|ch| is_forbidden_id_char(ch) || ch.is_whitespace())
    {
        return Err(ThinError::Invalid("room_id has invalid characters"));
    }
    Ok(())
}

fn validate_label(label: &str) -> Result<(), ThinError> {
    if label.is_empty() || label.len() > THIN_MAX_LABEL_BYTES {
        return Err(ThinError::Invalid("label length out of bounds"));
    }
    if label.chars().any(is_forbidden_id_char) {
        return Err(ThinError::Invalid("label has invalid chars"));
    }
    Ok(())
}

fn validate_message(msg: &ThinMessage) -> Result<(), ThinError> {
    validate_room_id(msg.room_id())?;
    match msg {
        ThinMessage::SubscribeRoom { resume_token, .. } => {
            if let Some(tok) = resume_token
                && tok.len() > THIN_MAX_RESUME_TOKEN_BYTES
            {
                return Err(ThinError::Invalid("resume_token too long"));
            }
        }
        ThinMessage::UnsubscribeRoom { .. } => {}
        ThinMessage::SnapshotJoin {
            presence,
            resume_token,
            ..
        } => {
            if presence.len() > THIN_MAX_PRESENCE_ITEMS {
                return Err(ThinError::PresenceFull);
            }
            for name in presence {
                validate_label(name)?;
            }
            if resume_token.len() > THIN_MAX_RESUME_TOKEN_BYTES {
                return Err(ThinError::Invalid("resume_token too long"));
            }
        }
        ThinMessage::PresenceDelta {
            joined,
            left,
            sync_state,
            ..
        } => {
            if ThinSyncState::from_wire(*sync_state).is_none() {
                return Err(ThinError::Invalid("unknown sync_state"));
            }
            if joined.len() + left.len() > THIN_MAX_PRESENCE_ITEMS {
                return Err(ThinError::PresenceFull);
            }
            for name in joined.iter().chain(left.iter()) {
                validate_label(name)?;
            }
        }
        ThinMessage::JournalHead { sync_state, .. } => {
            if ThinSyncState::from_wire(*sync_state).is_none() {
                return Err(ThinError::Invalid("unknown sync_state"));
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
                return Err(ThinError::Invalid("invalid strip index/count"));
            }
            if *width == 0 || *height == 0 || rgb565_bytes.is_empty() {
                return Err(ThinError::Invalid("display strip must be non-empty"));
            }
            if rgb565_bytes.len() > THIN_MAX_DISPLAY_STRIP_BYTES {
                return Err(ThinError::Oversized(rgb565_bytes.len()));
            }
            let expected = usize::from(*width)
                .saturating_mul(usize::from(*height))
                .saturating_mul(2);
            if expected != rgb565_bytes.len() {
                return Err(ThinError::Invalid("RGB565 length != width*height*2"));
            }
        }
    }
    Ok(())
}

fn push_varint(mut v: u64, out: &mut Vec<u8>) {
    while v >= 0x80 {
        out.push(((v & 0x7f) as u8) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

fn push_bytes(bytes: &[u8], out: &mut Vec<u8>) {
    push_varint(bytes.len() as u64, out);
    out.extend_from_slice(bytes);
}

fn push_str(s: &str, out: &mut Vec<u8>) {
    push_bytes(s.as_bytes(), out);
}

fn push_str_vec(items: &[String], out: &mut Vec<u8>) {
    push_varint(items.len() as u64, out);
    for item in items {
        push_str(item, out);
    }
}

fn encode_thin_message(msg: &ThinMessage, out: &mut Vec<u8>) {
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

/// Encode a `ThinFrame` into canonical postcard-v1 `FrameV1` bytes (`<= 1024` B).
pub fn encode_thin_frame(frame: &ThinFrame) -> Result<Vec<u8>, ThinError> {
    validate_message(&frame.message)?;
    let mut payload = Vec::with_capacity(64);
    encode_thin_message(&frame.message, &mut payload);

    let mut interest = Vec::with_capacity(frame.message.room_id().len() + 4);
    push_varint(0, &mut interest);
    push_str(frame.message.room_id(), &mut interest);

    let mut out = Vec::with_capacity(payload.len() + 96);
    push_varint(1, &mut out);
    push_varint(0, &mut out);
    push_varint(2, &mut out);
    out.push(0);
    out.extend_from_slice(&frame.sender);
    match frame.recipient {
        None => out.push(0),
        Some(r) => {
            out.push(1);
            out.extend_from_slice(&r);
        }
    }
    push_varint(frame.stream_id, &mut out);
    push_varint(frame.sequence, &mut out);
    push_varint(frame.timestamp_ms, &mut out);

    push_varint(4, &mut out);
    push_varint(u64::from(EXT_WIRE_PROFILE), &mut out);
    push_bytes(&[0], &mut out);
    push_varint(u64::from(EXT_QOS_TIER), &mut out);
    push_bytes(&[frame.qos as u8], &mut out);
    push_varint(u64::from(EXT_SYNC_STATE), &mut out);
    push_bytes(&[frame.sync_state as u8], &mut out);
    push_varint(u64::from(EXT_INTEREST_SCOPE), &mut out);
    push_bytes(&interest, &mut out);

    push_bytes(&payload, &mut out);
    if out.len() > THIN_MAX_FRAME_BYTES {
        return Err(ThinError::Oversized(out.len()));
    }
    Ok(out)
}

struct Cursor<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    const fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    const fn remaining(&self) -> usize {
        self.buf.len().saturating_sub(self.pos)
    }

    fn take_u8(&mut self) -> Result<u8, ThinError> {
        let Some(&b) = self.buf.get(self.pos) else {
            return Err(ThinError::Truncated);
        };
        self.pos += 1;
        Ok(b)
    }

    fn take_exact(&mut self, len: usize) -> Result<&'a [u8], ThinError> {
        let end = self.pos.checked_add(len).ok_or(ThinError::Truncated)?;
        let Some(slice) = self.buf.get(self.pos..end) else {
            return Err(ThinError::Truncated);
        };
        self.pos = end;
        Ok(slice)
    }

    fn take_varint(&mut self, max_bits: u32) -> Result<u64, ThinError> {
        let mut val = 0_u64;
        let mut shift = 0_u32;
        loop {
            let b = self.take_u8()?;
            let low = u64::from(b & 0x7f);
            if shift == 0 && b == 0 {
                return Ok(0);
            }
            if shift > 0 && b == 0 {
                return Err(ThinError::NonCanonical);
            }
            if shift >= max_bits {
                return Err(ThinError::Invalid("varint overflow"));
            }
            if max_bits == 64 && shift == 63 && b > 0x01 {
                return Err(ThinError::Invalid("varint overflow"));
            }
            let part = low.checked_shl(shift).ok_or(ThinError::Invalid("varint shift"))?;
            val |= part;
            if max_bits < 64 && val >= (1_u64 << max_bits) {
                return Err(ThinError::Invalid("varint exceeds field width"));
            }
            if (b & 0x80) == 0 {
                return Ok(val);
            }
            shift += 7;
        }
    }

    fn take_bytes(&mut self, max_len: usize) -> Result<&'a [u8], ThinError> {
        let len_u64 = self.take_varint(64)?;
        let len = usize::try_from(len_u64).map_err(|_| ThinError::Oversized(usize::MAX))?;
        if len > max_len {
            return Err(ThinError::Oversized(len));
        }
        self.take_exact(len)
    }

    fn take_string(&mut self, max_len: usize) -> Result<String, ThinError> {
        let raw = self.take_bytes(max_len)?;
        let s = std::str::from_utf8(raw).map_err(|_| ThinError::Invalid("invalid utf-8"))?;
        Ok(s.to_owned())
    }

    fn take_string_vec(&mut self, max_items: usize, max_len: usize) -> Result<Vec<String>, ThinError> {
        let count_u64 = self.take_varint(64)?;
        let count = usize::try_from(count_u64).map_err(|_| ThinError::Invalid("vec too large"))?;
        if count > max_items {
            return Err(ThinError::PresenceFull);
        }
        let mut out = Vec::with_capacity(count);
        for _ in 0..count {
            out.push(self.take_string(max_len)?);
        }
        Ok(out)
    }
}

fn decode_thin_message(bytes: &[u8]) -> Result<ThinMessage, ThinError> {
    let mut c = Cursor::new(bytes);
    let tag = c.take_varint(32)?;
    let msg = match tag {
        0 => {
            let room_id = c.take_string(THIN_MAX_ROOM_ID_BYTES)?;
            let resume_token = match c.take_u8()? {
                0 => None,
                1 => Some(c.take_bytes(THIN_MAX_RESUME_TOKEN_BYTES)?.to_vec()),
                _ => return Err(ThinError::Invalid("bad Option tag")),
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
                .map_err(|_| ThinError::Invalid("frame_id overflow"))?,
            strip_index: u16::try_from(c.take_varint(16)?)
                .map_err(|_| ThinError::Invalid("strip_index overflow"))?,
            strip_count: u16::try_from(c.take_varint(16)?)
                .map_err(|_| ThinError::Invalid("strip_count overflow"))?,
            y_offset: u16::try_from(c.take_varint(16)?)
                .map_err(|_| ThinError::Invalid("y_offset overflow"))?,
            width: u16::try_from(c.take_varint(16)?)
                .map_err(|_| ThinError::Invalid("width overflow"))?,
            height: u16::try_from(c.take_varint(16)?)
                .map_err(|_| ThinError::Invalid("height overflow"))?,
            rgb565_bytes: c.take_bytes(THIN_MAX_DISPLAY_STRIP_BYTES)?.to_vec(),
        },
        _ => return Err(ThinError::Invalid("unknown ThinMessage variant")),
    };
    if c.remaining() != 0 {
        return Err(ThinError::Trailing(c.remaining()));
    }
    validate_message(&msg)?;
    Ok(msg)
}

/// Decode a `ThinFrame`, rejecting `> 1024` bytes BEFORE parsing or allocating.
pub fn decode_thin_frame(bytes: &[u8]) -> Result<ThinFrame, ThinError> {
    if bytes.len() > THIN_MAX_FRAME_BYTES {
        return Err(ThinError::Oversized(bytes.len()));
    }
    let mut c = Cursor::new(bytes);
    if c.take_varint(16)? != 1 {
        return Err(ThinError::Invalid("unsupported schema major"));
    }
    if c.take_varint(16)? != 0 {
        return Err(ThinError::Invalid("unsupported schema minor"));
    }
    if c.take_varint(16)? != 2 {
        return Err(ThinError::Invalid("thin frame must be Direct (2)"));
    }
    if c.take_u8()? != 0 {
        return Err(ThinError::Invalid("thin frame must have flags == 0"));
    }
    let mut sender = [0_u8; 32];
    sender.copy_from_slice(c.take_exact(32)?);
    let recipient = match c.take_u8()? {
        0 => None,
        1 => {
            let mut r = [0_u8; 32];
            r.copy_from_slice(c.take_exact(32)?);
            Some(r)
        }
        _ => return Err(ThinError::Invalid("bad recipient Option tag")),
    };
    let stream_id = c.take_varint(64)?;
    let sequence = c.take_varint(64)?;
    let timestamp_ms = c.take_varint(64)?;

    let ext_count = usize::try_from(c.take_varint(64)?).map_err(|_| ThinError::Invalid("ext"))?;
    if ext_count > 6 {
        return Err(ThinError::Invalid("too many extensions for Thin profile"));
    }
    let mut profile = None;
    let mut qos = None;
    let mut sync_state = None;
    let mut interest_room = None;
    let mut total_tlv_bytes = 0_usize;
    let mut prev_key: Option<u16> = None;
    for _ in 0..ext_count {
        let key = u16::try_from(c.take_varint(16)?).map_err(|_| ThinError::Invalid("ext key"))?;
        if key == 0 {
            return Err(ThinError::Invalid("reserved extension 0x0000"));
        }
        if prev_key.is_some_and(|prev| key <= prev) {
            return Err(ThinError::Invalid("extensions must be sorted and unique"));
        }
        prev_key = Some(key);
        let val = c.take_bytes(256)?;
        total_tlv_bytes = total_tlv_bytes.saturating_add(val.len());
        if total_tlv_bytes > 256 {
            return Err(ThinError::Invalid("total Thin TLV bytes exceed 256"));
        }
        match key {
            EXT_WIRE_PROFILE => {
                if profile.is_some() || val.len() != 1 || val[0] != 0 {
                    return Err(ThinError::Invalid("invalid WireProfile TLV"));
                }
                profile = Some(val[0]);
            }
            EXT_QOS_TIER => {
                if qos.is_some() || val.len() != 1 {
                    return Err(ThinError::Invalid("invalid QosTier TLV"));
                }
                qos = Some(ThinQos::from_wire(val[0]).ok_or(ThinError::Invalid("bad QosTier"))?);
            }
            EXT_SYNC_STATE => {
                if sync_state.is_some() || val.len() != 1 {
                    return Err(ThinError::Invalid("invalid SyncState TLV"));
                }
                sync_state = Some(
                    ThinSyncState::from_wire(val[0]).ok_or(ThinError::Invalid("bad SyncState"))?,
                );
            }
            EXT_INTEREST_SCOPE => {
                if interest_room.is_some() {
                    return Err(ThinError::Invalid("duplicate InterestScope TLV"));
                }
                let mut ic = Cursor::new(val);
                if ic.take_varint(32)? != 0 {
                    return Err(ThinError::Invalid("Thin requires SingleRoom interest"));
                }
                let room = ic.take_string(THIN_MAX_ROOM_ID_BYTES)?;
                if ic.remaining() != 0 {
                    return Err(ThinError::Trailing(ic.remaining()));
                }
                validate_room_id(&room)?;
                interest_room = Some(room);
            }
            _ => return Err(ThinError::Invalid("unexpected extension TLV")),
        }
    }
    if profile.is_none() {
        return Err(ThinError::Invalid("missing WireProfile TLV"));
    }
    let qos = qos.ok_or(ThinError::Invalid("missing QosTier TLV"))?;
    let sync_state = sync_state.ok_or(ThinError::Invalid("missing SyncState TLV"))?;
    let interest_room = interest_room.ok_or(ThinError::Invalid("missing InterestScope TLV"))?;

    let payload = c.take_bytes(THIN_MAX_FRAME_BYTES)?;
    if c.remaining() != 0 {
        return Err(ThinError::Trailing(c.remaining()));
    }
    let message = decode_thin_message(payload)?;
    if message.room_id() != interest_room {
        return Err(ThinError::Invalid("InterestScope room mismatch"));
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
        return Err(ThinError::NonCanonical);
    }
    Ok(frame)
}

/// Firmware single-room MCU client enforcing [`TICK_FLOOR_MS`] on outbound ticks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ThinClient {
    subscribed_room: Option<String>,
    epoch: u64,
    head_seq: u64,
    presence: BTreeSet<String>,
    resume_token: Option<Vec<u8>>,
    next_correlation_seq: u64,
    active_frame_id: Option<u32>,
    active_frame_strip_bytes: usize,
    last_tick_ms: Option<u64>,
}

impl ThinClient {
    /// Create a fresh unsubscribed client.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Currently subscribed room, if any.
    #[must_use]
    pub fn subscribed_room(&self) -> Option<&str> {
        self.subscribed_room.as_deref()
    }

    /// Current epoch.
    #[must_use]
    pub const fn epoch(&self) -> u64 {
        self.epoch
    }

    /// Current journal head.
    #[must_use]
    pub const fn head_seq(&self) -> u64 {
        self.head_seq
    }

    /// Subscribe to a single room (refusing a second room while subscribed).
    pub fn subscribe(
        &mut self,
        sender: [u8; 32],
        room_id: &str,
        timestamp_ms: u64,
    ) -> Result<Vec<u8>, ThinError> {
        validate_room_id(room_id)?;
        if self.subscribed_room.is_some() {
            return Err(ThinError::AlreadySubscribed);
        }
        let frame = ThinFrame {
            sender,
            recipient: None,
            stream_id: 1,
            sequence: self.next_correlation_seq.saturating_add(1),
            timestamp_ms,
            qos: ThinQos::ControlCritical,
            sync_state: ThinSyncState::Live,
            message: ThinMessage::SubscribeRoom {
                room_id: room_id.to_owned(),
                resume_token: self.resume_token.clone(),
            },
        };
        let bytes = encode_thin_frame(&frame)?;
        self.subscribed_room = Some(room_id.to_owned());
        self.next_correlation_seq = self.next_correlation_seq.saturating_add(1);
        Ok(bytes)
    }

    /// Unsubscribe and clear local room state.
    pub fn unsubscribe(
        &mut self,
        sender: [u8; 32],
        room_id: &str,
        timestamp_ms: u64,
    ) -> Result<Vec<u8>, ThinError> {
        if self.subscribed_room.as_deref() != Some(room_id) {
            return Err(ThinError::WrongRoom);
        }
        let frame = ThinFrame {
            sender,
            recipient: None,
            stream_id: 1,
            sequence: self.next_correlation_seq.saturating_add(1),
            timestamp_ms,
            qos: ThinQos::ControlCritical,
            sync_state: ThinSyncState::Live,
            message: ThinMessage::UnsubscribeRoom {
                room_id: room_id.to_owned(),
            },
        };
        let bytes = encode_thin_frame(&frame)?;
        self.subscribed_room = None;
        self.epoch = 0;
        self.head_seq = 0;
        self.presence.clear();
        self.resume_token = None;
        self.active_frame_id = None;
        self.active_frame_strip_bytes = 0;
        self.next_correlation_seq = self.next_correlation_seq.saturating_add(1);
        Ok(bytes)
    }

    /// Emit a periodic `JournalHead` heartbeat/tick frame respecting [`TICK_FLOOR_MS`].
    pub fn build_tick_frame(
        &mut self,
        sender: [u8; 32],
        now_ms: u64,
    ) -> Result<Vec<u8>, ThinError> {
        let Some(room_id) = self.subscribed_room.clone() else {
            return Err(ThinError::NotSubscribed);
        };
        if let Some(last) = self.last_tick_ms
            && now_ms.saturating_sub(last) < TICK_FLOOR_MS
        {
            return Err(ThinError::TickFloorViolation);
        }
        let frame = ThinFrame {
            sender,
            recipient: None,
            stream_id: 1,
            sequence: self.next_correlation_seq.saturating_add(1),
            timestamp_ms: now_ms,
            qos: ThinQos::PresenceBestEffort,
            sync_state: ThinSyncState::Live,
            message: ThinMessage::JournalHead {
                room_id,
                epoch: self.epoch,
                head_seq: self.head_seq,
                sync_state: ThinSyncState::Live as u8,
            },
        };
        let bytes = encode_thin_frame(&frame)?;
        self.last_tick_ms = Some(now_ms);
        self.next_correlation_seq = self.next_correlation_seq.saturating_add(1);
        Ok(bytes)
    }

    /// Build a correlated `ConfirmAct` frame (`<= 1024` B).
    pub fn build_confirm_act(
        &mut self,
        sender: [u8; 32],
        form_id: &str,
        action_id: &str,
        timestamp_ms: u64,
    ) -> Result<(u64, Vec<u8>), ThinError> {
        let Some(room_id) = self.subscribed_room.clone() else {
            return Err(ThinError::NotSubscribed);
        };
        let corr = self.next_correlation_seq.saturating_add(1);
        let frame = ThinFrame {
            sender,
            recipient: None,
            stream_id: 1,
            sequence: corr,
            timestamp_ms,
            qos: ThinQos::ControlCritical,
            sync_state: ThinSyncState::Live,
            message: ThinMessage::ConfirmAct {
                room_id,
                correlation_seq: corr,
                form_id: form_id.to_owned(),
                action_id: action_id.to_owned(),
            },
        };
        let bytes = encode_thin_frame(&frame)?;
        self.next_correlation_seq = corr;
        Ok((corr, bytes))
    }

    /// Decode and apply an inbound `Thin` frame.
    pub fn apply_frame(&mut self, bytes: &[u8]) -> Result<ThinFrame, ThinError> {
        let frame = decode_thin_frame(bytes)?;
        let Some(current_room) = self.subscribed_room.as_deref() else {
            return Err(ThinError::NotSubscribed);
        };
        if frame.message.room_id() != current_room {
            return Err(ThinError::WrongRoom);
        }
        match &frame.message {
            ThinMessage::SnapshotJoin {
                epoch,
                head_seq,
                presence,
                resume_token,
                ..
            } => {
                if *epoch < self.epoch || (*epoch == self.epoch && *head_seq < self.head_seq) {
                    return Err(ThinError::SequenceRegression);
                }
                self.epoch = *epoch;
                self.head_seq = *head_seq;
                self.presence = presence.iter().cloned().collect();
                self.resume_token = Some(resume_token.clone());
                self.active_frame_id = None;
                self.active_frame_strip_bytes = 0;
            }
            ThinMessage::PresenceDelta {
                epoch,
                seq,
                joined,
                left,
                sync_state,
                ..
            } => {
                let Some(msg_sync) = ThinSyncState::from_wire(*sync_state) else {
                    return Err(ThinError::Invalid("unknown sync_state"));
                };
                if msg_sync != frame.sync_state {
                    return Err(ThinError::Invalid("sync_state mismatch"));
                }
                if *epoch < self.epoch || (*epoch == self.epoch && *seq < self.head_seq) {
                    return Err(ThinError::SequenceRegression);
                }
                let mut next_presence = self.presence.clone();
                for name in left {
                    next_presence.remove(name);
                }
                for name in joined {
                    if !next_presence.contains(name)
                        && next_presence.len() >= THIN_MAX_PRESENCE_ITEMS
                    {
                        return Err(ThinError::PresenceFull);
                    }
                    next_presence.insert(name.clone());
                }
                self.presence = next_presence;
                self.epoch = *epoch;
                self.head_seq = *seq;
            }
            ThinMessage::JournalHead {
                epoch,
                head_seq,
                sync_state,
                ..
            } => {
                let Some(msg_sync) = ThinSyncState::from_wire(*sync_state) else {
                    return Err(ThinError::Invalid("unknown sync_state"));
                };
                if msg_sync != frame.sync_state {
                    return Err(ThinError::Invalid("sync_state mismatch"));
                }
                if *epoch < self.epoch || (*epoch == self.epoch && *head_seq < self.head_seq) {
                    return Err(ThinError::SequenceRegression);
                }
                self.epoch = *epoch;
                self.head_seq = *head_seq;
            }
            ThinMessage::DisplayStrip {
                frame_id,
                rgb565_bytes,
                ..
            } => {
                let prev = if self.active_frame_id == Some(*frame_id) {
                    self.active_frame_strip_bytes
                } else {
                    0
                };
                let next = prev
                    .checked_add(rgb565_bytes.len())
                    .ok_or(ThinError::DisplayBudgetExceeded)?;
                if next > ESP32_MAX_FRAME_RAM_STRIP_BYTES {
                    return Err(ThinError::DisplayBudgetExceeded);
                }
                self.active_frame_id = Some(*frame_id);
                self.active_frame_strip_bytes = next;
            }
            ThinMessage::SubscribeRoom { .. }
            | ThinMessage::UnsubscribeRoom { .. }
            | ThinMessage::ConfirmAct { .. } => {}
        }
        Ok(frame)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Oracle: `TICK_FLOOR_MS` (1,000 ms) enforced on firmware `ThinClient::build_tick_frame`
    /// plus single-room and 1 KiB frame cap enforcement.
    #[test]
    fn firmware_thin_client_enforces_tick_floor_and_single_room() {
        let mut client = ThinClient::new();
        let sub = client.subscribe([1; 32], "lobby", 1_000).unwrap();
        assert!(sub.len() <= THIN_MAX_FRAME_BYTES);
        assert_eq!(
            client.subscribe([1; 32], "second", 2_000),
            Err(ThinError::AlreadySubscribed)
        );
        let t1 = client.build_tick_frame([1; 32], 5_000).unwrap();
        assert!(t1.len() <= THIN_MAX_FRAME_BYTES);
        assert_eq!(
            client.build_tick_frame([1; 32], 5_000 + TICK_FLOOR_MS - 1),
            Err(ThinError::TickFloorViolation)
        );
        assert!(client.build_tick_frame([1; 32], 5_000 + TICK_FLOOR_MS).is_ok());
    }

    fn hex(bytes: &[u8]) -> String {
        use std::fmt::Write as _;
        bytes.iter().fold(String::new(), |mut out, b| {
            let _ = write!(out, "{b:02x}");
            out
        })
    }

    const THIN_VEC_SUBSCRIBE: &str = "01000200111111111111111111111111111111111111111111111111111111111111111100010180d095ffbc3104200100210100220100230700056c6f6262790b00056c6f6262790102aabb";
    const THIN_VEC_CONFIRM: &str = "010002001111111111111111111111111111111111111111111111111111111111111111000102e8d795ffbc3104200100210100220102230700056c6f6262791205056c6f6262790704646f6f72046f70656e";
    const THIN_VEC_HEAD: &str = "010002002222222222222222222222222222222222222222222222222222222222222222000103d0df95ffbc3104200100210101220100230700056c6f6262790a04056c6f626279022a00";
    const THIN_VEC_STRIP: &str = "010002002222222222222222222222222222222222222222222222222222222222222222000104b8e795ffbc3104200100210102220101230700056c6f6262792e06056c6f62627909001000080220f800f800f800f800f800f800f800f800f800f800f800f800f800f800f800f800";

    /// Oracle: cross-crate canonical postcard-v1 golden vectors pinned identically
    /// to `id-sync/tests/rich_and_thin_profile.rs` and `id-hw-shell/src/thin_profile.rs`.
    #[test]
    fn thin_golden_vectors_match_id_sync_byte_for_byte() {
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
                        sync_state: ThinSyncState::Live as u8,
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
                        rgb565_bytes: vec![0xF8, 0x00].repeat(16),
                    },
                },
            ),
        ];

        for (name, expected_hex, frame) in cases {
            let encoded = encode_thin_frame(&frame).unwrap();
            assert_eq!(hex(&encoded), expected_hex, "{name} encode mismatch");
            let decoded = decode_thin_frame(&encoded).unwrap();
            assert_eq!(decoded, frame, "{name} decode mismatch");
        }
    }

    /// Oracle: 64-bit varint decoder rejects any overflowed or non-terminated
    /// 10th byte (`0x02`, `0x7f`, `0x80`, `0x81`) without silent bit wrap,
    /// while accepting canonical `u64::MAX` (`0x01`).
    #[test]
    fn take_varint_rejects_overflowed_tenth_byte() {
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
                Err(ThinError::Invalid("varint overflow")),
                "expected overflow error for 10th varint byte {bad:#04x}"
            );
        }
    }

    /// Oracle: kills surviving firmware decode/client mutants — literal 1025-byte
    /// reject, non-canonical/overlong varints, trailing byte, duplicate 0x0020 TLV,
    /// width-overflow varints, InterestScope room mismatch, WrongRoom, JournalHead
    /// SequenceRegression, ESP32 9.6 KiB strip budget exhaustion, atomic PresenceFull,
    /// SnapshotJoin same-epoch regression, sync_state mismatch, zero-dim strip,
    /// BiDi/ZWSP/BOM chars, and correlation seq saturation.
    #[test]
    fn firmware_thin_r2_hardening_and_mutant_killers() {
        assert_eq!(
            decode_thin_frame(&vec![0_u8; 1025]),
            Err(ThinError::Oversized(1025))
        );
        for overlong in [[0x80_u8, 0x00], [0x81_u8, 0x00]] {
            let mut cur = Cursor::new(&overlong);
            assert_eq!(cur.take_varint(64), Err(ThinError::NonCanonical));
        }
        let mut c8 = Cursor::new(&[0x80, 0x02]);
        assert_eq!(c8.take_varint(8), Err(ThinError::Invalid("varint exceeds field width")));
        let mut c16 = Cursor::new(&[0x80, 0x80, 0x04]);
        assert_eq!(c16.take_varint(16), Err(ThinError::Invalid("varint exceeds field width")));
        let mut c32 = Cursor::new(&[0x80, 0x80, 0x80, 0x80, 0x10]);
        assert_eq!(c32.take_varint(32), Err(ThinError::Invalid("varint exceeds field width")));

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
        let mut non_canon = valid.clone();
        assert_eq!(non_canon[37], 0x01);
        non_canon.splice(37..38, [0x81, 0x00]);
        assert_eq!(decode_thin_frame(&non_canon), Err(ThinError::NonCanonical));

        let mut trailing = valid.clone();
        trailing.push(0x00);
        assert_eq!(decode_thin_frame(&trailing), Err(ThinError::Trailing(1)));

        let mut dup_tlv = Vec::new();
        push_varint(1, &mut dup_tlv);
        push_varint(0, &mut dup_tlv);
        push_varint(2, &mut dup_tlv);
        dup_tlv.push(0);
        dup_tlv.extend_from_slice(&[0x11; 32]);
        dup_tlv.push(0);
        push_varint(1, &mut dup_tlv);
        push_varint(1, &mut dup_tlv);
        push_varint(0, &mut dup_tlv);
        push_varint(5, &mut dup_tlv);
        push_varint(u64::from(EXT_WIRE_PROFILE), &mut dup_tlv);
        push_bytes(&[0], &mut dup_tlv);
        push_varint(u64::from(EXT_WIRE_PROFILE), &mut dup_tlv);
        push_bytes(&[0], &mut dup_tlv);
        push_varint(u64::from(EXT_QOS_TIER), &mut dup_tlv);
        push_bytes(&[0], &mut dup_tlv);
        push_varint(u64::from(EXT_SYNC_STATE), &mut dup_tlv);
        push_bytes(&[0], &mut dup_tlv);
        push_varint(u64::from(EXT_INTEREST_SCOPE), &mut dup_tlv);
        push_bytes(&[0, 5, b'l', b'o', b'b', b'b', b'y'], &mut dup_tlv);
        push_bytes(&[1, 5, b'l', b'o', b'b', b'b', b'y'], &mut dup_tlv);
        assert!(matches!(decode_thin_frame(&dup_tlv), Err(ThinError::Invalid(_))));

        let mut mismatch = valid.clone();
        let pos = mismatch.windows(5).position(|w| w == b"lobby").unwrap();
        mismatch[pos..pos + 5].copy_from_slice(b"other");
        assert!(matches!(decode_thin_frame(&mismatch), Err(ThinError::Invalid(_))));

        for (w, h, bytes) in [(0, 0, vec![]), (0, 2, vec![])] {
            let err = encode_thin_frame(&ThinFrame {
                sender: [0x22; 32],
                recipient: None,
                stream_id: 1,
                sequence: 1,
                timestamp_ms: 1,
                qos: ThinQos::PresenceBestEffort,
                sync_state: ThinSyncState::Live,
                message: ThinMessage::DisplayStrip {
                    room_id: "lobby".to_owned(),
                    frame_id: 1,
                    strip_index: 0,
                    strip_count: 1,
                    y_offset: 0,
                    width: w,
                    height: h,
                    rgb565_bytes: bytes,
                },
            });
            assert!(matches!(err, Err(ThinError::Invalid(_))));
        }

        for ch in ['\x07', '\u{061c}', '\u{200b}', '\u{200e}', '\u{200f}', '\u{202e}', '\u{2066}', '\u{2069}', '\u{feff}'] {
            let bad = format!("a{ch}b");
            assert!(validate_room_id(&bad).is_err(), "room_id allowed {ch:?}");
            assert!(validate_label(&bad).is_err(), "label allowed {ch:?}");
        }

        let mut client = ThinClient::new();
        client.subscribe([1; 32], "lobby", 1_000).unwrap();

        // WrongRoom in apply_frame.
        let wrong = encode_thin_frame(&ThinFrame {
            sender: [2; 32],
            recipient: None,
            stream_id: 1,
            sequence: 2,
            timestamp_ms: 1_001,
            qos: ThinQos::StateReliable,
            sync_state: ThinSyncState::Live,
            message: ThinMessage::JournalHead {
                room_id: "other".to_owned(),
                epoch: 2,
                head_seq: 1,
                sync_state: ThinSyncState::Live as u8,
            },
        })
        .unwrap();
        assert_eq!(client.apply_frame(&wrong), Err(ThinError::WrongRoom));

        let initial_users: Vec<String> = (0..THIN_MAX_PRESENCE_ITEMS)
            .map(|i| format!("u{i:02}"))
            .collect();
        let snap = encode_thin_frame(&ThinFrame {
            sender: [2; 32],
            recipient: None,
            stream_id: 1,
            sequence: 3,
            timestamp_ms: 1_002,
            qos: ThinQos::StateReliable,
            sync_state: ThinSyncState::Live,
            message: ThinMessage::SnapshotJoin {
                room_id: "lobby".to_owned(),
                epoch: 2,
                head_seq: 10,
                presence: initial_users,
                resume_token: vec![1],
            },
        })
        .unwrap();
        client.apply_frame(&snap).unwrap();

        // JournalHead SequenceRegression (same-epoch lower head and lower epoch).
        let reg_head = encode_thin_frame(&ThinFrame {
            sender: [2; 32],
            recipient: None,
            stream_id: 1,
            sequence: 4,
            timestamp_ms: 1_003,
            qos: ThinQos::StateReliable,
            sync_state: ThinSyncState::Live,
            message: ThinMessage::JournalHead {
                room_id: "lobby".to_owned(),
                epoch: 2,
                head_seq: 9,
                sync_state: ThinSyncState::Live as u8,
            },
        })
        .unwrap();
        assert_eq!(client.apply_frame(&reg_head), Err(ThinError::SequenceRegression));

        // Same-epoch SnapshotJoin regression.
        let reg_snap = encode_thin_frame(&ThinFrame {
            sender: [2; 32],
            recipient: None,
            stream_id: 1,
            sequence: 5,
            timestamp_ms: 1_004,
            qos: ThinQos::StateReliable,
            sync_state: ThinSyncState::Live,
            message: ThinMessage::SnapshotJoin {
                room_id: "lobby".to_owned(),
                epoch: 2,
                head_seq: 9,
                presence: vec![],
                resume_token: vec![2],
            },
        })
        .unwrap();
        assert_eq!(client.apply_frame(&reg_snap), Err(ThinError::SequenceRegression));

        // Atomic PresenceFull.
        let delta_full = encode_thin_frame(&ThinFrame {
            sender: [2; 32],
            recipient: None,
            stream_id: 1,
            sequence: 6,
            timestamp_ms: 1_005,
            qos: ThinQos::StateReliable,
            sync_state: ThinSyncState::Live,
            message: ThinMessage::PresenceDelta {
                room_id: "lobby".to_owned(),
                epoch: 2,
                seq: 11,
                joined: vec!["n01".to_owned(), "n02".to_owned()],
                left: vec!["u00".to_owned()],
                sync_state: ThinSyncState::Live as u8,
            },
        })
        .unwrap();
        assert_eq!(client.apply_frame(&delta_full), Err(ThinError::PresenceFull));
        assert!(client.presence.contains("u00"));
        assert!(!client.presence.contains("n01"));
        assert!(!client.presence.contains("n02"));
        assert_eq!(client.head_seq(), 10);

        // sync_state mismatch on JournalHead & PresenceDelta.
        let bad_head_sync = encode_thin_frame(&ThinFrame {
            sender: [2; 32],
            recipient: None,
            stream_id: 1,
            sequence: 7,
            timestamp_ms: 1_006,
            qos: ThinQos::StateReliable,
            sync_state: ThinSyncState::Live,
            message: ThinMessage::JournalHead {
                room_id: "lobby".to_owned(),
                epoch: 2,
                head_seq: 12,
                sync_state: ThinSyncState::Stale as u8,
            },
        })
        .unwrap();
        assert!(matches!(client.apply_frame(&bad_head_sync), Err(ThinError::Invalid(_))));
        let bad_delta_sync = encode_thin_frame(&ThinFrame {
            sender: [2; 32],
            recipient: None,
            stream_id: 1,
            sequence: 8,
            timestamp_ms: 1_007,
            qos: ThinQos::StateReliable,
            sync_state: ThinSyncState::Live,
            message: ThinMessage::PresenceDelta {
                room_id: "lobby".to_owned(),
                epoch: 2,
                seq: 12,
                joined: vec![],
                left: vec![],
                sync_state: ThinSyncState::OfflineAuthored as u8,
            },
        })
        .unwrap();
        assert!(matches!(client.apply_frame(&bad_delta_sync), Err(ThinError::Invalid(_))));

        // ESP32_MAX_FRAME_RAM_STRIP_BYTES budget exhaustion (12 * 768 ok, 13th rejected).
        for idx in 0_u16..12 {
            let strip = encode_thin_frame(&ThinFrame {
                sender: [2; 32],
                recipient: None,
                stream_id: 1,
                sequence: 10 + u64::from(idx),
                timestamp_ms: 1_010,
                qos: ThinQos::PresenceBestEffort,
                sync_state: ThinSyncState::Live,
                message: ThinMessage::DisplayStrip {
                    room_id: "lobby".to_owned(),
                    frame_id: 7,
                    strip_index: idx,
                    strip_count: 13,
                    y_offset: idx,
                    width: 384,
                    height: 1,
                    rgb565_bytes: vec![0xAA; 768],
                },
            })
            .unwrap();
            client.apply_frame(&strip).unwrap();
        }
        let overflow_strip = encode_thin_frame(&ThinFrame {
            sender: [2; 32],
            recipient: None,
            stream_id: 1,
            sequence: 30,
            timestamp_ms: 1_011,
            qos: ThinQos::PresenceBestEffort,
            sync_state: ThinSyncState::Live,
            message: ThinMessage::DisplayStrip {
                room_id: "lobby".to_owned(),
                frame_id: 7,
                strip_index: 12,
                strip_count: 13,
                y_offset: 12,
                width: 384,
                height: 1,
                rgb565_bytes: vec![0xBB; 768],
            },
        })
        .unwrap();
        assert_eq!(
            client.apply_frame(&overflow_strip),
            Err(ThinError::DisplayBudgetExceeded)
        );

        // next_correlation_seq saturates cleanly on tick, unsubscribe, subscribe.
        client.next_correlation_seq = u64::MAX;
        assert!(client.build_tick_frame([1; 32], 5_000).is_ok());
        assert!(client.unsubscribe([1; 32], "lobby", 5_001).is_ok());
        assert!(client.subscribe([1; 32], "lobby", 5_002).is_ok());
    }
}
