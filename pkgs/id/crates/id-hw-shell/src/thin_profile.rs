//! Pure-Rust `WireProfile::Thin` postcard-v1 wire codec and single-room client
//! state machine (`S3.16`, `#27689`).
//!
//! Avoids pulling `id-sync` (`tokio`/`iroh`/`reqwest`) into `id-hw-shell` while
//! maintaining byte-for-byte identity with `id_sync::thin_codec` and `FrameV1`,
//! verified by identical pinned golden hex vectors in unit tests.
//!
//! Note: this module currently uses `std` (`String`, `Vec`, `BTreeSet`,
//! `std::error::Error`) pending future extraction of a shared `#![no_std]` /
//! `alloc` crate, and is a standalone codec/client state machine not yet wired
//! over an embedded radio, serial, or live iroh transport.

use std::collections::BTreeSet;
use std::fmt;

/// Hard maximum encoded `FrameV1` size for the `thin` profile (1 KiB).
pub const THIN_MAX_FRAME_BYTES: usize = 1024;
/// Maximum RGB565 bytes per single `DisplayStrip` frame.
pub const THIN_MAX_DISPLAY_STRIP_BYTES: usize = 768;
/// Documented multi-frame ESP32 display-strip RAM budget (9.6 KiB).
pub const ESP32_MAX_FRAME_RAM_STRIP_BYTES: usize = 9_600;
/// Maximum resume token bytes.
pub const THIN_MAX_RESUME_TOKEN_BYTES: usize = 64;
/// Maximum participants retained in the MCU presence set.
pub const THIN_MAX_PRESENCE_ITEMS: usize = 32;
/// Maximum byte length of a room identifier.
pub const THIN_MAX_ROOM_ID_BYTES: usize = 128;
/// Maximum byte length of a label (participant, form_id, action_id).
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
    /// 0: authoritative inputs, control, confirm/act.
    ControlCritical = 0,
    /// 1: reliable state deltas / journal head.
    StateReliable = 1,
    /// 2: best-effort presence / display strip.
    PresenceBestEffort = 2,
}

impl ThinQos {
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
    /// 1: unsubscribe from the subscribed room.
    UnsubscribeRoom {
        /// Target room identifier.
        room_id: String,
    },
    /// 2: snapshot on join.
    SnapshotJoin {
        /// Room identifier.
        room_id: String,
        /// Epoch number.
        epoch: u64,
        /// Durable journal head.
        head_seq: u64,
        /// Active participants.
        presence: Vec<String>,
        /// Opaque resume token for subsequent wake.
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
    /// 5: confirm/act input with correlation sequence.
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
        /// Total strip count (`>= 1`).
        strip_count: u16,
        /// Vertical offset in pixels.
        y_offset: u16,
        /// Width in pixels.
        width: u16,
        /// Height in pixels.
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
    /// QoS tier metadata.
    pub qos: ThinQos,
    /// Sync-state metadata.
    pub sync_state: ThinSyncState,
    /// Decoded thin message.
    pub message: ThinMessage,
}

/// Errors returned by the `thin` codec and single-room client state machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ThinError {
    /// Encoded or raw input exceeded the `1024`-byte frame cap (or `768`-byte strip cap).
    Oversized(usize),
    /// Input ended before the frame completed.
    Truncated,
    /// Trailing bytes remained after decode.
    Trailing(usize),
    /// Varint or frame was not canonically encoded.
    NonCanonical,
    /// Invalid field, header, TLV, or state constraint.
    Invalid(&'static str),
    /// Attempted to subscribe to a second room while already subscribed.
    AlreadySubscribed,
    /// Received frame for a room other than the subscribed room.
    WrongRoom,
    /// Journal head or epoch regressed without an epoch bump.
    SequenceRegression,
    /// Accumulated display strips exceeded `ESP32_MAX_FRAME_RAM_STRIP_BYTES`.
    DisplayBudgetExceeded,
    /// Operation required an active room subscription.
    NotSubscribed,
    /// Presence set hit `THIN_MAX_PRESENCE_ITEMS`.
    PresenceFull,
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
            if joined.len().saturating_add(left.len()) > THIN_MAX_PRESENCE_ITEMS {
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
        out.push((u8::try_from(v & 0x7f).unwrap_or(0)) | 0x80);
        v >>= 7;
    }
    out.push(u8::try_from(v).unwrap_or(0));
}

fn push_bytes(bytes: &[u8], out: &mut Vec<u8>) {
    push_varint(u64::try_from(bytes.len()).unwrap_or(u64::MAX), out);
    out.extend_from_slice(bytes);
}

fn push_str(s: &str, out: &mut Vec<u8>) {
    push_bytes(s.as_bytes(), out);
}

fn push_str_vec(items: &[String], out: &mut Vec<u8>) {
    push_varint(u64::try_from(items.len()).unwrap_or(u64::MAX), out);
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

/// Encode a `ThinFrame` in canonical postcard-v1 `FrameV1` bytes (`<= 1024` B).
pub fn encode_thin_frame(frame: &ThinFrame) -> Result<Vec<u8>, ThinError> {
    validate_message(&frame.message)?;
    let mut payload = Vec::with_capacity(64);
    encode_thin_message(&frame.message, &mut payload);

    let mut interest = Vec::with_capacity(frame.message.room_id().len() + 4);
    push_varint(0, &mut interest); // InterestScope::SingleRoom
    push_str(frame.message.room_id(), &mut interest);

    let mut out = Vec::with_capacity(payload.len() + 96);
    push_varint(1, &mut out); // major = 1
    push_varint(0, &mut out); // minor = 0
    push_varint(2, &mut out); // FrameKind::Direct = 2
    out.push(0); // flags = 0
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

    // 4 canonical extensions matching id_sync::profile_negotiation::FrameMetadata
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
            let opt = c.take_u8()?;
            let resume_token = match opt {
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
    let major = c.take_varint(16)?;
    if major != 1 {
        return Err(ThinError::Invalid("unsupported schema major"));
    }
    let minor = c.take_varint(16)?;
    if minor != 0 {
        return Err(ThinError::Invalid("unsupported schema minor"));
    }
    let kind = c.take_varint(16)?;
    if kind != 2 {
        return Err(ThinError::Invalid("thin frame must be Direct (2)"));
    }
    let flags = c.take_u8()?;
    if flags != 0 {
        return Err(ThinError::Invalid("thin frame must have flags == 0"));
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
        _ => return Err(ThinError::Invalid("bad recipient Option tag")),
    };
    let stream_id = c.take_varint(64)?;
    let sequence = c.take_varint(64)?;
    let timestamp_ms = c.take_varint(64)?;

    let ext_count_u64 = c.take_varint(64)?;
    let ext_count = usize::try_from(ext_count_u64).map_err(|_| ThinError::Invalid("ext overflow"))?;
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
                    return Err(ThinError::Invalid("invalid or duplicate WireProfile TLV"));
                }
                profile = Some(val[0]);
            }
            EXT_QOS_TIER => {
                if qos.is_some() || val.len() != 1 {
                    return Err(ThinError::Invalid("invalid or duplicate QosTier TLV"));
                }
                qos = Some(ThinQos::from_wire(val[0]).ok_or(ThinError::Invalid("invalid QosTier"))?);
            }
            EXT_SYNC_STATE => {
                if sync_state.is_some() || val.len() != 1 {
                    return Err(ThinError::Invalid("invalid or duplicate SyncState TLV"));
                }
                sync_state = Some(
                    ThinSyncState::from_wire(val[0]).ok_or(ThinError::Invalid("invalid SyncState"))?,
                );
            }
            EXT_INTEREST_SCOPE => {
                if interest_room.is_some() {
                    return Err(ThinError::Invalid("duplicate InterestScope TLV"));
                }
                let mut ic = Cursor::new(val);
                let variant = ic.take_varint(32)?;
                if variant != 0 {
                    return Err(ThinError::Invalid("Thin requires SingleRoom interest"));
                }
                let room = ic.take_string(THIN_MAX_ROOM_ID_BYTES)?;
                if ic.remaining() != 0 {
                    return Err(ThinError::Trailing(ic.remaining()));
                }
                validate_room_id(&room)?;
                interest_room = Some(room);
            }
            _ => return Err(ThinError::Invalid("unexpected extension TLV on Thin frame")),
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
        return Err(ThinError::Invalid("InterestScope room mismatches payload room"));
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
            return Err(ThinError::Invalid("sync_state mismatch"));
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
        return Err(ThinError::NonCanonical);
    }
    Ok(frame)
}

/// Constrained single-room MCU client state machine for `WireProfile::Thin`.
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
    last_sync_state: Option<ThinSyncState>,
}

impl ThinClient {
    /// Create an unsubscribed client.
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

    /// Latest monotonic journal head.
    #[must_use]
    pub const fn head_seq(&self) -> u64 {
        self.head_seq
    }

    /// Active presence set.
    #[must_use]
    pub const fn presence(&self) -> &BTreeSet<String> {
        &self.presence
    }

    /// Latest opaque resume token.
    #[must_use]
    pub fn resume_token(&self) -> Option<&[u8]> {
        self.resume_token.as_deref()
    }

    /// Build a `SubscribeRoom` frame (enforcing single-room occupancy).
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
        let token = self.resume_token.clone();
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
                resume_token: token,
            },
        };
        let bytes = encode_thin_frame(&frame)?;
        self.subscribed_room = Some(room_id.to_owned());
        self.next_correlation_seq = self.next_correlation_seq.saturating_add(1);
        Ok(bytes)
    }

    /// Build an `UnsubscribeRoom` frame and clear local room state.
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
        self.last_sync_state = None;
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

    /// Decode and fold one inbound `Thin` frame, enforcing single-room match,
    /// monotonic epoch/journal head, bounded presence, and 9.6 KiB display-strip RAM budget.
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
                self.last_sync_state = Some(frame.sync_state);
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
                self.last_sync_state = Some(msg_sync);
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
                self.last_sync_state = Some(msg_sync);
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
                self.last_sync_state = Some(frame.sync_state);
            }
            ThinMessage::SubscribeRoom { .. }
            | ThinMessage::UnsubscribeRoom { .. }
            | ThinMessage::ConfirmAct { .. } => {}
        }
        Ok(frame)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    /// Oracle: `ThinClient` single-room MBT — enforces single-room occupancy,
    /// rejects regressing journal head without epoch bump, resets cleanly on epoch bump,
    /// enforces 768 B per strip and 9.6 KiB multi-strip RAM budget, and tracks confirm_act seq.
    #[test]
    fn thin_client_single_room_mbt() {
        let mut client = ThinClient::new();
        assert!(client.build_confirm_act([1; 32], "f", "a", 1000).is_err());

        let sub = client.subscribe([1; 32], "lobby", 1000).unwrap();
        assert!(sub.len() <= THIN_MAX_FRAME_BYTES);
        assert_eq!(decode_thin_frame(&sub).unwrap().message.room_id(), "lobby");

        // Second room refused until unsubscribed.
        assert_eq!(
            client.subscribe([1; 32], "arcade", 1001),
            Err(ThinError::AlreadySubscribed)
        );

        let snap = encode_thin_frame(&ThinFrame {
            sender: [2; 32],
            recipient: None,
            stream_id: 1,
            sequence: 1,
            timestamp_ms: 1002,
            qos: ThinQos::StateReliable,
            sync_state: ThinSyncState::Live,
            message: ThinMessage::SnapshotJoin {
                room_id: "lobby".to_owned(),
                epoch: 2,
                head_seq: 10,
                presence: vec!["ada".to_owned()],
                resume_token: vec![0xDE, 0xAD],
            },
        })
        .unwrap();
        client.apply_frame(&snap).unwrap();
        assert_eq!(client.head_seq(), 10);
        assert_eq!(client.resume_token(), Some(&[0xDE, 0xAD][..]));
        assert!(client.presence().contains("ada"));

        // Wrong room rejected.
        let wrong = encode_thin_frame(&ThinFrame {
            sender: [2; 32],
            recipient: None,
            stream_id: 1,
            sequence: 2,
            timestamp_ms: 1003,
            qos: ThinQos::StateReliable,
            sync_state: ThinSyncState::Live,
            message: ThinMessage::JournalHead {
                room_id: "other".to_owned(),
                epoch: 2,
                head_seq: 11,
                sync_state: ThinSyncState::Live as u8,
            },
        })
        .unwrap();
        assert_eq!(client.apply_frame(&wrong), Err(ThinError::WrongRoom));

        // Regressing head in same epoch rejected.
        let reg = encode_thin_frame(&ThinFrame {
            sender: [2; 32],
            recipient: None,
            stream_id: 1,
            sequence: 2,
            timestamp_ms: 1004,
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
        assert_eq!(client.apply_frame(&reg), Err(ThinError::SequenceRegression));

        // Explicit epoch reset allows head_seq=1.
        let reset = encode_thin_frame(&ThinFrame {
            sender: [2; 32],
            recipient: None,
            stream_id: 1,
            sequence: 3,
            timestamp_ms: 1005,
            qos: ThinQos::StateReliable,
            sync_state: ThinSyncState::Stale,
            message: ThinMessage::JournalHead {
                room_id: "lobby".to_owned(),
                epoch: 3,
                head_seq: 1,
                sync_state: ThinSyncState::Stale as u8,
            },
        })
        .unwrap();
        client.apply_frame(&reset).unwrap();
        assert_eq!((client.epoch(), client.head_seq()), (3, 1));

        // Multi-strip RGB565 frame exceeding 9,600 B budget is rejected.
        for idx in 0_u16..12 {
            let strip = encode_thin_frame(&ThinFrame {
                sender: [2; 32],
                recipient: None,
                stream_id: 1,
                sequence: 10 + u64::from(idx),
                timestamp_ms: 1010,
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
            timestamp_ms: 1011,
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

        let (corr, confirm) = client.build_confirm_act([1; 32], "door", "open", 1020).unwrap();
        assert!(corr >= 2);
        assert!(confirm.len() <= THIN_MAX_FRAME_BYTES);

        client.unsubscribe([1; 32], "lobby", 1030).unwrap();
        assert!(client.subscribed_room().is_none());
        // Now subscribing to arcade succeeds.
        client.subscribe([1; 32], "arcade", 1031).unwrap();
    }

    /// Oracle: deterministic seeded-PRNG roundtrip + pre-parse >1024 B rejection.
    #[test]
    fn thin_codec_seeded_roundtrip_and_oversized_rejection() {
        let mut seed: u64 = 0x9e37_79b9_7f4a_7c15;
        let mut next_u64 = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for _ in 0..64 {
            let n = next_u64();
            let frame = ThinFrame {
                sender: [u8::try_from(n & 0xFF).unwrap(); 32],
                recipient: if n & 1 == 0 {
                    None
                } else {
                    Some([u8::try_from((n >> 8) & 0xFF).unwrap(); 32])
                },
                stream_id: n % 1000,
                sequence: (n >> 16) % 10_000,
                timestamp_ms: 1_700_000_000_000 + (n & 0xFFFF),
                qos: ThinQos::from_wire(u8::try_from(n % 3).unwrap()).unwrap(),
                sync_state: ThinSyncState::from_wire(u8::try_from((n >> 3) % 3).unwrap()).unwrap(),
                message: ThinMessage::ConfirmAct {
                    room_id: format!("r{}", n % 99),
                    correlation_seq: n,
                    form_id: format!("f{}", (n >> 4) % 50),
                    action_id: format!("a{}", (n >> 9) % 50),
                },
            };
            let bytes = encode_thin_frame(&frame).unwrap();
            assert!(bytes.len() <= THIN_MAX_FRAME_BYTES);
            assert_eq!(decode_thin_frame(&bytes).unwrap(), frame);
        }
        assert_eq!(
            decode_thin_frame(&vec![0_u8; THIN_MAX_FRAME_BYTES + 1]),
            Err(ThinError::Oversized(THIN_MAX_FRAME_BYTES + 1))
        );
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
    /// to `id-sync/tests/rich_and_thin_profile.rs` and `firmware/src/thin_profile.rs`.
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

    /// Oracle: kills surviving decode/client mutants — literal 1025-byte reject,
    /// non-canonical/overlong varints, trailing byte, duplicate EXT_WIRE_PROFILE TLV,
    /// width-overflow varint for <64-bit fields, InterestScope room mismatch,
    /// atomic PresenceFull, SnapshotJoin same-epoch regression, sync_state mismatch,
    /// zero-dimension strip, BiDi/ZWSP/BOM chars, and correlation seq saturation.
    #[test]
    fn thin_r2_hardening_and_mutant_killers() {
        // 1. Literal 1025-byte oversized frame rejected on decode.
        assert_eq!(
            decode_thin_frame(&vec![0_u8; 1025]),
            Err(ThinError::Oversized(1025))
        );

        // 2. Overlong varints rejected directly.
        for overlong in [[0x80_u8, 0x00], [0x81_u8, 0x00]] {
            let mut cur = Cursor::new(&overlong);
            assert_eq!(cur.take_varint(64), Err(ThinError::NonCanonical));
        }

        // 3. Width-overflow varints for u8/u16/u32 fields rejected.
        let mut c8 = Cursor::new(&[0x80, 0x02]); // 256
        assert_eq!(c8.take_varint(8), Err(ThinError::Invalid("varint exceeds field width")));
        let mut c16 = Cursor::new(&[0x80, 0x80, 0x04]); // 65536
        assert_eq!(c16.take_varint(16), Err(ThinError::Invalid("varint exceeds field width")));
        let mut c32 = Cursor::new(&[0x80, 0x80, 0x80, 0x80, 0x10]); // 1 << 32
        assert_eq!(c32.take_varint(32), Err(ThinError::Invalid("varint exceeds field width")));

        // 4. Non-canonical varint inside frame (stream_id = 1 encoded as 0x81 0x00).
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
        // Offset: major(1)+minor(1)+kind(1)+flags(1)+sender(32)+recipient_tag(1) = 37
        assert_eq!(non_canon[37], 0x01);
        non_canon.splice(37..38, [0x81, 0x00]);
        assert_eq!(decode_thin_frame(&non_canon), Err(ThinError::NonCanonical));

        // 5. Trailing byte appended to valid frame.
        let mut trailing = valid.clone();
        trailing.push(0x00);
        assert_eq!(decode_thin_frame(&trailing), Err(ThinError::Trailing(1)));

        // 6. Duplicate EXT_WIRE_PROFILE (0x0020) TLV rejected.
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

        // 7. InterestScope room mismatch TLV rejected.
        let mut mismatch = valid.clone();
        let needle = b"lobby";
        let pos = mismatch.windows(needle.len()).position(|w| w == needle).unwrap();
        mismatch[pos..pos + needle.len()].copy_from_slice(b"other");
        assert!(matches!(decode_thin_frame(&mismatch), Err(ThinError::Invalid(_))));

        // 8. Zero-dimension and empty DisplayStrip rejected.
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

        // 9. BiDi, ZWSP, BOM, and ASCII control chars rejected in room_id/form_id/action_id.
        for ch in ['\x07', '\u{061c}', '\u{200b}', '\u{200e}', '\u{200f}', '\u{202e}', '\u{2066}', '\u{2069}', '\u{feff}'] {
            let bad = format!("a{ch}b");
            assert!(validate_room_id(&bad).is_err(), "room_id allowed {ch:?}");
            assert!(validate_label(&bad).is_err(), "label allowed {ch:?}");
        }

        // 10. Atomic PresenceFull, SnapshotJoin same-epoch regression, sync_state mismatch.
        let mut client = ThinClient::new();
        client.subscribe([1; 32], "lobby", 10).unwrap();
        let initial_users: Vec<String> = (0..THIN_MAX_PRESENCE_ITEMS)
            .map(|i| format!("u{i:02}"))
            .collect();
        let snap = encode_thin_frame(&ThinFrame {
            sender: [2; 32],
            recipient: None,
            stream_id: 1,
            sequence: 1,
            timestamp_ms: 11,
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

        // Partial delta: removing u00 frees 1 slot, joining n01 + n02 overflows -> atomic rollback.
        let delta_full = encode_thin_frame(&ThinFrame {
            sender: [2; 32],
            recipient: None,
            stream_id: 1,
            sequence: 2,
            timestamp_ms: 12,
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
        assert!(client.presence().contains("u00"));
        assert!(!client.presence().contains("n01"));
        assert!(!client.presence().contains("n02"));
        assert_eq!(client.head_seq(), 10);

        // Same-epoch SnapshotJoin regression rejected.
        let snap_reg = encode_thin_frame(&ThinFrame {
            sender: [2; 32],
            recipient: None,
            stream_id: 1,
            sequence: 3,
            timestamp_ms: 13,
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
        assert_eq!(client.apply_frame(&snap_reg), Err(ThinError::SequenceRegression));

        // sync_state mismatch on JournalHead and PresenceDelta rejected.
        let bad_head_sync = encode_thin_frame(&ThinFrame {
            sender: [2; 32],
            recipient: None,
            stream_id: 1,
            sequence: 4,
            timestamp_ms: 14,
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
            sequence: 5,
            timestamp_ms: 15,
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

        // 11. next_correlation_seq saturates cleanly without overflow panic.
        client.next_correlation_seq = u64::MAX;
        assert!(client.unsubscribe([1; 32], "lobby", 20).is_ok());
        assert!(client.subscribe([1; 32], "lobby", 21).is_ok());
    }

    /// Oracle: `is_forbidden_id_char` matches `id-sync` by rejecting soft-hyphen,
    /// ZWNJ, ZWJ, and word-joiner, and `decode_thin_frame` rejects `sync_state`
    /// mismatch directly (not only inside `ThinClient::apply_frame`).
    #[test]
    fn oracle_hw_shell_r2_residual_hardening() {
        for ch in ['\u{00ad}', '\u{200c}', '\u{200d}', '\u{2060}'] {
            let bad = format!("a{ch}b");
            assert!(validate_room_id(&bad).is_err(), "room_id allowed {ch:?}");
            assert!(validate_label(&bad).is_err(), "label allowed {ch:?}");
        }

        let bad_head = encode_thin_frame(&ThinFrame {
            sender: [2; 32],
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
                sync_state: ThinSyncState::Stale as u8,
            },
        })
        .unwrap();
        assert_eq!(
            decode_thin_frame(&bad_head),
            Err(ThinError::Invalid("sync_state mismatch"))
        );

        let bad_delta = encode_thin_frame(&ThinFrame {
            sender: [2; 32],
            recipient: None,
            stream_id: 1,
            sequence: 2,
            timestamp_ms: 2,
            qos: ThinQos::StateReliable,
            sync_state: ThinSyncState::Live,
            message: ThinMessage::PresenceDelta {
                room_id: "lobby".to_owned(),
                epoch: 1,
                seq: 2,
                joined: vec![],
                left: vec![],
                sync_state: ThinSyncState::OfflineAuthored as u8,
            },
        })
        .unwrap();
        assert_eq!(
            decode_thin_frame(&bad_delta),
            Err(ThinError::Invalid("sync_state mismatch"))
        );
    }
}
