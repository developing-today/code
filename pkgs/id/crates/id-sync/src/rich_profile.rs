//! High-end gaming (`rich`) wire payloads (`S3.18`, `#27689`).
//!
//! Carries full room replica snapshots/deltas with 30–60 Hz interpolation
//! cadence validation, bounded adjacent room/cabinet prefetch hints, and
//! strictly validated HTTPS R2/CDN asset descriptors inside negotiated
//! [`FrameV1`] frames (`<= 256 KiB` for `rich`, `<= 1 MiB` for `server`).

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::profile_negotiation::{
    CAP_ASSET_DESCRIPTORS, CAP_FULL_REPLICA, CAP_PREFETCH_HINTS, FrameMetadata, InterestScope,
    NegotiatedSession, NegotiationError, QosTier, SyncState, WireProfile, is_forbidden_id_char,
    validate_room_id,
};
use crate::wire_frame::{FrameKind, FrameV1};

/// Minimum target interpolation cadence for the `rich` profile (Hz).
pub const RICH_MIN_HZ: u16 = 30;
/// Maximum target interpolation cadence for the `rich` profile (Hz).
pub const RICH_MAX_HZ: u16 = 60;
/// Maximum client-side extrapolation window in milliseconds.
pub const MAX_EXTRAPOLATION_MS: u16 = 500;
/// Maximum jitter buffer depth in rendered frames.
pub const MAX_JITTER_BUFFER_FRAMES: u8 = 16;

/// Maximum adjacent rooms inside one [`PrefetchHint`].
pub const MAX_PREFETCH_ROOMS: usize = 16;
/// Maximum cabinet identifiers inside one [`PrefetchHint`].
pub const MAX_PREFETCH_CABINETS: usize = 64;
/// Maximum byte length of a prefetch room/cabinet identifier.
pub const MAX_PREFETCH_ID_LEN: usize = 128;

/// Maximum URL length accepted in an [`AssetDescriptor`].
pub const MAX_ASSET_URL_LEN: usize = 512;
/// Maximum byte length of a single R2/CDN asset descriptor (`256 MiB`).
pub const MAX_ASSET_BYTES: u64 = 256 * 1024 * 1024;
/// Maximum byte length of a MIME content-type string.
pub const MAX_ASSET_CONTENT_TYPE_LEN: usize = 96;
/// Maximum replica payload bytes inside a single `rich` frame (leaving headroom
/// below `262_144` bytes for `FrameV1` header + metadata TLVs).
pub const RICH_MAX_PAYLOAD_BYTES: usize = 240 * 1024;

/// Validation and codec errors for the `rich` profile.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum RichProfileError {
    /// Underlying negotiation or frame validation error.
    #[error("negotiation error: {0}")]
    Negotiation(#[from] NegotiationError),
    /// Active profile lacks `rich` capabilities.
    #[error("profile {0:?} does not allow rich replica payloads")]
    ProfileDisallowed(WireProfile),
    /// Interpolation cadence violated the 30–60 Hz contract.
    #[error("invalid interpolation cadence: {0}")]
    InvalidCadence(String),
    /// Replica envelope invariant failed (sequence, digest, or size).
    #[error("invalid replica envelope: {0}")]
    InvalidReplica(String),
    /// Prefetch hint violated bounds, hygiene, or deduplication.
    #[error("invalid prefetch hint: {0}")]
    InvalidPrefetch(String),
    /// Asset descriptor URL, scheme, MIME type, or byte size was rejected.
    #[error("invalid asset descriptor: {0}")]
    InvalidAsset(String),
    /// Trailing bytes remained after postcard decode.
    #[error("{0} trailing bytes after RichMessage")]
    Trailing(usize),
    /// Postcard payload was not canonical.
    #[error("RichMessage is not canonically encoded")]
    NonCanonical,
    /// Malformed postcard payload.
    #[error("malformed rich payload: {0}")]
    Malformed(String),
}

/// Client-side interpolation cadence negotiated/advertised by `rich` replicas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct InterpolationCadence {
    /// Target client presentation rate in Hz (`30..=60`).
    pub target_hz: u16,
    /// Authoritative simulation tick rate in Hz (`> 0`).
    pub tick_rate_hz: u16,
    /// Maximum client extrapolation window in milliseconds (`<= 500`).
    pub max_extrapolation_ms: u16,
    /// Jitter buffer size in frames (`1..=16`).
    pub jitter_buffer_frames: u8,
}

impl InterpolationCadence {
    /// Validate that target cadence sits inside the `S3.18` `30..=60` Hz contract.
    pub fn validate(&self) -> Result<(), RichProfileError> {
        if !(RICH_MIN_HZ..=RICH_MAX_HZ).contains(&self.target_hz) {
            return Err(RichProfileError::InvalidCadence(format!(
                "target_hz {} outside {RICH_MIN_HZ}..={RICH_MAX_HZ}",
                self.target_hz
            )));
        }
        if self.tick_rate_hz == 0 {
            return Err(RichProfileError::InvalidCadence(
                "tick_rate_hz must be > 0".to_owned(),
            ));
        }
        if self.max_extrapolation_ms > MAX_EXTRAPOLATION_MS {
            return Err(RichProfileError::InvalidCadence(format!(
                "max_extrapolation_ms {} exceeds {MAX_EXTRAPOLATION_MS}",
                self.max_extrapolation_ms
            )));
        }
        if self.jitter_buffer_frames == 0 || self.jitter_buffer_frames > MAX_JITTER_BUFFER_FRAMES {
            return Err(RichProfileError::InvalidCadence(format!(
                "jitter_buffer_frames {} outside 1..={MAX_JITTER_BUFFER_FRAMES}",
                self.jitter_buffer_frames
            )));
        }
        Ok(())
    }

    /// Frame interval in milliseconds corresponding to `target_hz`.
    #[must_use]
    pub fn frame_interval_ms(&self) -> f64 {
        1000.0 / f64::from(self.target_hz)
    }
}

/// Full room replica snapshot or delta carried by the `rich` (or `server`) profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RichReplicaEnvelope {
    /// Room identifier.
    pub room_id: String,
    /// Room epoch (incrementing resets sequence lineage).
    pub epoch: u64,
    /// Base sequence this delta builds on (equal to `head_seq` or `0` for snapshots).
    pub base_seq: u64,
    /// Resulting durable sequence after applying this envelope.
    pub head_seq: u64,
    /// True for a complete snapshot; false for an incremental delta.
    pub is_snapshot: bool,
    /// Per-entity sync state wire value (`S3.22`).
    pub sync_state: u8,
    /// Interpolation cadence parameters.
    pub interpolation: InterpolationCadence,
    /// Number of entities represented in the replica state.
    pub entity_count: u32,
    /// Opaque deterministic replica bytes (e.g., Wasm state snapshot/delta).
    pub payload: Vec<u8>,
    /// BLAKE3 digest of `payload`.
    pub payload_blake3: [u8; 32],
}

impl RichReplicaEnvelope {
    /// Construct a validated envelope computing `payload_blake3` automatically.
    pub fn new(
        room_id: String,
        epoch: u64,
        base_seq: u64,
        head_seq: u64,
        is_snapshot: bool,
        sync_state: SyncState,
        interpolation: InterpolationCadence,
        entity_count: u32,
        payload: Vec<u8>,
    ) -> Result<Self, RichProfileError> {
        let payload_blake3: [u8; 32] = *blake3::hash(&payload).as_bytes();
        let env = Self {
            room_id,
            epoch,
            base_seq,
            head_seq,
            is_snapshot,
            sync_state: sync_state.wire(),
            interpolation,
            entity_count,
            payload,
            payload_blake3,
        };
        env.validate()?;
        Ok(env)
    }

    /// Decode `sync_state` into [`SyncState`].
    #[must_use]
    pub const fn sync_state_enum(&self) -> Option<SyncState> {
        SyncState::from_wire(self.sync_state)
    }

    /// Verify room ID, sequence ordering, cadence, sync state, byte bound, and BLAKE3 digest.
    pub fn validate(&self) -> Result<(), RichProfileError> {
        validate_room_id(&self.room_id)
            .map_err(|err| RichProfileError::InvalidReplica(err.to_string()))?;
        if self.head_seq < self.base_seq {
            return Err(RichProfileError::InvalidReplica(format!(
                "head_seq {} < base_seq {}",
                self.head_seq, self.base_seq
            )));
        }
        if SyncState::from_wire(self.sync_state).is_none() {
            return Err(RichProfileError::InvalidReplica(
                "invalid sync_state byte".to_owned(),
            ));
        }
        self.interpolation.validate()?;
        if self.payload.len() > RICH_MAX_PAYLOAD_BYTES {
            return Err(RichProfileError::InvalidReplica(format!(
                "payload {} bytes exceeds RICH_MAX_PAYLOAD_BYTES ({RICH_MAX_PAYLOAD_BYTES})",
                self.payload.len()
            )));
        }
        let actual: [u8; 32] = *blake3::hash(&self.payload).as_bytes();
        if actual != self.payload_blake3 {
            return Err(RichProfileError::InvalidReplica(
                "payload BLAKE3 digest mismatch".to_owned(),
            ));
        }
        Ok(())
    }
}

/// Hint instructing a `rich` client to prefetch adjacent rooms or warehouse cabinets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrefetchHint {
    /// Adjacent room IDs (bounded, unique).
    pub room_ids: Vec<String>,
    /// Adjacent cabinet IDs (bounded, unique).
    pub cabinet_ids: Vec<String>,
    /// Higher value = higher prefetch urgency.
    pub priority: u8,
}

impl PrefetchHint {
    /// Validate bounds, identifier hygiene, and uniqueness.
    pub fn validate(&self) -> Result<(), RichProfileError> {
        if self.room_ids.len() > MAX_PREFETCH_ROOMS {
            return Err(RichProfileError::InvalidPrefetch(format!(
                "room_ids count {} exceeds {MAX_PREFETCH_ROOMS}",
                self.room_ids.len()
            )));
        }
        if self.cabinet_ids.len() > MAX_PREFETCH_CABINETS {
            return Err(RichProfileError::InvalidPrefetch(format!(
                "cabinet_ids count {} exceeds {MAX_PREFETCH_CABINETS}",
                self.cabinet_ids.len()
            )));
        }
        validate_unique_ids(&self.room_ids, "room_id")?;
        validate_unique_ids(&self.cabinet_ids, "cabinet_id")?;
        Ok(())
    }
}

fn validate_unique_ids(ids: &[String], field: &str) -> Result<(), RichProfileError> {
    for (i, id) in ids.iter().enumerate() {
        if id.is_empty() || id.len() > MAX_PREFETCH_ID_LEN {
            return Err(RichProfileError::InvalidPrefetch(format!(
                "{field} length {} outside 1..={MAX_PREFETCH_ID_LEN}",
                id.len()
            )));
        }
        if id
            .chars()
            .any(|ch| is_forbidden_id_char(ch) || ch.is_whitespace())
        {
            return Err(RichProfileError::InvalidPrefetch(format!(
                "{field} contains control, BiDi, or whitespace characters"
            )));
        }
        if ids[..i].iter().any(|prev| prev == id) {
            return Err(RichProfileError::InvalidPrefetch(format!(
                "duplicate {field} `{id}`"
            )));
        }
    }
    Ok(())
}

/// Content-addressed R2/CDN asset descriptor streamed out-of-band by `rich` clients.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssetDescriptor {
    /// Logical asset identifier.
    pub asset_id: String,
    /// Expected BLAKE3 digest of the downloaded asset bytes.
    pub blake3_digest: [u8; 32],
    /// Strict `https://` download URL (no userinfo, no control/BiDi/whitespace chars).
    pub url: String,
    /// Expected asset length in bytes (`1..=MAX_ASSET_BYTES`).
    pub byte_len: u64,
    /// ASCII MIME `type/subtype` without parameters or control characters.
    pub content_type: String,
    /// If true, `asset_id` must never change digest once cached.
    pub immutable: bool,
}

impl AssetDescriptor {
    /// Strictly validate scheme (`https://` only), host, URL hygiene, byte length, and MIME type.
    pub fn validate(&self) -> Result<(), RichProfileError> {
        if self.asset_id.is_empty() || self.asset_id.len() > MAX_PREFETCH_ID_LEN {
            return Err(RichProfileError::InvalidAsset(
                "asset_id length outside bounds".to_owned(),
            ));
        }
        if self
            .asset_id
            .chars()
            .any(|ch| is_forbidden_id_char(ch) || ch.is_whitespace())
        {
            return Err(RichProfileError::InvalidAsset(
                "asset_id contains control, BiDi, or whitespace characters".to_owned(),
            ));
        }
        if self.byte_len == 0 || self.byte_len > MAX_ASSET_BYTES {
            return Err(RichProfileError::InvalidAsset(format!(
                "byte_len {} outside 1..={MAX_ASSET_BYTES}",
                self.byte_len
            )));
        }
        validate_https_url(&self.url)?;
        validate_mime_type(&self.content_type)?;
        Ok(())
    }
}

fn validate_https_url(url: &str) -> Result<(), RichProfileError> {
    if url.len() > MAX_ASSET_URL_LEN {
        return Err(RichProfileError::InvalidAsset(format!(
            "url length {} exceeds {MAX_ASSET_URL_LEN}",
            url.len()
        )));
    }
    if url.chars().any(is_forbidden_url_char) {
        return Err(RichProfileError::InvalidAsset(
            "url contains whitespace, backslash, control, or BiDi/invisible character".to_owned(),
        ));
    }
    if has_forbidden_percent_escape(url) {
        return Err(RichProfileError::InvalidAsset(
            "url contains percent-encoded CR, LF, or NUL".to_owned(),
        ));
    }
    let Some(rest) = url.strip_prefix("https://") else {
        return Err(RichProfileError::InvalidAsset(
            "asset url must use https:// scheme".to_owned(),
        ));
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() {
        return Err(RichProfileError::InvalidAsset(
            "asset url is missing host".to_owned(),
        ));
    }
    if authority.contains('@') {
        return Err(RichProfileError::InvalidAsset(
            "asset url must not contain userinfo".to_owned(),
        ));
    }
    if authority.contains('%') {
        return Err(RichProfileError::InvalidAsset(
            "asset url authority must not contain percent-encoding".to_owned(),
        ));
    }
    let host = if authority.starts_with('[') {
        // Bracketed IPv6 literal
        let Some(end) = authority.find(']') else {
            return Err(RichProfileError::InvalidAsset(
                "malformed IPv6 host".to_owned(),
            ));
        };
        let suffix = &authority[end + 1..];
        if !suffix.is_empty() {
            validate_port(suffix)?;
        }
        let ipv6 = &authority[1..end];
        if ipv6.parse::<std::net::Ipv6Addr>().is_err() {
            return Err(RichProfileError::InvalidAsset(
                "invalid IPv6 literal host".to_owned(),
            ));
        }
        ipv6
    } else if let Some((host, port_suffix)) = authority.split_once(':') {
        validate_port_digits(port_suffix)?;
        validate_dns_or_ipv4_host(host)?;
        host
    } else {
        validate_dns_or_ipv4_host(authority)?;
        authority
    };
    if host.is_empty() {
        return Err(RichProfileError::InvalidAsset(
            "asset url host is empty".to_owned(),
        ));
    }
    Ok(())
}

fn validate_dns_or_ipv4_host(host: &str) -> Result<(), RichProfileError> {
    if host.is_empty() {
        return Err(RichProfileError::InvalidAsset(
            "asset url host is empty".to_owned(),
        ));
    }
    if host.bytes().all(|b| b == b'.') || host.starts_with('.') || host.contains("..") {
        return Err(RichProfileError::InvalidAsset(
            "asset url host is dot-only or has empty label".to_owned(),
        ));
    }
    Ok(())
}

fn validate_port(suffix: &str) -> Result<(), RichProfileError> {
    let Some(digits) = suffix.strip_prefix(':') else {
        return Err(RichProfileError::InvalidAsset(
            "malformed IPv6 authority suffix".to_owned(),
        ));
    };
    validate_port_digits(digits)
}

fn validate_port_digits(digits: &str) -> Result<(), RichProfileError> {
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(RichProfileError::InvalidAsset(
            "malformed url port".to_owned(),
        ));
    }
    if digits.starts_with('0') {
        return Err(RichProfileError::InvalidAsset(
            "url port must be non-zero without leading zeros".to_owned(),
        ));
    }
    let _port: u16 = digits
        .parse()
        .map_err(|_| RichProfileError::InvalidAsset("invalid url port".to_owned()))?;
    Ok(())
}

fn has_forbidden_percent_escape(url: &str) -> bool {
    let bytes = url.as_bytes();
    for i in 0..bytes.len() {
        if bytes[i] != b'%' {
            continue;
        }
        // Unwrap single or multi-level `%25` encoding layers (e.g. `%250d`, `%250a`, `%2500`).
        let mut j = i + 1;
        while j + 2 <= bytes.len() && bytes[j] == b'2' && bytes[j + 1] == b'5' {
            j += 2;
        }
        if j + 2 <= bytes.len() {
            let h1 = bytes[j].to_ascii_lowercase();
            let h2 = bytes[j + 1].to_ascii_lowercase();
            if h1 == b'0' && matches!(h2, b'0' | b'a' | b'd') {
                return true;
            }
        }
    }
    false
}

fn is_forbidden_url_char(ch: char) -> bool {
    ch == '\\' || is_forbidden_id_char(ch) || ch.is_whitespace()
}

fn validate_mime_type(mime: &str) -> Result<(), RichProfileError> {
    if mime.is_empty() || mime.len() > MAX_ASSET_CONTENT_TYPE_LEN {
        return Err(RichProfileError::InvalidAsset(
            "content_type length outside bounds".to_owned(),
        ));
    }
    let Some((ty, sub)) = mime.split_once('/') else {
        return Err(RichProfileError::InvalidAsset(
            "content_type must be type/subtype".to_owned(),
        ));
    };
    if sub.contains('/') || !is_mime_token(ty) || !is_mime_token(sub) {
        return Err(RichProfileError::InvalidAsset(
            "invalid MIME type/subtype token".to_owned(),
        ));
    }
    Ok(())
}

fn is_mime_token(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'+' | b'_'))
}

/// Discriminated postcard payload for `rich` / `server` frames.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum RichMessage {
    /// Full room replica snapshot or delta.
    Replica(RichReplicaEnvelope),
    /// Adjacent room/cabinet prefetch hint.
    Prefetch(PrefetchHint),
    /// Content-addressed R2/CDN asset descriptor.
    Asset(AssetDescriptor),
}

impl RichMessage {
    /// Validate inner message invariants.
    pub fn validate(&self) -> Result<(), RichProfileError> {
        match self {
            Self::Replica(env) => env.validate(),
            Self::Prefetch(hint) => hint.validate(),
            Self::Asset(asset) => asset.validate(),
        }
    }
}

fn required_capability(msg: &RichMessage) -> (u32, &'static str) {
    match msg {
        RichMessage::Replica(_) => (CAP_FULL_REPLICA, "full_replica"),
        RichMessage::Prefetch(_) => (CAP_PREFETCH_HINTS, "prefetch_hints"),
        RichMessage::Asset(_) => (CAP_ASSET_DESCRIPTORS, "asset_descriptors"),
    }
}

/// Encode a [`RichMessage`] into a negotiated [`FrameV1`] (`Rich` or `Server` only).
pub fn encode_rich_frame(
    session: &NegotiatedSession,
    sender: [u8; 32],
    recipient: Option<[u8; 32]>,
    stream_id: u64,
    sequence: u64,
    timestamp_ms: u64,
    qos: QosTier,
    sync_state: SyncState,
    interest: Option<InterestScope>,
    msg: &RichMessage,
) -> Result<Vec<u8>, RichProfileError> {
    if session.profile() < WireProfile::Rich {
        return Err(RichProfileError::ProfileDisallowed(session.profile()));
    }
    let (cap, feature) = required_capability(msg);
    if !session.has_capability(cap) {
        return Err(RichProfileError::Negotiation(
            NegotiationError::FeatureDisallowed {
                profile: session.profile(),
                feature,
            },
        ));
    }
    msg.validate()?;
    let payload =
        postcard::to_allocvec(msg).map_err(|err| RichProfileError::Malformed(err.to_string()))?;
    let meta = FrameMetadata {
        profile: session.profile(),
        qos,
        sync_state,
        interest,
    };
    session
        .encode_frame(
            FrameKind::Direct,
            0,
            sender,
            recipient,
            stream_id,
            sequence,
            timestamp_ms,
            &meta,
            Vec::new(),
            payload,
        )
        .map_err(RichProfileError::Negotiation)
}

/// Decode and validate a [`RichMessage`] from negotiated wire bytes.
pub fn decode_rich_frame(
    session: &NegotiatedSession,
    bytes: &[u8],
) -> Result<(FrameV1, FrameMetadata, RichMessage), RichProfileError> {
    if session.profile() < WireProfile::Rich {
        return Err(RichProfileError::ProfileDisallowed(session.profile()));
    }
    let (frame, meta) = session.decode_frame(bytes)?;
    if frame.flags != 0 {
        return Err(RichProfileError::InvalidReplica(
            "rich frame must have flags == 0".to_owned(),
        ));
    }
    let (msg, rest) = postcard::take_from_bytes::<RichMessage>(&frame.payload)
        .map_err(|err| RichProfileError::Malformed(err.to_string()))?;
    if !rest.is_empty() {
        return Err(RichProfileError::Trailing(rest.len()));
    }
    let reencoded =
        postcard::to_allocvec(&msg).map_err(|err| RichProfileError::Malformed(err.to_string()))?;
    if reencoded != frame.payload {
        return Err(RichProfileError::NonCanonical);
    }
    let (cap, feature) = required_capability(&msg);
    if !session.has_capability(cap) {
        return Err(RichProfileError::Negotiation(
            NegotiationError::FeatureDisallowed {
                profile: session.profile(),
                feature,
            },
        ));
    }
    msg.validate()?;
    Ok((frame, meta, msg))
}
