//! Canonical postcard wire payload codec for the [`WireProfile::Thin`]
//! microcontroller profile (`S3.16`, `#27689`).
//!
//! `id-hw-shell` and `id-firmware` cannot depend directly on `id-sync` without
//! pulling `tokio`, `iroh`, and `reqwest` (and editing the workspace manifest/lock),
//! so they mirror this exact postcard-v1 wire layout in pure Rust. Cross-crate
//! byte-for-byte identity is pinned via identical golden hex vectors in
//! `id-sync`, `id-hw-shell`, and `id-firmware`.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::profile_negotiation::{
    EXT_INTEREST_SCOPE, EXT_WIRE_PROFILE, FrameMetadata, InterestScope, NegotiationError, QosTier,
    SyncState, WireProfile, is_forbidden_id_char, validate_room_id,
};
use crate::wire_frame::{FrameError, FrameKind, FrameV1, SCHEMA_MAJOR};

/// Hard maximum encoded [`FrameV1`] size for the `thin` profile (1 KiB).
pub const THIN_MAX_FRAME_BYTES: usize = 1024;

/// Maximum RGB565 payload bytes per single `DisplayStrip` frame so the
/// complete encoded [`FrameV1`] stays within [`THIN_MAX_FRAME_BYTES`].
pub const THIN_MAX_DISPLAY_STRIP_BYTES: usize = 768;

/// Documented multi-frame ESP32 display-strip RAM budget (9.6 KiB, e.g. 240x20 RGB565).
pub const ESP32_MAX_FRAME_RAM_STRIP_BYTES: usize = 9_600;

/// Maximum length of a thin resume token in bytes.
pub const THIN_MAX_RESUME_TOKEN_BYTES: usize = 64;

/// Maximum participants carried in a thin snapshot/delta presence list.
pub const THIN_MAX_PRESENCE_ITEMS: usize = 32;

/// Maximum byte length of a single thin string field (participant, form_id, action_id).
pub const THIN_MAX_LABEL_BYTES: usize = 48;

/// Wire payloads for [`WireProfile::Thin`]. Variant declaration order is the
/// exact postcard enum discriminant (`0..=6`) shared with `id-hw-shell` and `id-firmware`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
        /// [`SyncState`] wire byte (`0=Live`, `1=Stale`, `2=OfflineAuthored`).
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
        /// [`SyncState`] wire byte.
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
    /// Stable lowercase metric/log label for this thin wire message variant.
    #[must_use]
    pub const fn kind_name(&self) -> &'static str {
        match self {
            Self::SubscribeRoom { .. } => "subscribe_room",
            Self::UnsubscribeRoom { .. } => "unsubscribe_room",
            Self::SnapshotJoin { .. } => "snapshot_join",
            Self::PresenceDelta { .. } => "presence_delta",
            Self::JournalHead { .. } => "journal_head",
            Self::ConfirmAct { .. } => "confirm_act",
            Self::DisplayStrip { .. } => "display_strip",
        }
    }

    /// Return `true` when this message carries an RGB565 display strip chunk.
    #[must_use]
    pub const fn is_display_strip(&self) -> bool {
        matches!(self, Self::DisplayStrip { .. })
    }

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
    pub fn validate(&self) -> Result<(), ThinCodecError> {
        validate_room_id(self.room_id()).map_err(|err| ThinCodecError::Invalid(err.to_string()))?;
        match self {
            Self::SubscribeRoom { resume_token, .. } => {
                if let Some(tok) = resume_token
                    && tok.len() > THIN_MAX_RESUME_TOKEN_BYTES
                {
                    return Err(ThinCodecError::Invalid(format!(
                        "resume_token {} bytes exceeds {THIN_MAX_RESUME_TOKEN_BYTES}",
                        tok.len()
                    )));
                }
            }
            Self::UnsubscribeRoom { .. } => {}
            Self::SnapshotJoin {
                presence,
                resume_token,
                ..
            } => {
                if presence.len() > THIN_MAX_PRESENCE_ITEMS {
                    return Err(ThinCodecError::Invalid("presence list exceeds limit".to_owned()));
                }
                for name in presence {
                    validate_label(name, "presence")?;
                }
                if resume_token.len() > THIN_MAX_RESUME_TOKEN_BYTES {
                    return Err(ThinCodecError::Invalid("resume_token exceeds limit".to_owned()));
                }
            }
            Self::PresenceDelta {
                joined,
                left,
                sync_state,
                ..
            } => {
                if SyncState::from_wire(*sync_state).is_none() {
                    return Err(ThinCodecError::Invalid("unknown sync_state byte".to_owned()));
                }
                if joined.len().saturating_add(left.len()) > THIN_MAX_PRESENCE_ITEMS {
                    return Err(ThinCodecError::Invalid("delta presence exceeds limit".to_owned()));
                }
                for name in joined.iter().chain(left.iter()) {
                    validate_label(name, "presence")?;
                }
            }
            Self::JournalHead { sync_state, .. } => {
                if SyncState::from_wire(*sync_state).is_none() {
                    return Err(ThinCodecError::Invalid("unknown sync_state byte".to_owned()));
                }
            }
            Self::ConfirmAct {
                form_id, action_id, ..
            } => {
                validate_label(form_id, "form_id")?;
                validate_label(action_id, "action_id")?;
            }
            Self::DisplayStrip {
                strip_index,
                strip_count,
                width,
                height,
                rgb565_bytes,
                ..
            } => {
                if *strip_count == 0 || *strip_index >= *strip_count {
                    return Err(ThinCodecError::Invalid("invalid strip index/count".to_owned()));
                }
                if *width == 0 || *height == 0 || rgb565_bytes.is_empty() {
                    return Err(ThinCodecError::Invalid(
                        "display strip dimensions and bytes must be non-zero".to_owned(),
                    ));
                }
                if rgb565_bytes.len() > THIN_MAX_DISPLAY_STRIP_BYTES {
                    return Err(ThinCodecError::Oversized(rgb565_bytes.len()));
                }
                let expected = usize::from(*width)
                    .saturating_mul(usize::from(*height))
                    .saturating_mul(2);
                if expected != rgb565_bytes.len() {
                    return Err(ThinCodecError::Invalid(format!(
                        "RGB565 length {} != width*height*2 ({expected})",
                        rgb565_bytes.len()
                    )));
                }
            }
        }
        Ok(())
    }
}

fn validate_label(label: &str, field: &str) -> Result<(), ThinCodecError> {
    if label.is_empty() || label.len() > THIN_MAX_LABEL_BYTES {
        return Err(ThinCodecError::Invalid(format!(
            "{field} length {} outside 1..={THIN_MAX_LABEL_BYTES}",
            label.len()
        )));
    }
    if label.chars().any(is_forbidden_id_char) {
        return Err(ThinCodecError::Invalid(format!(
            "{field} contains control, BiDi, or invisible characters"
        )));
    }
    Ok(())
}

/// Errors returned by the `thin` wire codec.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ThinCodecError {
    /// Underlying [`FrameV1`] error.
    #[error("frame error: {0}")]
    Frame(#[from] FrameError),
    /// Metadata or profile error.
    #[error("metadata error: {0}")]
    Metadata(#[from] NegotiationError),
    /// Frame or display strip exceeded the MCU byte limit.
    #[error("thin payload/frame of {0} bytes exceeds limit")]
    Oversized(usize),
    /// Trailing bytes remained after decoding `ThinMessage`.
    #[error("{0} trailing bytes after ThinMessage")]
    Trailing(usize),
    /// Postcard payload was not in canonical encoding.
    #[error("ThinMessage is not canonically encoded")]
    NonCanonical,
    /// Invalid thin message field or constraint violation.
    #[error("invalid thin message: {0}")]
    Invalid(String),
}

impl ThinCodecError {
    /// Return `true` when rejection was caused by exceeding an MCU byte cap.
    #[must_use]
    pub const fn is_oversized(&self) -> bool {
        matches!(
            self,
            Self::Oversized(_)
                | Self::Frame(FrameError::Oversized(_) | FrameError::OversizedCarrier { .. })
        )
    }

    /// Stable lowercase metric/log label for this codec refusal class.
    #[must_use]
    pub const fn label(&self) -> &'static str {
        match self {
            Self::Frame(_) => "frame",
            Self::Metadata(_) => "metadata",
            Self::Oversized(_) => "oversized",
            Self::Trailing(_) => "trailing",
            Self::NonCanonical => "non_canonical",
            Self::Invalid(_) => "invalid",
        }
    }
}

/// Encode a [`ThinMessage`] inside a canonical [`FrameV1`] tagged for [`WireProfile::Thin`].
pub fn encode_thin_frame(
    sender: [u8; 32],
    stream_id: u64,
    sequence: u64,
    timestamp_ms: u64,
    qos: QosTier,
    sync_state: SyncState,
    msg: &ThinMessage,
) -> Result<Vec<u8>, ThinCodecError> {
    if qos == QosTier::BulkBackfill {
        return Err(ThinCodecError::Invalid(
            "thin profile forbids BulkBackfill QoS".to_owned(),
        ));
    }
    msg.validate()?;
    let payload =
        postcard::to_allocvec(msg).map_err(|err| ThinCodecError::Invalid(err.to_string()))?;
    let meta = FrameMetadata {
        profile: WireProfile::Thin,
        qos,
        sync_state,
        interest: Some(InterestScope::SingleRoom(msg.room_id().to_owned())),
    };
    let mut extensions = Vec::with_capacity(4);
    meta.apply_to_extensions(&mut extensions)?;
    let frame = FrameV1 {
        major: SCHEMA_MAJOR,
        minor: 0,
        kind: FrameKind::Direct.wire(),
        flags: 0,
        sender,
        recipient: None,
        stream_id,
        sequence,
        timestamp_ms,
        extensions,
        payload,
    };
    let bytes = frame.encode()?;
    if bytes.len() > THIN_MAX_FRAME_BYTES {
        return Err(ThinCodecError::Oversized(bytes.len()));
    }
    Ok(bytes)
}

/// Decode and validate a `thin` [`FrameV1`], rejecting `> 1024` bytes before parsing.
pub fn decode_thin_frame(
    bytes: &[u8],
) -> Result<(FrameV1, FrameMetadata, ThinMessage), ThinCodecError> {
    if bytes.len() > THIN_MAX_FRAME_BYTES {
        return Err(ThinCodecError::Oversized(bytes.len()));
    }
    let frame = FrameV1::decode(bytes)?;
    if frame.major != SCHEMA_MAJOR {
        return Err(ThinCodecError::Invalid(
            "unsupported schema major".to_owned(),
        ));
    }
    if frame.minor != 0 {
        return Err(ThinCodecError::Invalid(
            "unsupported schema minor".to_owned(),
        ));
    }
    if frame.endpoint_kind()? != FrameKind::Direct {
        return Err(ThinCodecError::Invalid("thin frame must be Direct".to_owned()));
    }
    if frame.flags != 0 {
        return Err(ThinCodecError::Invalid("thin frame must have flags == 0".to_owned()));
    }
    let thin_limits = WireProfile::Thin.limits();
    if frame.extensions.len() > thin_limits.max_extensions {
        return Err(ThinCodecError::Invalid(
            "too many extensions for Thin profile".to_owned(),
        ));
    }
    let mut total_tlv_bytes = 0_usize;
    let mut prev_key: Option<u16> = None;
    for (key, value) in &frame.extensions {
        if !matches!(*key, EXT_WIRE_PROFILE..=EXT_INTEREST_SCOPE) {
            return Err(ThinCodecError::Invalid(format!(
                "unexpected extension TLV {key:#06x} on Thin frame"
            )));
        }
        if prev_key.is_some_and(|prev| *key <= prev) {
            return Err(ThinCodecError::Invalid(
                "Thin extension TLVs must be strictly sorted and unique".to_owned(),
            ));
        }
        prev_key = Some(*key);
        total_tlv_bytes = total_tlv_bytes.saturating_add(value.len());
    }
    if total_tlv_bytes > thin_limits.max_tlv_bytes {
        return Err(ThinCodecError::Invalid(format!(
            "total Thin TLV bytes {total_tlv_bytes} exceeds {}",
            thin_limits.max_tlv_bytes
        )));
    }
    let meta = FrameMetadata::from_frame(&frame)?
        .ok_or_else(|| ThinCodecError::Invalid("missing thin metadata TLVs".to_owned()))?;
    if meta.profile != WireProfile::Thin {
        return Err(ThinCodecError::Invalid("frame profile is not Thin".to_owned()));
    }
    if meta.qos == QosTier::BulkBackfill {
        return Err(ThinCodecError::Invalid(
            "thin frame forbids BulkBackfill QoS".to_owned(),
        ));
    }
    let (msg, rest) = postcard::take_from_bytes::<ThinMessage>(&frame.payload)
        .map_err(|err| ThinCodecError::Invalid(err.to_string()))?;
    if !rest.is_empty() {
        return Err(ThinCodecError::Trailing(rest.len()));
    }
    let reencoded =
        postcard::to_allocvec(&msg).map_err(|err| ThinCodecError::Invalid(err.to_string()))?;
    if reencoded != frame.payload {
        return Err(ThinCodecError::NonCanonical);
    }
    msg.validate()?;
    match &msg {
        ThinMessage::PresenceDelta { sync_state, .. }
        | ThinMessage::JournalHead { sync_state, .. }
            if SyncState::from_wire(*sync_state) != Some(meta.sync_state) =>
        {
            return Err(ThinCodecError::Invalid(
                "thin payload sync_state disagrees with SyncState TLV".to_owned(),
            ));
        }
        _ => {}
    }
    match &meta.interest {
        Some(InterestScope::SingleRoom(room_id)) if room_id == msg.room_id() => {}
        _ => {
            return Err(ThinCodecError::Invalid(
                "thin frame must carry matching SingleRoom interest TLV".to_owned(),
            ));
        }
    }
    Ok((frame, meta, msg))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn thin_frame_roundtrip_and_kind_labels() {
        let sender = [0x42_u8; 32];
        let msg = ThinMessage::JournalHead {
            room_id: "lobby".to_owned(),
            epoch: 3,
            head_seq: 99,
            sync_state: SyncState::Live.wire(),
        };
        assert_eq!(msg.kind_name(), "journal_head");
        assert!(!msg.is_display_strip());

        let encoded = encode_thin_frame(
            sender,
            1,
            7,
            1_700_000_000_000,
            QosTier::Interactive,
            SyncState::Live,
            &msg,
        )
        .unwrap();
        assert!(encoded.len() <= THIN_MAX_FRAME_BYTES);

        let (frame, meta, decoded) = decode_thin_frame(&encoded).unwrap();
        assert_eq!(frame.sender, sender);
        assert_eq!(meta.profile, WireProfile::Thin);
        assert_eq!(decoded, msg);
    }

    #[test]
    fn thin_codec_rejects_oversized_bulk_backfill_and_bad_strip_dims() {
        let sender = [0x11_u8; 32];
        let strip = ThinMessage::DisplayStrip {
            room_id: "lobby".to_owned(),
            frame_id: 1,
            strip_index: 0,
            strip_count: 1,
            y_offset: 0,
            width: 4,
            height: 2,
            rgb565_bytes: vec![0_u8; 10], // expected 4 * 2 * 2 = 16
        };
        assert_eq!(strip.kind_name(), "display_strip");
        assert!(strip.is_display_strip());
        let dim_err = strip.validate().unwrap_err();
        assert_eq!(dim_err.label(), "invalid");
        assert!(!dim_err.is_oversized());

        let head = ThinMessage::UnsubscribeRoom {
            room_id: "lobby".to_owned(),
        };
        let qos_err = encode_thin_frame(
            sender,
            0,
            0,
            0,
            QosTier::BulkBackfill,
            SyncState::Live,
            &head,
        )
        .unwrap_err();
        assert_eq!(qos_err.label(), "invalid");

        let too_big = vec![0_u8; THIN_MAX_FRAME_BYTES + 1];
        let size_err = decode_thin_frame(&too_big).unwrap_err();
        assert!(size_err.is_oversized());
        assert_eq!(size_err.label(), "oversized");
    }
}
