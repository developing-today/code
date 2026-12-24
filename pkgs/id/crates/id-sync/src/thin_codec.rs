//! Canonical postcard wire payload codec for the [`WireProfile::Thin`]
//! microcontroller profile (`S3.16`, `#27689`, `#28004`).
//!
//! All thin wire types, constants, validation, and postcard-v1 encoding/decoding
//! live in the zero-dependency `#![no_std]` + `alloc` [`id_wire`] leaf crate so
//! `id-sync`, `id-hw-shell`, and `id-firmware` compile strictly one codec
//! implementation.

use thiserror::Error;

pub use id_wire::{
    ESP32_MAX_FRAME_RAM_STRIP_BYTES, THIN_MAX_DISPLAY_STRIP_BYTES, THIN_MAX_FRAME_BYTES,
    THIN_MAX_LABEL_BYTES, THIN_MAX_PRESENCE_ITEMS, THIN_MAX_RESUME_TOKEN_BYTES, ThinMessage,
};

use crate::profile_negotiation::{
    FrameMetadata, InterestScope, NegotiationError, QosTier, SyncState, WireProfile,
};
use crate::wire_frame::{FrameError, FrameKind, FrameV1};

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

fn map_wire_error(err: id_wire::ThinWireError) -> ThinCodecError {
    match err {
        id_wire::ThinWireError::Oversized(len) => ThinCodecError::Oversized(len),
        id_wire::ThinWireError::Truncated => ThinCodecError::Frame(FrameError::Truncated),
        id_wire::ThinWireError::Trailing(len) => ThinCodecError::Trailing(len),
        id_wire::ThinWireError::NonCanonical => ThinCodecError::NonCanonical,
        id_wire::ThinWireError::PresenceFull => {
            ThinCodecError::Invalid("presence list exceeds limit".to_owned())
        }
        // Preserve the diagnostic string asserted by A2-10 (`super_e2e_edge_pbt.rs`).
        id_wire::ThinWireError::Invalid("unknown ThinMessage variant") => {
            ThinCodecError::Invalid("Serde Deserialization Error".to_owned())
        }
        id_wire::ThinWireError::Invalid(msg) => ThinCodecError::Invalid(msg.to_owned()),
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
    let thin_qos = id_wire::ThinQos::from_wire(qos.wire()).ok_or_else(|| {
        ThinCodecError::Invalid("thin profile forbids BulkBackfill QoS".to_owned())
    })?;
    let thin_sync = id_wire::ThinSyncState::from_wire(sync_state.wire())
        .ok_or_else(|| ThinCodecError::Invalid("unknown sync_state byte".to_owned()))?;
    id_wire::encode_thin_frame_ref(
        sender,
        None,
        stream_id,
        sequence,
        timestamp_ms,
        thin_qos,
        thin_sync,
        msg,
    )
    .map_err(map_wire_error)
}

/// Decode and validate a `thin` [`FrameV1`], rejecting `> 1024` bytes before parsing.
pub fn decode_thin_frame(
    bytes: &[u8],
) -> Result<(FrameV1, FrameMetadata, ThinMessage), ThinCodecError> {
    let decoded = id_wire::decode_thin_frame(bytes).map_err(map_wire_error)?;
    let qos = QosTier::from_wire(decoded.qos.wire())
        .ok_or_else(|| ThinCodecError::Invalid("invalid QosTier TLV".to_owned()))?;
    let sync_state = SyncState::from_wire(decoded.sync_state.wire())
        .ok_or_else(|| ThinCodecError::Invalid("invalid SyncState TLV".to_owned()))?;
    let meta = FrameMetadata {
        profile: WireProfile::Thin,
        qos,
        sync_state,
        interest: Some(InterestScope::SingleRoom(
            decoded.message.room_id().to_owned(),
        )),
    };
    let mut extensions = Vec::with_capacity(4);
    meta.apply_to_extensions(&mut extensions)?;
    let mut payload = Vec::new();
    id_wire::encode_thin_message(&decoded.message, &mut payload);
    let frame = FrameV1 {
        major: id_wire::SCHEMA_MAJOR,
        minor: 0,
        kind: FrameKind::Direct.wire(),
        flags: 0,
        sender: decoded.sender,
        recipient: decoded.recipient,
        stream_id: decoded.stream_id,
        sequence: decoded.sequence,
        timestamp_ms: decoded.timestamp_ms,
        extensions,
        payload,
    };
    Ok((frame, meta, decoded.message))
}
