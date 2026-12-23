//! Negotiated client-profile protocol layered cleanly on [`FrameV1`]
//! (`S3.15`, `#27689`, `S3.20` interest scope, `S3.21` QoS tiers,
//! `S3.22` per-entity sync state).
//!
//! This module preserves [`FrameV1`]'s exact 11-field postcard layout,
//! [`FrameKind`] `0..=6` discriminants, `EXT_REPLY_ROUTE = 0x0010`, and
//! `MAX_FRAME_BYTES = 1 << 20` cap so every #5808 / ID-ENV/1 golden vector
//! stays byte-for-byte intact.
//!
//! Profile, QoS, sync-state, and interest-scope metadata live in reserved
//! non-colliding TLV extension keys (`0x0020..=0x0024`). Negotiation runs
//! inside [`FrameKind::CapabilityNegotiation`] (`kind = 0`) using canonical
//! postcard payloads with downgrade guards, nonce binding, and fail-closed
//! state transitions.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::wire_frame::{
    ErrorCode, FLAG_FRAGMENTED, FrameError, FrameKind, FrameV1, MAX_FRAME_BYTES, SCHEMA_MAJOR,
};

/// TLV key carrying the 1-byte [`WireProfile`] discriminant.
pub const EXT_WIRE_PROFILE: u16 = 0x0020;
/// TLV key carrying the 1-byte [`QosTier`] discriminant (`S3.21`).
pub const EXT_QOS_TIER: u16 = 0x0021;
/// TLV key carrying the 1-byte [`SyncState`] discriminant (`S3.22`).
pub const EXT_SYNC_STATE: u16 = 0x0022;
/// TLV key carrying a canonical postcard-encoded [`InterestScope`] (`S3.20`).
pub const EXT_INTEREST_SCOPE: u16 = 0x0023;
/// TLV key reserved for [`crate::server_profile::ChunkHeader`] (`S3.19`).
pub const EXT_CHUNK_META: u16 = 0x0024;

/// Maximum serialized size accepted for a capability negotiation payload
/// before decoding (fail-closed pre-parse bound).
pub const MAX_NEGOTIATION_PAYLOAD_BYTES: usize = 1024;

/// Maximum byte length of a room identifier inside [`InterestScope`].
pub const MAX_ROOM_ID_LEN: usize = 128;

/// Maximum UTF-8 byte length of a rejection reason string.
pub const MAX_REJECT_REASON_LEN: usize = 256;

/// Capability bit: frame carries `S3.21` QoS tier metadata.
pub const CAP_QOS_METADATA: u32 = 1 << 0;
/// Capability bit: frame carries `S3.22` sync state metadata.
pub const CAP_SYNC_STATE: u32 = 1 << 1;
/// Capability bit: frame carries `S3.20` interest scope metadata.
pub const CAP_INTEREST_SCOPE: u32 = 1 << 2;
/// Capability bit: client accepts full room replicas (`rich`/`server`).
pub const CAP_FULL_REPLICA: u32 = 1 << 3;
/// Capability bit: server may send adjacent room/cabinet prefetch hints (`rich`/`server`).
pub const CAP_PREFETCH_HINTS: u32 = 1 << 4;
/// Capability bit: multi-frame `FLAG_FRAGMENTED` chunk streams (`rich`/`server`).
pub const CAP_FRAGMENTED_BULK: u32 = 1 << 5;
/// Capability bit: streaming cursor pagination and backpressure (`server`).
pub const CAP_STREAMING_CURSORS: u32 = 1 << 6;
/// Capability bit: signed Ed25519 GPU work commits (`server`).
pub const CAP_GPU_COMMITS: u32 = 1 << 7;
/// Capability bit: R2/CDN HTTPS asset descriptors (`rich`/`server`).
pub const CAP_ASSET_DESCRIPTORS: u32 = 1 << 8;
/// Capability bit: bounded RGB565 display strip frames (`thin`+).
pub const CAP_THIN_DISPLAY_STRIP: u32 = 1 << 9;

/// Mask of all assigned capability bits; unknown bits are always stripped.
pub const CAP_KNOWN_MASK: u32 = (1 << 10) - 1;

/// Base capability mask shared by every profile.
const CAP_BASE: u32 = CAP_QOS_METADATA | CAP_SYNC_STATE | CAP_INTEREST_SCOPE;

/// Negotiated client spectrum profile (`S3.15`).
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum WireProfile {
    /// Microcontroller / constrained device (`<= 1 KiB` frames, single room).
    Thin = 0,
    /// Phone / typical browser or CLI client (`<= 64 KiB` frames).
    Standard = 1,
    /// High-end gaming / desktop client (`<= 256 KiB` frames, full replica, prefetch, assets).
    Rich = 2,
    /// Datacenter / headless cluster node (`<= 1 MiB` frames, bulk chunk streams, cursors, GPU commits).
    Server = 3,
}

impl WireProfile {
    /// Wire byte representation.
    #[must_use]
    pub const fn wire(self) -> u8 {
        self as u8
    }

    /// Decode a profile from its wire byte.
    #[must_use]
    pub const fn from_wire(value: u8) -> Option<Self> {
        Some(match value {
            0 => Self::Thin,
            1 => Self::Standard,
            2 => Self::Rich,
            3 => Self::Server,
            _ => return None,
        })
    }

    /// Resource and feature limits enforced on every frame of this profile.
    #[must_use]
    pub const fn limits(self) -> ProfileLimits {
        match self {
            Self::Thin => ProfileLimits {
                max_frame_bytes: 1024,
                max_rooms: 1,
                allow_fragmentation: false,
                allow_full_replica: false,
                allow_prefetch_hints: false,
                allow_bulk_stream: false,
                allow_gpu_commits: false,
                max_extensions: 6,
                max_tlv_bytes: 256,
            },
            Self::Standard => ProfileLimits {
                max_frame_bytes: 65_536,
                max_rooms: 16,
                allow_fragmentation: false,
                allow_full_replica: false,
                allow_prefetch_hints: false,
                allow_bulk_stream: false,
                allow_gpu_commits: false,
                max_extensions: 16,
                max_tlv_bytes: 4096,
            },
            Self::Rich => ProfileLimits {
                max_frame_bytes: 262_144,
                max_rooms: 64,
                allow_fragmentation: true,
                allow_full_replica: true,
                allow_prefetch_hints: true,
                allow_bulk_stream: false,
                allow_gpu_commits: false,
                max_extensions: 32,
                max_tlv_bytes: 16_384,
            },
            Self::Server => ProfileLimits {
                max_frame_bytes: MAX_FRAME_BYTES,
                max_rooms: 4096,
                allow_fragmentation: true,
                allow_full_replica: true,
                allow_prefetch_hints: true,
                allow_bulk_stream: true,
                allow_gpu_commits: true,
                max_extensions: 64,
                max_tlv_bytes: 65_536,
            },
        }
    }

    /// Maximum capability mask permitted for this profile.
    #[must_use]
    pub const fn capabilities_mask(self) -> u32 {
        match self {
            Self::Thin => CAP_BASE | CAP_THIN_DISPLAY_STRIP,
            Self::Standard => CAP_BASE | CAP_THIN_DISPLAY_STRIP,
            Self::Rich => {
                CAP_BASE
                    | CAP_THIN_DISPLAY_STRIP
                    | CAP_FULL_REPLICA
                    | CAP_PREFETCH_HINTS
                    | CAP_FRAGMENTED_BULK
                    | CAP_ASSET_DESCRIPTORS
            }
            Self::Server => CAP_KNOWN_MASK,
        }
    }
}

/// Hard per-profile wire limits enforced on encode and decode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProfileLimits {
    /// Maximum encoded [`FrameV1`] byte length (header + TLVs + payload).
    pub max_frame_bytes: usize,
    /// Maximum rooms permitted in an [`InterestScope`].
    pub max_rooms: usize,
    /// Whether `FLAG_FRAGMENTED` chunk frames are allowed.
    pub allow_fragmentation: bool,
    /// Whether full room replica snapshots/deltas are allowed.
    pub allow_full_replica: bool,
    /// Whether adjacent room/cabinet prefetch hints are allowed.
    pub allow_prefetch_hints: bool,
    /// Whether bulk streaming sync and cursors are allowed.
    pub allow_bulk_stream: bool,
    /// Whether signed GPU work commit messages are allowed.
    pub allow_gpu_commits: bool,
    /// Maximum TLV entries permitted in `FrameV1::extensions`.
    pub max_extensions: usize,
    /// Maximum byte length of any single TLV value.
    pub max_tlv_bytes: usize,
}

/// Quality-of-service tier on the wire (`S3.21`).
///
/// Lower [`Self::priority_rank`] values MUST be scheduled before higher values:
/// authoritative inputs > reliable state deltas > best-effort presence > bulk backfill.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum QosTier {
    /// 0: authoritative inputs, control, confirm/act.
    ControlCritical = 0,
    /// 1: reliable world state deltas and snapshots.
    StateReliable = 1,
    /// 2: best-effort presence and ambient updates.
    PresenceBestEffort = 2,
    /// 3: bulk backfill, historical cursors, and replay sync.
    BulkBackfill = 3,
}

impl QosTier {
    /// Wire byte representation.
    #[must_use]
    pub const fn wire(self) -> u8 {
        self as u8
    }

    /// Decode a QoS tier from its wire byte.
    #[must_use]
    pub const fn from_wire(value: u8) -> Option<Self> {
        Some(match value {
            0 => Self::ControlCritical,
            1 => Self::StateReliable,
            2 => Self::PresenceBestEffort,
            3 => Self::BulkBackfill,
            _ => return None,
        })
    }

    /// Dispatch priority rank (`0` is highest priority).
    #[must_use]
    pub const fn priority_rank(self) -> u8 {
        self as u8
    }
}

/// Per-entity synchronization state carried on the wire (`S3.22`).
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SyncState {
    /// 0: live authoritative state from the host.
    Live = 0,
    /// 1: stale cached state awaiting catch-up.
    Stale = 1,
    /// 2: locally authored while offline (rendered with `*` badge).
    OfflineAuthored = 2,
}

impl SyncState {
    /// Wire byte representation.
    #[must_use]
    pub const fn wire(self) -> u8 {
        self as u8
    }

    /// Decode a sync state from its wire byte.
    #[must_use]
    pub const fn from_wire(value: u8) -> Option<Self> {
        Some(match value {
            0 => Self::Live,
            1 => Self::Stale,
            2 => Self::OfflineAuthored,
            _ => return None,
        })
    }

    /// UI suffix badge corresponding to this sync state (`*` for offline-authored).
    #[must_use]
    pub const fn badge_suffix(self) -> &'static str {
        match self {
            Self::Live => "",
            Self::Stale => "~",
            Self::OfflineAuthored => "*",
        }
    }
}

/// Spatial/topic interest subscription scope on the wire (`S3.20`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum InterestScope {
    /// Single room subscription (required form for [`WireProfile::Thin`]).
    SingleRoom(String),
    /// Bounded set of rooms.
    Rooms(Vec<String>),
    /// Global interest across rooms (disallowed on [`WireProfile::Thin`]).
    Global,
}

impl InterestScope {
    /// Validate identifier hygiene and profile room limits.
    pub fn validate_for_profile(&self, profile: WireProfile) -> Result<(), NegotiationError> {
        let limits = profile.limits();
        match self {
            Self::SingleRoom(room_id) => validate_room_id(room_id),
            Self::Rooms(rooms) => {
                if profile == WireProfile::Thin {
                    return Err(NegotiationError::InterestViolation(
                        "thin profile permits only SingleRoom interest".to_owned(),
                    ));
                }
                if rooms.is_empty() {
                    return Err(NegotiationError::InterestViolation(
                        "Rooms interest scope must not be empty".to_owned(),
                    ));
                }
                if rooms.len() > limits.max_rooms {
                    return Err(NegotiationError::InterestViolation(format!(
                        "Rooms count {} exceeds profile limit {}",
                        rooms.len(),
                        limits.max_rooms
                    )));
                }
                for (i, room_id) in rooms.iter().enumerate() {
                    validate_room_id(room_id)?;
                    if rooms[..i].iter().any(|prev| prev == room_id) {
                        return Err(NegotiationError::InterestViolation(format!(
                            "duplicate room id `{room_id}` in InterestScope"
                        )));
                    }
                }
                Ok(())
            }
            Self::Global => {
                if profile == WireProfile::Thin {
                    return Err(NegotiationError::InterestViolation(
                        "thin profile forbids Global interest".to_owned(),
                    ));
                }
                Ok(())
            }
        }
    }

    /// Encode canonically via postcard.
    pub fn encode_canonical(&self) -> Result<Vec<u8>, NegotiationError> {
        postcard::to_allocvec(self).map_err(|err| NegotiationError::Malformed(err.to_string()))
    }

    /// Decode canonically via postcard (no trailing bytes, canonical re-encode check).
    pub fn decode_canonical(bytes: &[u8]) -> Result<Self, NegotiationError> {
        let (value, rest) = postcard::take_from_bytes::<Self>(bytes)
            .map_err(|err| NegotiationError::Malformed(err.to_string()))?;
        if !rest.is_empty() {
            return Err(NegotiationError::TrailingBytes(rest.len()));
        }
        let reencoded = value.encode_canonical()?;
        if reencoded != bytes {
            return Err(NegotiationError::NonCanonical);
        }
        Ok(value)
    }
}

/// Returns true if `ch` is an ASCII/Unicode control, BiDi override/isolate,
/// zero-width space, or BOM character forbidden in wire identifiers.
pub(crate) fn is_forbidden_id_char(ch: char) -> bool {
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

/// Validates a room identifier for bounded length and safe characters.
pub fn validate_room_id(room_id: &str) -> Result<(), NegotiationError> {
    if room_id.is_empty() {
        return Err(NegotiationError::InterestViolation(
            "room_id must not be empty".to_owned(),
        ));
    }
    if room_id.len() > MAX_ROOM_ID_LEN {
        return Err(NegotiationError::InterestViolation(format!(
            "room_id length {} exceeds {MAX_ROOM_ID_LEN}",
            room_id.len()
        )));
    }
    if room_id
        .chars()
        .any(|ch| is_forbidden_id_char(ch) || ch.is_whitespace())
    {
        return Err(NegotiationError::InterestViolation(
            "room_id must not contain control, BiDi, or whitespace characters".to_owned(),
        ));
    }
    Ok(())
}

/// Per-frame profile, QoS, sync-state, and interest metadata stored in TLVs `0x0020..=0x0023`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrameMetadata {
    /// Active wire profile for this frame.
    pub profile: WireProfile,
    /// QoS tier (`S3.21`).
    pub qos: QosTier,
    /// Per-entity sync state (`S3.22`).
    pub sync_state: SyncState,
    /// Optional spatial/topic interest scope (`S3.20`).
    pub interest: Option<InterestScope>,
}

impl FrameMetadata {
    /// Replace any existing profile metadata TLVs in `extensions` with canonical entries.
    /// Other TLVs (such as `EXT_REPLY_ROUTE = 0x0010` or `EXT_CHUNK_META = 0x0024`) are preserved.
    pub fn apply_to_extensions(
        &self,
        extensions: &mut Vec<(u16, Vec<u8>)>,
    ) -> Result<(), NegotiationError> {
        if let Some(interest) = &self.interest {
            interest.validate_for_profile(self.profile)?;
        }
        extensions.retain(|(key, _)| !matches!(*key, EXT_WIRE_PROFILE..=EXT_INTEREST_SCOPE));
        extensions.push((EXT_WIRE_PROFILE, vec![self.profile.wire()]));
        extensions.push((EXT_QOS_TIER, vec![self.qos.wire()]));
        extensions.push((EXT_SYNC_STATE, vec![self.sync_state.wire()]));
        if let Some(interest) = &self.interest {
            extensions.push((EXT_INTEREST_SCOPE, interest.encode_canonical()?));
        }
        Ok(())
    }

    /// Parse profile metadata TLVs from `frame`.
    ///
    /// Returns `Ok(None)` for legacy frames carrying none of `0x0020..=0x0023`.
    /// Returns `Err(...)` if any key is duplicated, partial, unknown, or non-canonical.
    pub fn from_frame(frame: &FrameV1) -> Result<Option<Self>, NegotiationError> {
        let profile_tlv = frame.extension(EXT_WIRE_PROFILE)?;
        let qos_tlv = frame.extension(EXT_QOS_TIER)?;
        let sync_tlv = frame.extension(EXT_SYNC_STATE)?;
        let interest_tlv = frame.extension(EXT_INTEREST_SCOPE)?;

        if profile_tlv.is_none()
            && qos_tlv.is_none()
            && sync_tlv.is_none()
            && interest_tlv.is_none()
        {
            return Ok(None);
        }

        let profile_bytes = profile_tlv.ok_or(NegotiationError::MissingProfileMetadata)?;
        let profile = parse_single_byte(profile_bytes, EXT_WIRE_PROFILE)
            .and_then(WireProfile::from_wire)
            .ok_or_else(|| NegotiationError::InvalidMetadata("invalid WireProfile TLV".to_owned()))?;

        let qos_bytes = qos_tlv.ok_or_else(|| {
            NegotiationError::InvalidMetadata("missing QosTier TLV alongside WireProfile".to_owned())
        })?;
        let qos = parse_single_byte(qos_bytes, EXT_QOS_TIER)
            .and_then(QosTier::from_wire)
            .ok_or_else(|| NegotiationError::InvalidMetadata("invalid QosTier TLV".to_owned()))?;

        let sync_bytes = sync_tlv.ok_or_else(|| {
            NegotiationError::InvalidMetadata("missing SyncState TLV alongside WireProfile".to_owned())
        })?;
        let sync_state = parse_single_byte(sync_bytes, EXT_SYNC_STATE)
            .and_then(SyncState::from_wire)
            .ok_or_else(|| NegotiationError::InvalidMetadata("invalid SyncState TLV".to_owned()))?;

        let interest = match interest_tlv {
            Some(bytes) => {
                let scope = InterestScope::decode_canonical(bytes)?;
                scope.validate_for_profile(profile)?;
                Some(scope)
            }
            None => None,
        };

        Ok(Some(Self {
            profile,
            qos,
            sync_state,
            interest,
        }))
    }
}

fn parse_single_byte(bytes: &[u8], _key: u16) -> Option<u8> {
    if bytes.len() == 1 {
        Some(bytes[0])
    } else {
        None
    }
}

/// Local profile-negotiation policy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NegotiationConfig {
    /// Highest minor schema version supported locally.
    pub schema_minor: u16,
    /// Minimum minor schema version accepted (downgrade floor).
    pub min_schema_minor: u16,
    /// Profiles offered (order does not affect highest-common selection).
    pub offered_profiles: Vec<WireProfile>,
    /// Lowest profile accepted (downgrade floor).
    pub required_min_profile: WireProfile,
    /// Requested/permitted capability bitmask.
    pub capabilities: u32,
    /// Maximum frame byte size acceptable locally.
    pub max_frame_bytes: u32,
    /// Minimum frame byte size acceptable locally (downgrade floor).
    pub min_frame_bytes: u32,
}

impl NegotiationConfig {
    /// Default configuration for a single preferred profile (with floor at that profile).
    #[must_use]
    pub fn for_profile(profile: WireProfile) -> Self {
        Self {
            schema_minor: 0,
            min_schema_minor: 0,
            offered_profiles: vec![profile],
            required_min_profile: profile,
            capabilities: profile.capabilities_mask(),
            max_frame_bytes: u32::try_from(profile.limits().max_frame_bytes)
                .unwrap_or(u32::MAX),
            min_frame_bytes: 256,
        }
    }

    /// Server configuration offering every v1 profile, accepting `Thin` and up.
    #[must_use]
    pub fn server_all_profiles() -> Self {
        Self {
            schema_minor: 0,
            min_schema_minor: 0,
            offered_profiles: vec![
                WireProfile::Thin,
                WireProfile::Standard,
                WireProfile::Rich,
                WireProfile::Server,
            ],
            required_min_profile: WireProfile::Thin,
            capabilities: CAP_KNOWN_MASK,
            max_frame_bytes: u32::try_from(MAX_FRAME_BYTES).unwrap_or(u32::MAX),
            min_frame_bytes: 256,
        }
    }

    /// Validate local configuration consistency before sending or accepting negotiation frames.
    pub fn validate(&self) -> Result<(), NegotiationError> {
        if self.min_schema_minor > self.schema_minor {
            return Err(NegotiationError::InvalidConfig(
                "min_schema_minor exceeds schema_minor".to_owned(),
            ));
        }
        if self.offered_profiles.is_empty() {
            return Err(NegotiationError::InvalidConfig(
                "offered_profiles must not be empty".to_owned(),
            ));
        }
        if self.offered_profiles.len() > 8 {
            return Err(NegotiationError::InvalidConfig(
                "offered_profiles exceeds bound of 8".to_owned(),
            ));
        }
        for (i, profile) in self.offered_profiles.iter().enumerate() {
            if self.offered_profiles[..i].contains(profile) {
                return Err(NegotiationError::InvalidConfig(
                    "offered_profiles contains duplicate entry".to_owned(),
                ));
            }
        }
        if !self
            .offered_profiles
            .iter()
            .any(|p| *p >= self.required_min_profile)
        {
            return Err(NegotiationError::InvalidConfig(
                "no offered profile satisfies required_min_profile".to_owned(),
            ));
        }
        if self.min_frame_bytes == 0 || self.min_frame_bytes > self.max_frame_bytes {
            return Err(NegotiationError::InvalidConfig(
                "invalid min_frame_bytes/max_frame_bytes range".to_owned(),
            ));
        }
        if usize::try_from(self.max_frame_bytes).unwrap_or(usize::MAX) > MAX_FRAME_BYTES {
            return Err(NegotiationError::InvalidConfig(
                "max_frame_bytes exceeds FrameV1 1 MiB cap".to_owned(),
            ));
        }
        Ok(())
    }
}

/// Client hello payload carried in `FrameKind::CapabilityNegotiation` (`kind = 0`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapabilityHello {
    /// Schema major version (must equal [`SCHEMA_MAJOR`]).
    pub schema_major: u16,
    /// Highest minor version offered.
    pub schema_minor: u16,
    /// Minimum minor version acceptable (downgrade guard).
    pub min_schema_minor: u16,
    /// Offered profiles.
    pub offered_profiles: Vec<WireProfile>,
    /// Minimum profile acceptable (downgrade guard).
    pub required_min_profile: WireProfile,
    /// Requested capability bitmask.
    pub capabilities: u32,
    /// Maximum frame byte size acceptable.
    pub max_frame_bytes: u32,
    /// Minimum frame byte size acceptable (downgrade guard).
    pub min_frame_bytes: u32,
    /// Fresh 128-bit handshake nonce echoed by the responder.
    pub nonce: [u8; 16],
}

/// Server accept payload carried in `FrameKind::CapabilityNegotiation` (`kind = 0`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapabilityAccept {
    /// Selected schema major (must equal [`SCHEMA_MAJOR`]).
    pub schema_major: u16,
    /// Selected schema minor.
    pub schema_minor: u16,
    /// Selected profile from the intersection.
    pub selected_profile: WireProfile,
    /// Granted capability bitmask (intersection of both peers and profile mask).
    pub capabilities: u32,
    /// Negotiated maximum frame bytes.
    pub max_frame_bytes: u32,
    /// Exact echo of the initiator's handshake nonce.
    pub nonce: [u8; 16],
}

/// Rejection payload carried in `FrameKind::CapabilityNegotiation` (`kind = 0`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapabilityReject {
    /// Selected/responded schema minor matching `FrameV1.minor`.
    pub schema_minor: u16,
    /// Wire error code byte (`ErrorCode as u8`).
    pub code: u8,
    /// Human-readable bounded rejection reason.
    pub reason: String,
    /// Exact echo of the initiator's handshake nonce (or zeroes if undecodable).
    pub nonce: [u8; 16],
}

/// Discriminated postcard payload inside `FrameKind::CapabilityNegotiation`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum NegotiationMessage {
    /// Client capability offer.
    Hello(CapabilityHello),
    /// Server selection response.
    Accept(CapabilityAccept),
    /// Server refusal response.
    Reject(CapabilityReject),
}

impl NegotiationMessage {
    /// Wrap this negotiation message in a canonical [`FrameV1`] (`kind = 0`).
    pub fn to_frame(
        &self,
        minor: u16,
        sender: [u8; 32],
        recipient: Option<[u8; 32]>,
        timestamp_ms: u64,
    ) -> Result<FrameV1, NegotiationError> {
        let payload =
            postcard::to_allocvec(self).map_err(|err| NegotiationError::Malformed(err.to_string()))?;
        if payload.len() > MAX_NEGOTIATION_PAYLOAD_BYTES {
            return Err(NegotiationError::OversizedNegotiation(payload.len()));
        }
        Ok(FrameV1 {
            major: SCHEMA_MAJOR,
            minor,
            kind: FrameKind::CapabilityNegotiation.wire(),
            flags: 0,
            sender,
            recipient,
            stream_id: 0,
            sequence: 0,
            timestamp_ms,
            extensions: Vec::new(),
            payload,
        })
    }

    /// Decode a negotiation payload from a [`FrameV1`] with strict pre-parse bounds
    /// and canonical re-encode checking.
    pub fn from_frame(frame: &FrameV1) -> Result<Self, NegotiationError> {
        if frame.major != SCHEMA_MAJOR {
            return Err(NegotiationError::MajorMismatch {
                expected: SCHEMA_MAJOR,
                got: frame.major,
            });
        }
        if frame.endpoint_kind()? != FrameKind::CapabilityNegotiation {
            return Err(NegotiationError::UnexpectedFrameKind(frame.kind));
        }
        if frame.flags != 0 {
            return Err(NegotiationError::Malformed(
                "negotiation frame must have flags == 0".to_owned(),
            ));
        }
        if !frame.extensions.is_empty() {
            return Err(NegotiationError::Malformed(
                "negotiation frame must not carry extension TLVs".to_owned(),
            ));
        }
        if frame.payload.len() > MAX_NEGOTIATION_PAYLOAD_BYTES {
            return Err(NegotiationError::OversizedNegotiation(frame.payload.len()));
        }
        let (msg, rest) = postcard::take_from_bytes::<Self>(&frame.payload)
            .map_err(|err| NegotiationError::Malformed(err.to_string()))?;
        if !rest.is_empty() {
            return Err(NegotiationError::TrailingBytes(rest.len()));
        }
        let reencoded =
            postcard::to_allocvec(&msg).map_err(|err| NegotiationError::Malformed(err.to_string()))?;
        if reencoded != frame.payload {
            return Err(NegotiationError::NonCanonical);
        }
        Ok(msg)
    }
}

/// Errors emitted during profile negotiation or negotiated-frame enforcement.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum NegotiationError {
    /// Underlying [`FrameV1`] encoding/decoding failure.
    #[error("frame error: {0}")]
    Frame(#[from] FrameError),
    /// Schema major version did not match [`SCHEMA_MAJOR`].
    #[error("schema major mismatch: expected {expected}, got {got}")]
    MajorMismatch {
        /// Locally expected schema major version.
        expected: u16,
        /// Remote peer's schema major version.
        got: u16,
    },
    /// No minor version satisfies both peers' downgrade floors.
    #[error("no common schema minor version")]
    NoCommonMinor,
    /// No profile exists in both peers' offered sets.
    #[error("no common wire profile")]
    NoCommonProfile,
    /// Peer attempted to downgrade below a required floor.
    #[error("downgrade refused: {0}")]
    DowngradeRefused(String),
    /// Nonce in `Accept` or `Reject` did not match the initiator's offer.
    #[error("negotiation nonce mismatch")]
    NonceMismatch,
    /// Capability negotiation frame arrived after session became active.
    #[error("duplicate or replayed capability negotiation")]
    DuplicateNegotiation,
    /// Data frame arrived before negotiation completed (and legacy mode is off or ineligible).
    #[error("frame received before capability negotiation completed")]
    NotNegotiated,
    /// Session is already rejected.
    #[error("session was rejected: {0}")]
    SessionRejected(String),
    /// Negotiation payload exceeded [`MAX_NEGOTIATION_PAYLOAD_BYTES`].
    #[error("negotiation payload of {0} bytes exceeds limit")]
    OversizedNegotiation(usize),
    /// Encoded or raw frame exceeded negotiated `max_frame_bytes`.
    #[error("frame of {actual} bytes exceeds negotiated limit {limit}")]
    FrameExceedsProfileLimit {
        /// Actual encoded or received frame size in bytes.
        actual: usize,
        /// Negotiated maximum frame size in bytes.
        limit: usize,
    },
    /// Unexpected `FrameKind` for this state or operation.
    #[error("unexpected frame kind {0}")]
    UnexpectedFrameKind(u16),
    /// Wrong role called an initiator-only or responder-only method.
    #[error("invalid session role for operation")]
    WrongRole,
    /// Peer granted capabilities outside request or profile mask.
    #[error("capability escalation refused")]
    CapabilityEscalation,
    /// Frame metadata profile disagreed with the negotiated session profile.
    #[error("frame profile {got:?} disagrees with negotiated profile {expected:?}")]
    ProfileMismatch {
        /// Negotiated session wire profile.
        expected: WireProfile,
        /// Wire profile declared on the frame.
        got: WireProfile,
    },
    /// Required profile metadata TLV was missing on a negotiated frame.
    #[error("missing profile metadata TLV")]
    MissingProfileMetadata,
    /// Invalid or partial profile/QoS/sync-state TLV.
    #[error("invalid metadata: {0}")]
    InvalidMetadata(String),
    /// `InterestScope` violated hygiene or profile bounds.
    #[error("interest scope violation: {0}")]
    InterestViolation(String),
    /// Feature flag (fragmentation, bulk QoS, etc.) disallowed by active profile.
    #[error("feature disallowed under profile {profile:?}: {feature}")]
    FeatureDisallowed {
        /// Negotiated wire profile.
        profile: WireProfile,
        /// Name of the disallowed feature.
        feature: &'static str,
    },
    /// TLV count or value size exceeded profile limits.
    #[error("extension limit exceeded: {0}")]
    ExtensionLimit(String),
    /// Trailing bytes remained after postcard decode.
    #[error("{0} trailing bytes after postcard payload")]
    TrailingBytes(usize),
    /// Postcard payload was not canonically encoded.
    #[error("postcard payload is not canonical")]
    NonCanonical,
    /// Malformed postcard payload.
    #[error("malformed negotiation payload: {0}")]
    Malformed(String),
    /// Invalid local negotiation config.
    #[error("invalid negotiation config: {0}")]
    InvalidConfig(String),
    /// Responder explicitly rejected the handshake.
    #[error("remote rejected negotiation (code {code:#04x}): {reason}")]
    RemoteRejected {
        /// Wire error code returned by the responder.
        code: u8,
        /// Human-readable rejection reason.
        reason: String,
    },
}

impl NegotiationError {
    /// Map this failure to a D2 wire [`ErrorCode`].
    #[must_use]
    pub const fn error_code(&self) -> ErrorCode {
        match self {
            Self::MajorMismatch { .. } => ErrorCode::UnsupportedVersion,
            Self::NoCommonMinor | Self::NoCommonProfile | Self::DowngradeRefused(_) => {
                ErrorCode::NoCommonVersion
            }
            Self::OversizedNegotiation(_) | Self::FrameExceedsProfileLimit { .. } => {
                ErrorCode::OversizedFrame
            }
            Self::UnexpectedFrameKind(_) => ErrorCode::UnknownType,
            Self::Frame(err) => err.code(),
            _ => ErrorCode::TruncatedFrame,
        }
    }
}

/// Active negotiated parameters enforced on every post-handshake frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NegotiatedSession {
    profile: WireProfile,
    schema_minor: u16,
    capabilities: u32,
    max_frame_bytes: u32,
    nonce: [u8; 16],
}

impl NegotiatedSession {
    /// Active negotiated profile.
    #[must_use]
    pub const fn profile(&self) -> WireProfile {
        self.profile
    }

    /// Negotiated schema minor version.
    #[must_use]
    pub const fn schema_minor(&self) -> u16 {
        self.schema_minor
    }

    /// Negotiated capability bitmask (always a subset of `profile.capabilities_mask()`).
    #[must_use]
    pub const fn capabilities(&self) -> u32 {
        self.capabilities
    }

    /// Negotiated maximum encoded frame size in bytes.
    #[must_use]
    pub const fn max_frame_bytes(&self) -> usize {
        self.max_frame_bytes as usize
    }

    /// Handshake nonce bound to this session.
    #[must_use]
    pub const fn nonce(&self) -> [u8; 16] {
        self.nonce
    }

    /// Whether a specific capability bit was negotiated.
    #[must_use]
    pub const fn has_capability(&self, bit: u32) -> bool {
        (self.capabilities & bit) == bit
    }

    /// Build, validate, and canonically encode a data frame under this session's profile.
    pub fn encode_frame(
        &self,
        kind: FrameKind,
        flags: u8,
        sender: [u8; 32],
        recipient: Option<[u8; 32]>,
        stream_id: u64,
        sequence: u64,
        timestamp_ms: u64,
        metadata: &FrameMetadata,
        mut extra_extensions: Vec<(u16, Vec<u8>)>,
        payload: Vec<u8>,
    ) -> Result<Vec<u8>, NegotiationError> {
        if kind == FrameKind::CapabilityNegotiation {
            return Err(NegotiationError::DuplicateNegotiation);
        }
        metadata.apply_to_extensions(&mut extra_extensions)?;
        let frame = FrameV1 {
            major: SCHEMA_MAJOR,
            minor: self.schema_minor,
            kind: kind.wire(),
            flags,
            sender,
            recipient,
            stream_id,
            sequence,
            timestamp_ms,
            extensions: extra_extensions,
            payload,
        };
        self.validate_frame(&frame)?;
        let encoded = frame.encode()?;
        if encoded.len() > self.max_frame_bytes() {
            return Err(NegotiationError::FrameExceedsProfileLimit {
                actual: encoded.len(),
                limit: self.max_frame_bytes(),
            });
        }
        Ok(encoded)
    }

    /// Bounded pre-parse decode followed by full profile, TLV, QoS, and interest validation.
    pub fn decode_frame(&self, bytes: &[u8]) -> Result<(FrameV1, FrameMetadata), NegotiationError> {
        if bytes.len() > self.max_frame_bytes() {
            return Err(NegotiationError::FrameExceedsProfileLimit {
                actual: bytes.len(),
                limit: self.max_frame_bytes(),
            });
        }
        let frame = FrameV1::decode(bytes)?;
        let meta = self.validate_frame(&frame)?;
        Ok((frame, meta))
    }

    /// Validate an already-decoded [`FrameV1`] against this session's negotiated contract.
    pub fn validate_frame(&self, frame: &FrameV1) -> Result<FrameMetadata, NegotiationError> {
        if frame.major != SCHEMA_MAJOR {
            return Err(NegotiationError::MajorMismatch {
                expected: SCHEMA_MAJOR,
                got: frame.major,
            });
        }
        if frame.minor != self.schema_minor {
            return Err(NegotiationError::DowngradeRefused(format!(
                "frame minor {} disagrees with negotiated minor {}",
                frame.minor, self.schema_minor
            )));
        }
        if frame.endpoint_kind()? == FrameKind::CapabilityNegotiation {
            return Err(NegotiationError::DuplicateNegotiation);
        }
        let limits = self.profile.limits();
        if (frame.flags & FLAG_FRAGMENTED) != 0 && !limits.allow_fragmentation {
            return Err(NegotiationError::FeatureDisallowed {
                profile: self.profile,
                feature: "fragmentation",
            });
        }
        if self.profile == WireProfile::Thin && frame.flags != 0 {
            return Err(NegotiationError::FeatureDisallowed {
                profile: WireProfile::Thin,
                feature: "nonzero_flags",
            });
        }
        if frame.extensions.len() > limits.max_extensions {
            return Err(NegotiationError::ExtensionLimit(format!(
                "extension count {} exceeds limit {}",
                frame.extensions.len(),
                limits.max_extensions
            )));
        }
        let mut total_tlv_bytes = 0_usize;
        let mut prev_key: Option<u16> = None;
        for (i, (key, value)) in frame.extensions.iter().enumerate() {
            if *key == 0 {
                return Err(NegotiationError::Frame(FrameError::ReservedExtension));
            }
            if frame.extensions[..i].iter().any(|(prev, _)| prev == key) {
                return Err(NegotiationError::Frame(FrameError::Malformed(format!(
                    "extension {key:#06x} appears more than once"
                ))));
            }
            if self.profile == WireProfile::Thin && prev_key.is_some_and(|prev| *key < prev) {
                return Err(NegotiationError::InvalidMetadata(
                    "Thin extension TLVs must be strictly sorted and unique".to_owned(),
                ));
            }
            prev_key = Some(*key);
            if self.profile == WireProfile::Thin
                && !matches!(*key, EXT_WIRE_PROFILE..=EXT_INTEREST_SCOPE)
            {
                return Err(NegotiationError::FeatureDisallowed {
                    profile: WireProfile::Thin,
                    feature: "non_thin_extension_tlv",
                });
            }
            if value.len() > limits.max_tlv_bytes {
                return Err(NegotiationError::ExtensionLimit(format!(
                    "extension {key:#06x} value {} bytes exceeds limit {}",
                    value.len(),
                    limits.max_tlv_bytes
                )));
            }
            total_tlv_bytes = total_tlv_bytes.saturating_add(value.len());
        }
        if self.profile == WireProfile::Thin && total_tlv_bytes > limits.max_tlv_bytes {
            return Err(NegotiationError::ExtensionLimit(format!(
                "total Thin TLV bytes {total_tlv_bytes} exceeds limit {}",
                limits.max_tlv_bytes
            )));
        }
        let meta = FrameMetadata::from_frame(frame)?.ok_or(NegotiationError::MissingProfileMetadata)?;
        if meta.profile != self.profile {
            return Err(NegotiationError::ProfileMismatch {
                expected: self.profile,
                got: meta.profile,
            });
        }
        if meta.qos == QosTier::BulkBackfill && self.profile == WireProfile::Thin {
            return Err(NegotiationError::FeatureDisallowed {
                profile: self.profile,
                feature: "bulk_backfill_qos",
            });
        }
        if self.profile == WireProfile::Thin {
            match &meta.interest {
                Some(scope @ InterestScope::SingleRoom(_)) => {
                    scope.validate_for_profile(WireProfile::Thin)?;
                }
                _ => {
                    return Err(NegotiationError::InterestViolation(
                        "thin profile requires SingleRoom InterestScope TLV".to_owned(),
                    ));
                }
            }
        } else if let Some(interest) = &meta.interest {
            interest.validate_for_profile(self.profile)?;
        }
        Ok(meta)
    }
}

/// Role played by a [`ProfileSession`] endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionRole {
    /// Initiates negotiation by sending [`CapabilityHello`].
    Initiator,
    /// Responds to [`CapabilityHello`] with [`CapabilityAccept`] or [`CapabilityReject`].
    Responder,
}

/// Current state of a [`ProfileSession`] state machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionState {
    /// Waiting for handshake completion.
    Negotiating,
    /// Handshake succeeded; negotiated parameters are active and immutable.
    Active(NegotiatedSession),
    /// Handshake failed closed.
    Rejected(NegotiationError),
}

/// Outcome of validating a received data frame against [`ProfileSession`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReceivedFrame {
    /// Frame validated under the active negotiated session.
    Negotiated {
        /// Validated outer frame.
        frame: FrameV1,
        /// Parsed profile/QoS/sync/interest metadata.
        metadata: FrameMetadata,
    },
    /// Legacy v1 frame without profile TLVs accepted under explicit `allow_legacy_v1`
    /// mode as [`WireProfile::Standard`] (never escalated).
    LegacyStandard {
        /// Validated outer frame.
        frame: FrameV1,
    },
}

/// Fail-closed state machine managing capability negotiation and post-handshake frames.
#[derive(Debug, Clone)]
pub struct ProfileSession {
    role: SessionRole,
    config: NegotiationConfig,
    allow_legacy_v1: bool,
    pending_nonce: Option<[u8; 16]>,
    state: SessionState,
}

impl ProfileSession {
    /// Create a new session in [`SessionState::Negotiating`].
    pub fn new(
        role: SessionRole,
        config: NegotiationConfig,
        allow_legacy_v1: bool,
    ) -> Result<Self, NegotiationError> {
        config.validate()?;
        Ok(Self {
            role,
            config,
            allow_legacy_v1,
            pending_nonce: None,
            state: SessionState::Negotiating,
        })
    }

    /// Inspect current session state.
    #[must_use]
    pub const fn state(&self) -> &SessionState {
        &self.state
    }

    /// Return the active negotiated session, if active.
    #[must_use]
    pub const fn active(&self) -> Option<&NegotiatedSession> {
        match &self.state {
            SessionState::Active(session) => Some(session),
            SessionState::Negotiating | SessionState::Rejected(_) => None,
        }
    }

    /// Initiator: build the opening [`CapabilityHello`] frame and bind `nonce`.
    pub fn start_hello(
        &mut self,
        sender: [u8; 32],
        recipient: Option<[u8; 32]>,
        timestamp_ms: u64,
        nonce: [u8; 16],
    ) -> Result<FrameV1, NegotiationError> {
        if self.role != SessionRole::Initiator {
            return Err(NegotiationError::WrongRole);
        }
        self.ensure_negotiating()?;
        if self.pending_nonce.is_some() {
            return Err(NegotiationError::DuplicateNegotiation);
        }
        self.pending_nonce = Some(nonce);
        let msg = NegotiationMessage::Hello(CapabilityHello {
            schema_major: SCHEMA_MAJOR,
            schema_minor: self.config.schema_minor,
            min_schema_minor: self.config.min_schema_minor,
            offered_profiles: self.config.offered_profiles.clone(),
            required_min_profile: self.config.required_min_profile,
            capabilities: self.config.capabilities & CAP_KNOWN_MASK,
            max_frame_bytes: self.config.max_frame_bytes,
            min_frame_bytes: self.config.min_frame_bytes,
            nonce,
        });
        msg.to_frame(self.config.schema_minor, sender, recipient, timestamp_ms)
    }

    /// Responder: validate an encoded `Hello` frame bytes, negotiate the highest common
    /// profile meeting both downgrade floors, and return `(session, accept_frame)`.
    ///
    /// On failure, transitions to [`SessionState::Rejected`] and returns the error.
    pub fn accept_hello_bytes(
        &mut self,
        bytes: &[u8],
        sender: [u8; 32],
        recipient: Option<[u8; 32]>,
        timestamp_ms: u64,
    ) -> Result<(NegotiatedSession, FrameV1), NegotiationError> {
        if self.role != SessionRole::Responder {
            return Err(NegotiationError::WrongRole);
        }
        self.ensure_negotiating()?;
        if bytes.len() > MAX_NEGOTIATION_PAYLOAD_BYTES + 256 {
            let err = NegotiationError::OversizedNegotiation(bytes.len());
            self.state = SessionState::Rejected(err.clone());
            return Err(err);
        }
        let frame = match FrameV1::decode(bytes) {
            Ok(frame) => frame,
            Err(err) => {
                let nerr = NegotiationError::Frame(err);
                self.state = SessionState::Rejected(nerr.clone());
                return Err(nerr);
            }
        };
        self.accept_hello_frame(&frame, sender, recipient, timestamp_ms)
    }

    /// Responder: validate a decoded `Hello` [`FrameV1`] and emit [`CapabilityAccept`].
    pub fn accept_hello_frame(
        &mut self,
        frame: &FrameV1,
        sender: [u8; 32],
        recipient: Option<[u8; 32]>,
        timestamp_ms: u64,
    ) -> Result<(NegotiatedSession, FrameV1), NegotiationError> {
        if self.role != SessionRole::Responder {
            return Err(NegotiationError::WrongRole);
        }
        self.ensure_negotiating()?;
        let outcome = self.negotiate_from_frame(frame);
        match outcome {
            Ok(session) => {
                let accept = NegotiationMessage::Accept(CapabilityAccept {
                    schema_major: SCHEMA_MAJOR,
                    schema_minor: session.schema_minor,
                    selected_profile: session.profile,
                    capabilities: session.capabilities,
                    max_frame_bytes: session.max_frame_bytes,
                    nonce: session.nonce,
                })
                .to_frame(session.schema_minor, sender, recipient, timestamp_ms)?;
                self.state = SessionState::Active(session.clone());
                Ok((session, accept))
            }
            Err(err) => {
                self.state = SessionState::Rejected(err.clone());
                Err(err)
            }
        }
    }

    fn negotiate_from_frame(&self, frame: &FrameV1) -> Result<NegotiatedSession, NegotiationError> {
        let msg = NegotiationMessage::from_frame(frame)?;
        let NegotiationMessage::Hello(hello) = msg else {
            return Err(NegotiationError::Malformed(
                "expected CapabilityHello".to_owned(),
            ));
        };
        if hello.schema_major != SCHEMA_MAJOR {
            return Err(NegotiationError::MajorMismatch {
                expected: SCHEMA_MAJOR,
                got: hello.schema_major,
            });
        }
        if frame.minor != hello.schema_minor {
            return Err(NegotiationError::Malformed(
                "frame minor disagrees with CapabilityHello schema_minor".to_owned(),
            ));
        }
        if hello.min_schema_minor > hello.schema_minor {
            return Err(NegotiationError::Malformed(
                "hello min_schema_minor exceeds schema_minor".to_owned(),
            ));
        }
        if hello.offered_profiles.is_empty() || hello.offered_profiles.len() > 8 {
            return Err(NegotiationError::Malformed(
                "hello offered_profiles out of bounds".to_owned(),
            ));
        }
        for (i, profile) in hello.offered_profiles.iter().enumerate() {
            if hello.offered_profiles[..i].contains(profile) {
                return Err(NegotiationError::Malformed(
                    "hello offered_profiles contains duplicates".to_owned(),
                ));
            }
        }
        if hello.min_frame_bytes == 0 || hello.min_frame_bytes > hello.max_frame_bytes {
            return Err(NegotiationError::Malformed(
                "hello frame byte range is invalid".to_owned(),
            ));
        }
        let selected_minor = hello.schema_minor.min(self.config.schema_minor);
        if selected_minor < hello.min_schema_minor || selected_minor < self.config.min_schema_minor
        {
            return Err(NegotiationError::NoCommonMinor);
        }

        let selected_profile = hello
            .offered_profiles
            .iter()
            .copied()
            .filter(|profile| self.config.offered_profiles.contains(profile))
            .max()
            .ok_or(NegotiationError::NoCommonProfile)?;

        if selected_profile < hello.required_min_profile
            || selected_profile < self.config.required_min_profile
        {
            return Err(NegotiationError::DowngradeRefused(format!(
                "highest common profile {selected_profile:?} is below required floor"
            )));
        }

        let profile_max =
            u32::try_from(selected_profile.limits().max_frame_bytes).unwrap_or(u32::MAX);
        let negotiated_max = hello
            .max_frame_bytes
            .min(self.config.max_frame_bytes)
            .min(profile_max);
        if negotiated_max < hello.min_frame_bytes || negotiated_max < self.config.min_frame_bytes {
            return Err(NegotiationError::DowngradeRefused(format!(
                "negotiated max_frame_bytes {negotiated_max} below required floor"
            )));
        }

        let capabilities = hello.capabilities
            & self.config.capabilities
            & selected_profile.capabilities_mask()
            & CAP_KNOWN_MASK;

        Ok(NegotiatedSession {
            profile: selected_profile,
            schema_minor: selected_minor,
            capabilities,
            max_frame_bytes: negotiated_max,
            nonce: hello.nonce,
        })
    }

    /// Initiator: validate an encoded `Accept` or `Reject` frame.
    pub fn handle_response_bytes(
        &mut self,
        bytes: &[u8],
    ) -> Result<NegotiatedSession, NegotiationError> {
        if self.role != SessionRole::Initiator {
            return Err(NegotiationError::WrongRole);
        }
        self.ensure_negotiating()?;
        if bytes.len() > MAX_NEGOTIATION_PAYLOAD_BYTES + 256 {
            let err = NegotiationError::OversizedNegotiation(bytes.len());
            self.state = SessionState::Rejected(err.clone());
            return Err(err);
        }
        let frame = match FrameV1::decode(bytes) {
            Ok(frame) => frame,
            Err(err) => {
                let nerr = NegotiationError::Frame(err);
                self.state = SessionState::Rejected(nerr.clone());
                return Err(nerr);
            }
        };
        self.handle_response_frame(&frame)
    }

    /// Initiator: validate a decoded `Accept` or `Reject` [`FrameV1`].
    pub fn handle_response_frame(
        &mut self,
        frame: &FrameV1,
    ) -> Result<NegotiatedSession, NegotiationError> {
        if self.role != SessionRole::Initiator {
            return Err(NegotiationError::WrongRole);
        }
        self.ensure_negotiating()?;
        let expected_nonce = self.pending_nonce.ok_or(NegotiationError::NotNegotiated)?;
        let result = self.validate_accept_frame(frame, expected_nonce);
        match result {
            Ok(session) => {
                self.state = SessionState::Active(session.clone());
                Ok(session)
            }
            Err(err) => {
                self.state = SessionState::Rejected(err.clone());
                Err(err)
            }
        }
    }

    fn validate_accept_frame(
        &self,
        frame: &FrameV1,
        expected_nonce: [u8; 16],
    ) -> Result<NegotiatedSession, NegotiationError> {
        match NegotiationMessage::from_frame(frame)? {
            NegotiationMessage::Accept(accept) => {
                if accept.nonce != expected_nonce {
                    return Err(NegotiationError::NonceMismatch);
                }
                if accept.schema_major != SCHEMA_MAJOR {
                    return Err(NegotiationError::MajorMismatch {
                        expected: SCHEMA_MAJOR,
                        got: accept.schema_major,
                    });
                }
                if frame.minor != accept.schema_minor {
                    return Err(NegotiationError::Malformed(
                        "frame minor disagrees with CapabilityAccept schema_minor".to_owned(),
                    ));
                }
                if accept.schema_minor < self.config.min_schema_minor
                    || accept.schema_minor > self.config.schema_minor
                {
                    return Err(NegotiationError::DowngradeRefused(format!(
                        "accepted minor {} outside [{}, {}]",
                        accept.schema_minor,
                        self.config.min_schema_minor,
                        self.config.schema_minor
                    )));
                }
                if !self.config.offered_profiles.contains(&accept.selected_profile) {
                    return Err(NegotiationError::NoCommonProfile);
                }
                if accept.selected_profile < self.config.required_min_profile {
                    return Err(NegotiationError::DowngradeRefused(format!(
                        "accepted profile {:?} below required {:?}",
                        accept.selected_profile, self.config.required_min_profile
                    )));
                }
                let allowed_max = self.config.max_frame_bytes.min(
                    u32::try_from(accept.selected_profile.limits().max_frame_bytes)
                        .unwrap_or(u32::MAX),
                );
                if accept.max_frame_bytes < self.config.min_frame_bytes
                    || accept.max_frame_bytes > allowed_max
                {
                    return Err(NegotiationError::DowngradeRefused(format!(
                        "accepted max_frame_bytes {} outside [{}, {allowed_max}]",
                        accept.max_frame_bytes, self.config.min_frame_bytes
                    )));
                }
                let allowed_caps = self.config.capabilities
                    & accept.selected_profile.capabilities_mask()
                    & CAP_KNOWN_MASK;
                if (accept.capabilities & !allowed_caps) != 0 {
                    return Err(NegotiationError::CapabilityEscalation);
                }
                Ok(NegotiatedSession {
                    profile: accept.selected_profile,
                    schema_minor: accept.schema_minor,
                    capabilities: accept.capabilities,
                    max_frame_bytes: accept.max_frame_bytes,
                    nonce: accept.nonce,
                })
            }
            NegotiationMessage::Reject(reject) => {
                if reject.nonce != expected_nonce {
                    return Err(NegotiationError::NonceMismatch);
                }
                if frame.minor != reject.schema_minor {
                    return Err(NegotiationError::Malformed(
                        "frame minor disagrees with CapabilityReject schema_minor".to_owned(),
                    ));
                }
                let bounded_reason = if reject.reason.len() > MAX_REJECT_REASON_LEN {
                    return Err(NegotiationError::Malformed(
                        "reject reason exceeds bound".to_owned(),
                    ));
                } else {
                    reject.reason
                };
                Err(NegotiationError::RemoteRejected {
                    code: reject.code,
                    reason: bounded_reason,
                })
            }
            NegotiationMessage::Hello(_) => Err(NegotiationError::Malformed(
                "initiator received unexpected CapabilityHello".to_owned(),
            )),
        }
    }

    /// Receive an inbound wire frame in any session state, failing closed when
    /// negotiation has not completed (unless `allow_legacy_v1` admits a metadata-free
    /// v1 frame strictly capped to [`WireProfile::Standard`]).
    pub fn receive_data_bytes(&self, bytes: &[u8]) -> Result<ReceivedFrame, NegotiationError> {
        match &self.state {
            SessionState::Active(session) => {
                let (frame, metadata) = session.decode_frame(bytes)?;
                Ok(ReceivedFrame::Negotiated { frame, metadata })
            }
            SessionState::Rejected(err) => Err(NegotiationError::SessionRejected(err.to_string())),
            SessionState::Negotiating => {
                if !self.allow_legacy_v1 {
                    return Err(NegotiationError::NotNegotiated);
                }
                let std_limit = WireProfile::Standard.limits().max_frame_bytes;
                if bytes.len() > std_limit {
                    return Err(NegotiationError::FrameExceedsProfileLimit {
                        actual: bytes.len(),
                        limit: std_limit,
                    });
                }
                let frame = FrameV1::decode(bytes)?;
                if frame.endpoint_kind()? == FrameKind::CapabilityNegotiation {
                    return Err(NegotiationError::UnexpectedFrameKind(frame.kind));
                }
                if (frame.flags & FLAG_FRAGMENTED) != 0 {
                    return Err(NegotiationError::FeatureDisallowed {
                        profile: WireProfile::Standard,
                        feature: "fragmentation",
                    });
                }
                if FrameMetadata::from_frame(&frame)?.is_some()
                    || frame.extension(EXT_CHUNK_META)?.is_some()
                {
                    // Never allow pre-negotiation profile escalation or chunk metadata via TLVs.
                    return Err(NegotiationError::NotNegotiated);
                }
                Ok(ReceivedFrame::LegacyStandard { frame })
            }
        }
    }

    fn ensure_negotiating(&self) -> Result<(), NegotiationError> {
        match &self.state {
            SessionState::Negotiating => Ok(()),
            SessionState::Active(_) => Err(NegotiationError::DuplicateNegotiation),
            SessionState::Rejected(err) => Err(NegotiationError::SessionRejected(err.to_string())),
        }
    }

    /// Build a canonical rejection frame for a failed negotiation attempt (`minor = 0`).
    pub fn build_reject_frame(
        err: &NegotiationError,
        nonce: [u8; 16],
        sender: [u8; 32],
        recipient: Option<[u8; 32]>,
        timestamp_ms: u64,
    ) -> Result<FrameV1, NegotiationError> {
        Self::build_reject_frame_with_minor(err, 0, nonce, sender, recipient, timestamp_ms)
    }

    /// Build a canonical rejection frame preserving `schema_minor` on both the
    /// outer [`FrameV1`] header and [`CapabilityReject`] payload.
    pub fn build_reject_frame_with_minor(
        err: &NegotiationError,
        schema_minor: u16,
        nonce: [u8; 16],
        sender: [u8; 32],
        recipient: Option<[u8; 32]>,
        timestamp_ms: u64,
    ) -> Result<FrameV1, NegotiationError> {
        let mut reason = err.to_string();
        if reason.len() > MAX_REJECT_REASON_LEN {
            let mut end = MAX_REJECT_REASON_LEN;
            while end > 0 && !reason.is_char_boundary(end) {
                end -= 1;
            }
            reason.truncate(end);
        }
        NegotiationMessage::Reject(CapabilityReject {
            schema_minor,
            code: err.error_code() as u8,
            reason,
            nonce,
        })
        .to_frame(schema_minor, sender, recipient, timestamp_ms)
    }
}
