//! `id.postcard.v1` profile negotiation and TLV enforcement for [`super::world_ws`].
//!
//! Layers [`id_sync::profile_negotiation::ProfileSession`] and
//! [`id_sync::server_profile::ChunkReassembler`] onto the world WebSocket
//! carrier without altering `id.v1` or the unnegotiated legacy-v1 fallback
//! (strictly capped to [`WireProfile::Standard`]).

use id_sync::profile_negotiation::{
    EXT_CHUNK_META, FrameMetadata, InterestScope, NegotiationConfig, NegotiationError,
    NegotiationMessage, ProfileSession, QosTier, ReceivedFrame, SessionRole, SyncState,
    WireProfile,
};
use id_sync::server_profile::{ChunkHeader, ChunkReassembler, ReassemblerLimits};
use id_sync::wire_frame::{
    FLAG_FRAGMENTED, FrameError, FrameKind, FrameV1, MAX_FRAME_BYTES, SCHEMA_MAJOR,
};
use id_worlds::world_session::Inbound;

/// One logical stream is carried by each `id.postcard.v1` WebSocket.
pub const POSTCARD_STREAM_ID: u64 = 1;

/// Conservative per-WebSocket chunk reassembly limits for `Rich`/`Server` streams.
const WS_REASSEMBLER_LIMITS: ReassemblerLimits = ReassemblerLimits {
    max_concurrent_streams: 4,
    max_single_stream_bytes: 2 * 1024 * 1024,
    max_chunks_per_stream: 64,
    max_total_buffered_bytes: 4 * 1024 * 1024,
    stream_timeout_ms: 30_000,
};

/// Typed reason why an inbound `id.postcard.v1` frame was rejected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PostcardRejectReason {
    /// Outer `FrameV1` or payload exceeded the active profile's size limit.
    Oversized,
    /// Malformed or non-canonical `FrameV1`.
    Frame(String),
    /// Negotiation or profile/TLV rule violation.
    Negotiation(String),
    /// Invalid `EXT_CHUNK_META` (`0x0024`) header or chunk reassembly violation.
    Chunk(String),
    /// Legacy-v1 fallback rule violated (e.g. non-zero flags or unnegotiated TLVs).
    LegacyDisallowed(String),
    /// Unsupported frame kind or flag bits.
    UnsupportedKindOrFlags,
}

/// Outcome of processing one binary message on an `id.postcard.v1` WebSocket.
#[derive(Debug)]
pub enum PostcardInboundOutcome {
    /// Handshake frame handled; send these encoded canonical `FrameV1` bytes
    /// directly on the WebSocket (`CapabilityAccept` or `CapabilityReject`).
    DirectReply(Vec<u8>),
    /// Validated data frame ready for the world session driver.
    Data {
        /// Decoded inbound unit (`Text`, `Oversized`, or `Unsupported`).
        inbound: Inbound,
        /// Reply endpoint ID from `FrameV1.sender`.
        sender: [u8; 32],
        /// Parsed metadata TLVs (`0x0020..=0x0023`); `None` for legacy-v1 fallback.
        metadata: Option<FrameMetadata>,
        /// Parsed and validated `EXT_CHUNK_META` (`0x0024`) header, when present.
        chunk_meta: Option<ChunkHeader>,
    },
    /// Valid intermediate chunk buffered by the reassembler; await remaining chunks.
    ChunkBuffered {
        /// Validated chunk metadata for observability and accounting.
        chunk_meta: ChunkHeader,
        /// Reply endpoint ID from `FrameV1.sender`.
        sender: [u8; 32],
    },
    /// Rejected before entering the world session driver.
    Rejected {
        /// Mapped inbound error unit (`Oversized` or `Unsupported`).
        inbound: Inbound,
        /// Reply endpoint ID when available from a decoded frame header.
        sender: Option<[u8; 32]>,
        /// Typed rejection reason.
        reason: PostcardRejectReason,
    },
}

/// Negotiated profile and TLV metadata state for one `id.postcard.v1` WebSocket.
///
/// Exposes parsed QoS tier, sync state, interest scope, chunk metadata, and
/// per-tier QoS counts for scheduling and accounting.
#[derive(Debug)]
pub struct PostcardProfileState {
    session: ProfileSession,
    server_sender: [u8; 32],
    last_recipient: Option<[u8; 32]>,
    last_metadata: Option<FrameMetadata>,
    last_qos: Option<QosTier>,
    last_sync_state: Option<SyncState>,
    last_interest: Option<InterestScope>,
    last_chunk_meta: Option<ChunkHeader>,
    legacy_fallback_used: bool,
    reassembler: ChunkReassembler,
    qos_counts: [u64; 4],
}

impl PostcardProfileState {
    /// Create responder state offering all v1 profiles with explicit legacy-v1
    /// fallback strictly capped to [`WireProfile::Standard`].
    pub fn new(server_sender: [u8; 32]) -> Result<Self, NegotiationError> {
        Self::with_config(
            server_sender,
            NegotiationConfig::server_all_profiles(),
            true,
        )
    }

    /// Create responder state with explicit negotiation policy and legacy fallback flag.
    pub fn with_config(
        server_sender: [u8; 32],
        config: NegotiationConfig,
        allow_legacy_v1: bool,
    ) -> Result<Self, NegotiationError> {
        Ok(Self {
            session: ProfileSession::new(SessionRole::Responder, config, allow_legacy_v1)?,
            server_sender,
            last_recipient: None,
            last_metadata: None,
            last_qos: None,
            last_sync_state: None,
            last_interest: None,
            last_chunk_meta: None,
            legacy_fallback_used: false,
            reassembler: ChunkReassembler::new(WS_REASSEMBLER_LIMITS),
            qos_counts: [0; 4],
        })
    }

    /// Borrow the underlying [`ProfileSession`] state machine.
    #[must_use]
    pub const fn session(&self) -> &ProfileSession {
        &self.session
    }

    /// Return the active negotiated [`WireProfile`], or `None` before negotiation completes.
    #[must_use]
    pub fn active_profile(&self) -> Option<WireProfile> {
        self.session.active().map(|active| active.profile())
    }

    /// Return the effective profile for limits/accounting: the negotiated profile
    /// when active, or [`WireProfile::Standard`] under legacy-v1 fallback.
    #[must_use]
    pub fn effective_profile(&self) -> WireProfile {
        self.active_profile().unwrap_or(WireProfile::Standard)
    }

    /// Return the server endpoint ID stamped onto outbound frames.
    #[must_use]
    pub const fn server_sender(&self) -> [u8; 32] {
        self.server_sender
    }

    /// Return the most recent peer endpoint ID accepted for replies.
    #[must_use]
    pub const fn last_recipient(&self) -> Option<[u8; 32]> {
        self.last_recipient
    }

    /// Return the most recently validated [`FrameMetadata`] (`0x0020..=0x0023`).
    #[must_use]
    pub const fn last_metadata(&self) -> Option<&FrameMetadata> {
        self.last_metadata.as_ref()
    }

    /// Return the most recently validated [`QosTier`] (`EXT_QOS_TIER`, `0x0021`).
    #[must_use]
    pub const fn last_qos(&self) -> Option<QosTier> {
        self.last_qos
    }

    /// Return the dispatch priority rank (`0` = highest) of the last frame's QoS tier.
    #[must_use]
    pub fn qos_priority_rank(&self) -> Option<u8> {
        self.last_qos.map(QosTier::priority_rank)
    }

    /// Return inbound frame counts indexed by [`QosTier::priority_rank`] (`0..=3`).
    #[must_use]
    pub const fn qos_counts(&self) -> [u64; 4] {
        self.qos_counts
    }

    /// Return the most recently validated [`SyncState`] (`EXT_SYNC_STATE`, `0x0022`).
    #[must_use]
    pub const fn last_sync_state(&self) -> Option<SyncState> {
        self.last_sync_state
    }

    /// Return the most recently validated [`InterestScope`] (`EXT_INTEREST_SCOPE`, `0x0023`).
    #[must_use]
    pub const fn last_interest(&self) -> Option<&InterestScope> {
        self.last_interest.as_ref()
    }

    /// Return the most recently validated [`ChunkHeader`] (`EXT_CHUNK_META`, `0x0024`).
    #[must_use]
    pub const fn last_chunk_meta(&self) -> Option<&ChunkHeader> {
        self.last_chunk_meta.as_ref()
    }

    /// Whether a legacy-v1 frame (`FrameKind::Direct`, `flags == 0`, no TLVs)
    /// was accepted before capability negotiation completed.
    #[must_use]
    pub const fn legacy_fallback_used(&self) -> bool {
        self.legacy_fallback_used
    }

    /// Process one raw binary WebSocket message for `id.postcard.v1`.
    pub fn handle_inbound(&mut self, bytes: &[u8]) -> PostcardInboundOutcome {
        let pre_decode_cap = self.session.active().map_or_else(
            || WireProfile::Standard.limits().max_frame_bytes,
            id_sync::profile_negotiation::NegotiatedSession::max_frame_bytes,
        );
        if bytes.len() > pre_decode_cap {
            return PostcardInboundOutcome::Rejected {
                inbound: Inbound::Oversized,
                sender: None,
                reason: PostcardRejectReason::Oversized,
            };
        }

        // Route FrameKind::CapabilityNegotiation (kind = 0) through ProfileSession.
        if let Ok(frame) = FrameV1::decode(bytes)
            && frame.endpoint_kind() == Ok(FrameKind::CapabilityNegotiation)
        {
            return self.handle_negotiation_bytes(bytes, &frame);
        }

        match self.session.receive_data_bytes(bytes) {
            Ok(ReceivedFrame::Negotiated { frame, metadata }) => {
                self.handle_negotiated_data(frame, metadata)
            }
            Ok(ReceivedFrame::LegacyStandard { frame }) => self.handle_legacy_data(frame),
            Err(
                ref err @ (NegotiationError::FrameExceedsProfileLimit { .. }
                | NegotiationError::OversizedNegotiation(_)
                | NegotiationError::Frame(FrameError::Oversized(_))),
            ) => PostcardInboundOutcome::Rejected {
                inbound: Inbound::Oversized,
                sender: None,
                reason: PostcardRejectReason::Negotiation(err.to_string()),
            },
            Err(err) => PostcardInboundOutcome::Rejected {
                inbound: Inbound::Unsupported,
                sender: None,
                reason: PostcardRejectReason::Negotiation(err.to_string()),
            },
        }
    }

    /// Encode one outbound world-session payload as a canonical [`FrameV1`].
    ///
    /// When a profile is active, attaches canonical profile/QoS/sync TLVs
    /// (`0x0020..=0x0022`, plus `0x0023` for `Thin`) and enforces the active
    /// profile's frame-size cap. Under legacy-v1 fallback, emits an unflagged,
    /// TLV-free `Direct` frame strictly capped to [`WireProfile::Standard`].
    #[must_use]
    pub fn encode_response(&self, payload: Vec<u8>, sequence: u64) -> Option<Vec<u8>> {
        if let Some(negotiated) = self.session.active() {
            let interest = if negotiated.profile() == WireProfile::Thin {
                match self.last_interest.as_ref() {
                    Some(scope @ InterestScope::SingleRoom(_)) => Some(scope.clone()),
                    _ => return None,
                }
            } else {
                None
            };
            let metadata = FrameMetadata {
                profile: negotiated.profile(),
                qos: QosTier::StateReliable,
                sync_state: SyncState::Live,
                interest,
            };
            negotiated
                .encode_frame(
                    FrameKind::Direct,
                    0,
                    self.server_sender,
                    self.last_recipient,
                    POSTCARD_STREAM_ID,
                    sequence,
                    0,
                    &metadata,
                    Vec::new(),
                    payload,
                )
                .ok()
        } else {
            let encoded = FrameV1 {
                major: SCHEMA_MAJOR,
                minor: 0,
                kind: FrameKind::Direct.wire(),
                flags: 0,
                sender: self.server_sender,
                recipient: self.last_recipient,
                stream_id: POSTCARD_STREAM_ID,
                sequence,
                timestamp_ms: 0,
                extensions: Vec::new(),
                payload,
            }
            .encode()
            .ok()?;
            if encoded.len() > WireProfile::Standard.limits().max_frame_bytes {
                return None;
            }
            Some(encoded)
        }
    }

    fn handle_negotiation_bytes(
        &mut self,
        bytes: &[u8],
        frame: &FrameV1,
    ) -> PostcardInboundOutcome {
        let recipient = Some(frame.sender);
        let (nonce, minor) = match NegotiationMessage::from_frame(frame) {
            Ok(NegotiationMessage::Hello(hello)) => (hello.nonce, frame.minor),
            _ => ([0_u8; 16], frame.minor),
        };
        let reply_frame =
            match self
                .session
                .accept_hello_bytes(bytes, self.server_sender, recipient, 0)
            {
                Ok((_session, accept)) => {
                    self.last_recipient = recipient;
                    accept
                }
                Err(err) => match ProfileSession::build_reject_frame_with_minor(
                    &err,
                    minor,
                    nonce,
                    self.server_sender,
                    recipient,
                    0,
                ) {
                    Ok(reject) => reject,
                    Err(build_err) => {
                        return PostcardInboundOutcome::Rejected {
                            inbound: Inbound::Unsupported,
                            sender: recipient,
                            reason: PostcardRejectReason::Negotiation(build_err.to_string()),
                        };
                    }
                },
            };
        match reply_frame.encode() {
            Ok(encoded) => PostcardInboundOutcome::DirectReply(encoded),
            Err(err) => PostcardInboundOutcome::Rejected {
                inbound: Inbound::Unsupported,
                sender: recipient,
                reason: PostcardRejectReason::Frame(err.to_string()),
            },
        }
    }

    fn handle_legacy_data(&mut self, frame: FrameV1) -> PostcardInboundOutcome {
        if frame.endpoint_kind() != Ok(FrameKind::Direct)
            || frame.flags != 0
            || !frame.extensions.is_empty()
        {
            return PostcardInboundOutcome::Rejected {
                inbound: Inbound::Unsupported,
                sender: None,
                reason: PostcardRejectReason::LegacyDisallowed(
                    "legacy-v1 fallback permits only unflagged Direct frames without TLVs"
                        .to_owned(),
                ),
            };
        }
        let sender = frame.sender;
        self.last_recipient = Some(sender);
        self.last_metadata = None;
        self.last_qos = None;
        self.last_sync_state = None;
        self.last_interest = None;
        self.last_chunk_meta = None;
        self.legacy_fallback_used = true;
        let inbound = payload_to_inbound(
            frame.payload,
            WireProfile::Standard.limits().max_frame_bytes,
        );
        PostcardInboundOutcome::Data {
            inbound,
            sender,
            metadata: None,
            chunk_meta: None,
        }
    }

    fn handle_negotiated_data(
        &mut self,
        frame: FrameV1,
        metadata: FrameMetadata,
    ) -> PostcardInboundOutcome {
        if frame.endpoint_kind() != Ok(FrameKind::Direct) {
            return PostcardInboundOutcome::Rejected {
                inbound: Inbound::Unsupported,
                sender: None,
                reason: PostcardRejectReason::UnsupportedKindOrFlags,
            };
        }
        let is_fragmented = (frame.flags & FLAG_FRAGMENTED) != 0;
        let allowed_flags = if metadata.profile.limits().allow_fragmentation {
            FLAG_FRAGMENTED
        } else {
            0
        };
        if (frame.flags & !allowed_flags) != 0 {
            return PostcardInboundOutcome::Rejected {
                inbound: Inbound::Unsupported,
                sender: None,
                reason: PostcardRejectReason::UnsupportedKindOrFlags,
            };
        }

        let chunk_tlv = match frame.extension(EXT_CHUNK_META) {
            Ok(opt) => opt,
            Err(err) => {
                return PostcardInboundOutcome::Rejected {
                    inbound: Inbound::Unsupported,
                    sender: None,
                    reason: PostcardRejectReason::Frame(err.to_string()),
                };
            }
        };

        let (payload, chunk_meta) = match (is_fragmented, chunk_tlv) {
            (false, None) => (frame.payload, None),
            (true, None) => {
                return PostcardInboundOutcome::Rejected {
                    inbound: Inbound::Unsupported,
                    sender: None,
                    reason: PostcardRejectReason::Chunk(
                        "FLAG_FRAGMENTED requires EXT_CHUNK_META (0x0024)".to_owned(),
                    ),
                };
            }
            (false, Some(_)) => {
                return PostcardInboundOutcome::Rejected {
                    inbound: Inbound::Unsupported,
                    sender: None,
                    reason: PostcardRejectReason::Chunk(
                        "EXT_CHUNK_META (0x0024) requires FLAG_FRAGMENTED".to_owned(),
                    ),
                };
            }
            (true, Some(chunk_bytes)) => {
                if !metadata.profile.limits().allow_fragmentation {
                    return PostcardInboundOutcome::Rejected {
                        inbound: Inbound::Unsupported,
                        sender: None,
                        reason: PostcardRejectReason::Negotiation(format!(
                            "fragmentation disallowed on profile {:?}",
                            metadata.profile
                        )),
                    };
                }
                let header = match ChunkHeader::decode_canonical(chunk_bytes) {
                    Ok(header) => header,
                    Err(err) => {
                        return PostcardInboundOutcome::Rejected {
                            inbound: Inbound::Unsupported,
                            sender: None,
                            reason: PostcardRejectReason::Chunk(err.to_string()),
                        };
                    }
                };
                match self.reassembler.ingest_frame(&frame, frame.timestamp_ms) {
                    Ok(Some(reassembled)) => (reassembled.data, Some(header)),
                    Ok(None) => {
                        let sender = frame.sender;
                        self.record_metadata(&metadata, Some(header.clone()), sender);
                        return PostcardInboundOutcome::ChunkBuffered {
                            chunk_meta: header,
                            sender,
                        };
                    }
                    Err(err) => {
                        return PostcardInboundOutcome::Rejected {
                            inbound: Inbound::Unsupported,
                            sender: None,
                            reason: PostcardRejectReason::Chunk(err.to_string()),
                        };
                    }
                }
            }
        };

        let sender = frame.sender;
        self.record_metadata(&metadata, chunk_meta.clone(), sender);
        let max_payload = if chunk_meta.is_some() {
            MAX_FRAME_BYTES
        } else {
            metadata.profile.limits().max_frame_bytes
        };
        let inbound = payload_to_inbound(payload, max_payload);
        PostcardInboundOutcome::Data {
            inbound,
            sender,
            metadata: Some(metadata),
            chunk_meta,
        }
    }

    fn record_metadata(
        &mut self,
        metadata: &FrameMetadata,
        chunk_meta: Option<ChunkHeader>,
        sender: [u8; 32],
    ) {
        self.last_recipient = Some(sender);
        self.last_qos = Some(metadata.qos);
        self.last_sync_state = Some(metadata.sync_state);
        self.last_interest.clone_from(&metadata.interest);
        self.last_chunk_meta = chunk_meta;
        self.last_metadata = Some(metadata.clone());
        let rank = usize::from(metadata.qos.priority_rank());
        if let Some(counter) = self.qos_counts.get_mut(rank) {
            *counter = counter.saturating_add(1);
        }
    }
}

/// Strictly decode one unnegotiated legacy-v1 `Direct` frame (`flags == 0`, no TLVs),
/// capped to [`WireProfile::Standard`].
#[must_use]
pub fn decode_legacy_direct_frame(payload: &[u8]) -> (Inbound, Option<[u8; 32]>) {
    let std_cap = WireProfile::Standard.limits().max_frame_bytes;
    if payload.len() > std_cap {
        return (Inbound::Oversized, None);
    }
    let frame = match FrameV1::decode(payload) {
        Ok(frame) => frame,
        Err(FrameError::Oversized(_)) => return (Inbound::Oversized, None),
        Err(_) => return (Inbound::Unsupported, None),
    };
    if frame.endpoint_kind() != Ok(FrameKind::Direct)
        || frame.flags != 0
        || !frame.extensions.is_empty()
    {
        return (Inbound::Unsupported, None);
    }
    let sender = frame.sender;
    (payload_to_inbound(frame.payload, std_cap), Some(sender))
}

fn payload_to_inbound(payload: Vec<u8>, max_bytes: usize) -> Inbound {
    match String::from_utf8(payload) {
        Ok(text) if text.len() <= max_bytes => Inbound::Text(text),
        Ok(_) => Inbound::Oversized,
        Err(_) => Inbound::Unsupported,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use id_sync::profile_negotiation::{
        CAP_KNOWN_MASK, CapabilityHello, EXT_INTEREST_SCOPE, EXT_QOS_TIER, EXT_SYNC_STATE,
        EXT_WIRE_PROFILE, NegotiationConfig,
    };
    use id_sync::server_profile::chunk_payload;
    use id_sync::wire_frame::ErrorCode;

    const SERVER_ID: [u8; 32] = [9; 32];
    const CLIENT_ID: [u8; 32] = [7; 32];
    const NONCE: [u8; 16] = [0x42; 16];

    fn negotiate(
        profile: WireProfile,
    ) -> (
        PostcardProfileState,
        id_sync::profile_negotiation::NegotiatedSession,
    ) {
        let mut server = PostcardProfileState::new(SERVER_ID).unwrap();
        let mut client = ProfileSession::new(
            SessionRole::Initiator,
            NegotiationConfig::for_profile(profile),
            false,
        )
        .unwrap();
        let hello = client
            .start_hello(CLIENT_ID, Some(SERVER_ID), 0, NONCE)
            .unwrap()
            .encode()
            .unwrap();
        let PostcardInboundOutcome::DirectReply(accept_bytes) = server.handle_inbound(&hello)
        else {
            panic!("expected DirectReply(CapabilityAccept)");
        };
        let negotiated = client.handle_response_bytes(&accept_bytes).unwrap();
        assert_eq!(negotiated.profile(), profile);
        assert_eq!(server.active_profile(), Some(profile));
        (server, negotiated)
    }

    fn meta_for(profile: WireProfile, qos: QosTier, sync_state: SyncState) -> FrameMetadata {
        let interest = match profile {
            WireProfile::Thin => Some(InterestScope::SingleRoom("lobby".to_owned())),
            WireProfile::Standard => Some(InterestScope::Rooms(vec!["lobby".to_owned()])),
            WireProfile::Rich | WireProfile::Server => Some(InterestScope::Global),
        };
        FrameMetadata {
            profile,
            qos,
            sync_state,
            interest,
        }
    }

    fn exact_encoded_frame(
        session: &id_sync::profile_negotiation::NegotiatedSession,
        metadata: &FrameMetadata,
        target_len: usize,
    ) -> Vec<u8> {
        let mut payload_len = target_len.saturating_sub(128);
        for _ in 0..32 {
            let mut extensions = Vec::new();
            metadata.apply_to_extensions(&mut extensions).unwrap();
            let frame = FrameV1 {
                major: SCHEMA_MAJOR,
                minor: session.schema_minor(),
                kind: FrameKind::Direct.wire(),
                flags: 0,
                sender: CLIENT_ID,
                recipient: Some(SERVER_ID),
                stream_id: 0,
                sequence: 0,
                timestamp_ms: 0,
                extensions,
                payload: vec![b'a'; payload_len],
            };
            let encoded = frame.encode().unwrap();
            if encoded.len() == target_len {
                return encoded;
            }
            if encoded.len() < target_len {
                payload_len += target_len - encoded.len();
            } else {
                payload_len = payload_len.saturating_sub(encoded.len() - target_len);
            }
        }
        panic!("could not construct frame of exact length {target_len}");
    }

    fn exact_legacy_frame(target_len: usize) -> Vec<u8> {
        let mut payload_len = target_len.saturating_sub(64);
        for _ in 0..32 {
            let frame = FrameV1 {
                major: SCHEMA_MAJOR,
                minor: 0,
                kind: FrameKind::Direct.wire(),
                flags: 0,
                sender: CLIENT_ID,
                recipient: None,
                stream_id: 0,
                sequence: 0,
                timestamp_ms: 0,
                extensions: Vec::new(),
                payload: vec![b'x'; payload_len],
            };
            let encoded = frame.encode().unwrap();
            if encoded.len() == target_len {
                return encoded;
            }
            if encoded.len() < target_len {
                payload_len += target_len - encoded.len();
            } else {
                payload_len = payload_len.saturating_sub(encoded.len() - target_len);
            }
        }
        panic!("could not construct legacy frame of exact length {target_len}");
    }

    /// Oracle: `ProfileSession` negotiation accepts all four v1 profiles
    /// (`Thin`, `Standard`, `Rich`, `Server`) with exact profile limit matching.
    #[test]
    fn oracle_capability_negotiation_accepts_all_four_profiles() {
        for profile in [
            WireProfile::Thin,
            WireProfile::Standard,
            WireProfile::Rich,
            WireProfile::Server,
        ] {
            let (server, negotiated) = negotiate(profile);
            assert_eq!(server.active_profile(), Some(profile));
            assert_eq!(server.effective_profile(), profile);
            assert_eq!(
                negotiated.max_frame_bytes(),
                profile.limits().max_frame_bytes
            );
            assert!(!server.legacy_fallback_used());
        }
    }

    /// Oracle: `CapabilityNegotiation` emits `CapabilityReject` preserving
    /// nonce and minor on mismatched minor, major mismatch, invalid proposal,
    /// and duplicate negotiation after `Active`.
    #[test]
    fn oracle_capability_negotiation_rejects_mismatched_minor_and_invalid_proposals() {
        // 1. Mismatched minor floor (client requires minor 1, server offers 0..=0).
        let mut server = PostcardProfileState::new(SERVER_ID).unwrap();
        let bad_minor_cfg = NegotiationConfig {
            schema_minor: 1,
            min_schema_minor: 1,
            offered_profiles: vec![WireProfile::Standard],
            required_min_profile: WireProfile::Standard,
            capabilities: WireProfile::Standard.capabilities_mask(),
            max_frame_bytes: 65_536,
            min_frame_bytes: 256,
        };
        let mut client = ProfileSession::new(SessionRole::Initiator, bad_minor_cfg, false).unwrap();
        let hello = client
            .start_hello(CLIENT_ID, Some(SERVER_ID), 0, NONCE)
            .unwrap()
            .encode()
            .unwrap();
        let PostcardInboundOutcome::DirectReply(reject_bytes) = server.handle_inbound(&hello)
        else {
            panic!("expected DirectReply(CapabilityReject)");
        };
        let reject_frame = FrameV1::decode(&reject_bytes).unwrap();
        assert_eq!(reject_frame.minor, 1);
        match client.handle_response_bytes(&reject_bytes) {
            Err(NegotiationError::RemoteRejected { code, .. }) => {
                assert_eq!(code, ErrorCode::NoCommonVersion as u8);
            }
            other => panic!("expected RemoteRejected(NoCommonVersion), got {other:?}"),
        }

        // 2. Frame header minor disagrees with CapabilityHello.schema_minor.
        let mut server = PostcardProfileState::new(SERVER_ID).unwrap();
        let mismatched = NegotiationMessage::Hello(CapabilityHello {
            schema_major: SCHEMA_MAJOR,
            schema_minor: 0,
            min_schema_minor: 0,
            offered_profiles: vec![WireProfile::Standard],
            required_min_profile: WireProfile::Standard,
            capabilities: CAP_KNOWN_MASK,
            max_frame_bytes: 65_536,
            min_frame_bytes: 256,
            nonce: NONCE,
        })
        .to_frame(1, CLIENT_ID, Some(SERVER_ID), 0)
        .unwrap()
        .encode()
        .unwrap();
        let PostcardInboundOutcome::DirectReply(reject_bytes) = server.handle_inbound(&mismatched)
        else {
            panic!("expected DirectReply(CapabilityReject)");
        };
        let reject_frame = FrameV1::decode(&reject_bytes).unwrap();
        let NegotiationMessage::Reject(reject) =
            NegotiationMessage::from_frame(&reject_frame).unwrap()
        else {
            panic!("expected CapabilityReject");
        };
        assert_eq!(reject.nonce, NONCE);
        assert_eq!(reject.schema_minor, 1);

        // 3. Invalid proposal: empty offered_profiles.
        let mut server = PostcardProfileState::new(SERVER_ID).unwrap();
        let empty_profiles = NegotiationMessage::Hello(CapabilityHello {
            schema_major: SCHEMA_MAJOR,
            schema_minor: 0,
            min_schema_minor: 0,
            offered_profiles: Vec::new(),
            required_min_profile: WireProfile::Thin,
            capabilities: 0,
            max_frame_bytes: 1024,
            min_frame_bytes: 256,
            nonce: NONCE,
        })
        .to_frame(0, CLIENT_ID, Some(SERVER_ID), 0)
        .unwrap()
        .encode()
        .unwrap();
        let PostcardInboundOutcome::DirectReply(reject_bytes) =
            server.handle_inbound(&empty_profiles)
        else {
            panic!("expected DirectReply(CapabilityReject)");
        };
        assert!(matches!(
            NegotiationMessage::from_frame(&FrameV1::decode(&reject_bytes).unwrap()).unwrap(),
            NegotiationMessage::Reject(_)
        ));

        // 4. Duplicate CapabilityNegotiation after Active stays Active and emits Reject.
        let (mut active_server, _) = negotiate(WireProfile::Standard);
        let replay = NegotiationMessage::Hello(CapabilityHello {
            schema_major: SCHEMA_MAJOR,
            schema_minor: 0,
            min_schema_minor: 0,
            offered_profiles: vec![WireProfile::Rich],
            required_min_profile: WireProfile::Rich,
            capabilities: CAP_KNOWN_MASK,
            max_frame_bytes: 262_144,
            min_frame_bytes: 256,
            nonce: [0x99; 16],
        })
        .to_frame(0, CLIENT_ID, Some(SERVER_ID), 0)
        .unwrap()
        .encode()
        .unwrap();
        let PostcardInboundOutcome::DirectReply(reject_bytes) =
            active_server.handle_inbound(&replay)
        else {
            panic!("expected DirectReply(CapabilityReject)");
        };
        assert!(matches!(
            NegotiationMessage::from_frame(&FrameV1::decode(&reject_bytes).unwrap()).unwrap(),
            NegotiationMessage::Reject(_)
        ));
        assert_eq!(active_server.active_profile(), Some(WireProfile::Standard));
    }

    /// Oracle: exact per-profile wire size caps (`Thin` <= 1,024 B,
    /// `Standard` <= 65,536 B, `Rich` <= 262,144 B, `Server` <= 1,048,576 B)
    /// accept frames at the exact ceiling and reject ceiling + 1 as `Oversized`.
    #[test]
    fn oracle_per_profile_frame_size_caps_enforced_at_exact_boundary() {
        for (profile, cap) in [
            (WireProfile::Thin, 1024_usize),
            (WireProfile::Standard, 65_536_usize),
            (WireProfile::Rich, 262_144_usize),
            (WireProfile::Server, 1_048_576_usize),
        ] {
            let (mut server, negotiated) = negotiate(profile);
            let meta = meta_for(profile, QosTier::StateReliable, SyncState::Live);

            let at_cap = exact_encoded_frame(&negotiated, &meta, cap);
            assert_eq!(at_cap.len(), cap);
            assert!(matches!(
                server.handle_inbound(&at_cap),
                PostcardInboundOutcome::Data {
                    inbound: Inbound::Text(_),
                    ..
                }
            ));

            let over_cap = if cap + 1 > MAX_FRAME_BYTES {
                let mut raw = at_cap.clone();
                raw.push(0);
                raw
            } else {
                exact_encoded_frame(&negotiated, &meta, cap + 1)
            };
            assert_eq!(over_cap.len(), cap + 1);
            assert!(matches!(
                server.handle_inbound(&over_cap),
                PostcardInboundOutcome::Rejected {
                    inbound: Inbound::Oversized,
                    reason: PostcardRejectReason::Oversized,
                    ..
                }
            ));
        }

        // Cross-profile check: 1,025 B rejected on Thin, accepted on Standard & Rich.
        let (mut thin, thin_sess) = negotiate(WireProfile::Thin);
        let (mut std_srv, std_sess) = negotiate(WireProfile::Standard);
        let (mut rich, rich_sess) = negotiate(WireProfile::Rich);
        let thin_1025 = exact_encoded_frame(
            &thin_sess,
            &meta_for(WireProfile::Thin, QosTier::ControlCritical, SyncState::Live),
            1025,
        );
        let std_1025 = exact_encoded_frame(
            &std_sess,
            &meta_for(
                WireProfile::Standard,
                QosTier::ControlCritical,
                SyncState::Live,
            ),
            1025,
        );
        let rich_1025 = exact_encoded_frame(
            &rich_sess,
            &meta_for(WireProfile::Rich, QosTier::ControlCritical, SyncState::Live),
            1025,
        );
        assert!(matches!(
            thin.handle_inbound(&thin_1025),
            PostcardInboundOutcome::Rejected {
                inbound: Inbound::Oversized,
                ..
            }
        ));
        assert!(matches!(
            std_srv.handle_inbound(&std_1025),
            PostcardInboundOutcome::Data {
                inbound: Inbound::Text(_),
                ..
            }
        ));
        assert!(matches!(
            rich.handle_inbound(&rich_1025),
            PostcardInboundOutcome::Data {
                inbound: Inbound::Text(_),
                ..
            }
        ));
    }

    /// Oracle: TLVs `0x0020..=0x0023` parse cleanly and expose QoS tier,
    /// sync state, interest scope, and priority counts on session state.
    #[test]
    fn oracle_tlvs_0x0020_to_0x0023_parse_and_update_session_accounting() {
        let (mut server, negotiated) = negotiate(WireProfile::Rich);
        let scopes = [
            (
                QosTier::ControlCritical,
                SyncState::Live,
                InterestScope::SingleRoom("arcade".to_owned()),
            ),
            (
                QosTier::StateReliable,
                SyncState::Stale,
                InterestScope::Rooms(vec!["arcade".to_owned(), "lobby".to_owned()]),
            ),
            (
                QosTier::PresenceBestEffort,
                SyncState::OfflineAuthored,
                InterestScope::Global,
            ),
            (
                QosTier::BulkBackfill,
                SyncState::Live,
                InterestScope::Global,
            ),
        ];

        for (qos, sync_state, interest) in scopes {
            let meta = FrameMetadata {
                profile: WireProfile::Rich,
                qos,
                sync_state,
                interest: Some(interest.clone()),
            };
            let bytes = negotiated
                .encode_frame(
                    FrameKind::Direct,
                    0,
                    CLIENT_ID,
                    Some(SERVER_ID),
                    1,
                    0,
                    0,
                    &meta,
                    Vec::new(),
                    b"{}".to_vec(),
                )
                .unwrap();
            let PostcardInboundOutcome::Data {
                inbound: Inbound::Text(_),
                metadata: Some(parsed),
                chunk_meta: None,
                ..
            } = server.handle_inbound(&bytes)
            else {
                panic!("expected Data for {qos:?}");
            };
            assert_eq!(parsed, meta);
            assert_eq!(server.last_qos(), Some(qos));
            assert_eq!(server.qos_priority_rank(), Some(qos.priority_rank()));
            assert_eq!(server.last_sync_state(), Some(sync_state));
            assert_eq!(server.last_interest(), Some(&interest));
        }
        assert_eq!(server.qos_counts(), [1, 1, 1, 1]);
    }

    /// Oracle: `Thin` rejects nonzero flags, unsorted TLVs, non-Thin TLVs
    /// (including `0x0024`), `BulkBackfill` QoS, and non-`SingleRoom` interest.
    #[test]
    fn oracle_thin_enforces_strict_flags_sorted_tlvs_and_single_room() {
        let (mut server, negotiated) = negotiate(WireProfile::Thin);
        let valid_meta = meta_for(WireProfile::Thin, QosTier::ControlCritical, SyncState::Live);

        // Unsorted TLVs: 0x0021 before 0x0020.
        let unsorted = FrameV1 {
            major: SCHEMA_MAJOR,
            minor: negotiated.schema_minor(),
            kind: FrameKind::Direct.wire(),
            flags: 0,
            sender: CLIENT_ID,
            recipient: Some(SERVER_ID),
            stream_id: 0,
            sequence: 0,
            timestamp_ms: 0,
            extensions: vec![
                (EXT_QOS_TIER, vec![QosTier::ControlCritical.wire()]),
                (EXT_WIRE_PROFILE, vec![WireProfile::Thin.wire()]),
                (EXT_SYNC_STATE, vec![SyncState::Live.wire()]),
                (
                    EXT_INTEREST_SCOPE,
                    InterestScope::SingleRoom("lobby".to_owned())
                        .encode_canonical()
                        .unwrap(),
                ),
            ],
            payload: b"{}".to_vec(),
        }
        .encode()
        .unwrap();
        assert!(matches!(
            server.handle_inbound(&unsorted),
            PostcardInboundOutcome::Rejected {
                inbound: Inbound::Unsupported,
                ..
            }
        ));

        // Nonzero flags.
        let mut flagged_exts = Vec::new();
        valid_meta.apply_to_extensions(&mut flagged_exts).unwrap();
        let flagged = FrameV1 {
            major: SCHEMA_MAJOR,
            minor: negotiated.schema_minor(),
            kind: FrameKind::Direct.wire(),
            flags: 0x01,
            sender: CLIENT_ID,
            recipient: Some(SERVER_ID),
            stream_id: 0,
            sequence: 0,
            timestamp_ms: 0,
            extensions: flagged_exts.clone(),
            payload: b"{}".to_vec(),
        }
        .encode()
        .unwrap();
        assert!(matches!(
            server.handle_inbound(&flagged),
            PostcardInboundOutcome::Rejected {
                inbound: Inbound::Unsupported,
                ..
            }
        ));

        // Extra EXT_CHUNK_META (0x0024) TLV disallowed on Thin.
        let mut with_chunk = flagged_exts;
        with_chunk.push((EXT_CHUNK_META, vec![1, 2, 3]));
        let chunk_frame = FrameV1 {
            major: SCHEMA_MAJOR,
            minor: negotiated.schema_minor(),
            kind: FrameKind::Direct.wire(),
            flags: 0,
            sender: CLIENT_ID,
            recipient: Some(SERVER_ID),
            stream_id: 0,
            sequence: 0,
            timestamp_ms: 0,
            extensions: with_chunk,
            payload: b"{}".to_vec(),
        }
        .encode()
        .unwrap();
        assert!(matches!(
            server.handle_inbound(&chunk_frame),
            PostcardInboundOutcome::Rejected {
                inbound: Inbound::Unsupported,
                ..
            }
        ));

        // Non-SingleRoom interest rejected.
        let global_frame = FrameV1 {
            major: SCHEMA_MAJOR,
            minor: negotiated.schema_minor(),
            kind: FrameKind::Direct.wire(),
            flags: 0,
            sender: CLIENT_ID,
            recipient: Some(SERVER_ID),
            stream_id: 0,
            sequence: 0,
            timestamp_ms: 0,
            extensions: vec![
                (EXT_WIRE_PROFILE, vec![WireProfile::Thin.wire()]),
                (EXT_QOS_TIER, vec![QosTier::ControlCritical.wire()]),
                (EXT_SYNC_STATE, vec![SyncState::Live.wire()]),
                (
                    EXT_INTEREST_SCOPE,
                    InterestScope::Global.encode_canonical().unwrap(),
                ),
            ],
            payload: b"{}".to_vec(),
        }
        .encode()
        .unwrap();
        assert!(matches!(
            server.handle_inbound(&global_frame),
            PostcardInboundOutcome::Rejected {
                inbound: Inbound::Unsupported,
                ..
            }
        ));
    }

    /// Oracle: `EXT_CHUNK_META` (`0x0024`) is validated canonically and reassembled
    /// on `Rich`/`Server`, and rejected when disallowed or mismatched with `FLAG_FRAGMENTED`.
    #[test]
    fn oracle_ext_chunk_meta_validates_reassembles_and_rejects_invalid_variants() {
        let (mut server, negotiated) = negotiate(WireProfile::Server);
        let payload = br#"{"type":"chat","text":"chunked hello"}"#.to_vec();
        let chunks = chunk_payload(
            &negotiated,
            CLIENT_ID,
            Some(SERVER_ID),
            42,
            0,
            1_000,
            &payload,
            20,
        )
        .unwrap();
        assert!(chunks.len() >= 2);

        // First chunk is buffered and exposes chunk_meta + QoS accounting.
        let first_bytes = chunks[0].encode().unwrap();
        let PostcardInboundOutcome::ChunkBuffered { chunk_meta, .. } =
            server.handle_inbound(&first_bytes)
        else {
            panic!("expected ChunkBuffered for first chunk");
        };
        assert_eq!(chunk_meta.chunk_index, 0);
        assert_eq!(server.last_chunk_meta(), Some(&chunk_meta));
        assert_eq!(server.last_qos(), Some(QosTier::BulkBackfill));

        // Final chunk completes reassembly and surfaces exact JSON payload.
        let mut completed = None;
        for chunk in &chunks[1..] {
            match server.handle_inbound(&chunk.encode().unwrap()) {
                PostcardInboundOutcome::ChunkBuffered { .. } => {}
                PostcardInboundOutcome::Data {
                    inbound,
                    chunk_meta,
                    ..
                } => {
                    completed = Some((inbound, chunk_meta));
                }
                other => panic!("unexpected chunk outcome: {other:?}"),
            }
        }
        let Some((Inbound::Text(text), Some(last_meta))) = completed else {
            panic!("expected reassembled text payload");
        };
        assert_eq!(text.as_bytes(), payload.as_slice());
        assert_eq!(
            usize::try_from(last_meta.chunk_index).unwrap() + 1,
            chunks.len()
        );

        // FLAG_FRAGMENTED without EXT_CHUNK_META is rejected.
        let no_chunk_tlv = negotiated
            .encode_frame(
                FrameKind::Direct,
                FLAG_FRAGMENTED,
                CLIENT_ID,
                Some(SERVER_ID),
                42,
                0,
                1_000,
                &meta_for(WireProfile::Server, QosTier::BulkBackfill, SyncState::Live),
                Vec::new(),
                b"{}".to_vec(),
            )
            .unwrap();
        assert!(matches!(
            server.handle_inbound(&no_chunk_tlv),
            PostcardInboundOutcome::Rejected {
                inbound: Inbound::Unsupported,
                reason: PostcardRejectReason::Chunk(_),
                ..
            }
        ));

        // EXT_CHUNK_META without FLAG_FRAGMENTED is rejected.
        let chunk_without_flag = negotiated
            .encode_frame(
                FrameKind::Direct,
                0,
                CLIENT_ID,
                Some(SERVER_ID),
                42,
                0,
                1_000,
                &meta_for(WireProfile::Server, QosTier::BulkBackfill, SyncState::Live),
                vec![(EXT_CHUNK_META, last_meta.encode_canonical().unwrap())],
                b"{}".to_vec(),
            )
            .unwrap();
        assert!(matches!(
            server.handle_inbound(&chunk_without_flag),
            PostcardInboundOutcome::Rejected {
                inbound: Inbound::Unsupported,
                reason: PostcardRejectReason::Chunk(_),
                ..
            }
        ));

        // Standard profile rejects FLAG_FRAGMENTED and EXT_CHUNK_META.
        let (mut std_srv, std_sess) = negotiate(WireProfile::Standard);
        let mut std_exts = Vec::new();
        meta_for(
            WireProfile::Standard,
            QosTier::StateReliable,
            SyncState::Live,
        )
        .apply_to_extensions(&mut std_exts)
        .unwrap();
        std_exts.push((EXT_CHUNK_META, last_meta.encode_canonical().unwrap()));
        let std_chunk = FrameV1 {
            major: SCHEMA_MAJOR,
            minor: std_sess.schema_minor(),
            kind: FrameKind::Direct.wire(),
            flags: 0,
            sender: CLIENT_ID,
            recipient: Some(SERVER_ID),
            stream_id: 42,
            sequence: 0,
            timestamp_ms: 1_000,
            extensions: std_exts,
            payload: b"{}".to_vec(),
        }
        .encode()
        .unwrap();
        assert!(matches!(
            std_srv.handle_inbound(&std_chunk),
            PostcardInboundOutcome::Rejected {
                inbound: Inbound::Unsupported,
                reason: PostcardRejectReason::Chunk(_),
                ..
            }
        ));
    }

    /// Oracle: legacy-v1 fallback accepts unflagged, TLV-free `Direct` frames
    /// strictly capped to `WireProfile::Standard` (65,536 B) and refuses any
    /// TLV or flag escalation before negotiation.
    #[test]
    fn oracle_legacy_v1_fallback_capped_at_standard_without_escalation() {
        let mut server = PostcardProfileState::new(SERVER_ID).unwrap();
        assert_eq!(server.active_profile(), None);
        assert_eq!(server.effective_profile(), WireProfile::Standard);

        let at_std_cap = exact_legacy_frame(65_536);
        assert!(matches!(
            server.handle_inbound(&at_std_cap),
            PostcardInboundOutcome::Data {
                inbound: Inbound::Text(_),
                metadata: None,
                chunk_meta: None,
                ..
            }
        ));
        assert!(server.legacy_fallback_used());
        assert_eq!(server.active_profile(), None);

        let over_std_cap = exact_legacy_frame(65_537);
        assert!(matches!(
            server.handle_inbound(&over_std_cap),
            PostcardInboundOutcome::Rejected {
                inbound: Inbound::Oversized,
                ..
            }
        ));

        // Attempt to escalate via EXT_WIRE_PROFILE = Rich before negotiating.
        let mut escalate_exts = Vec::new();
        meta_for(WireProfile::Rich, QosTier::ControlCritical, SyncState::Live)
            .apply_to_extensions(&mut escalate_exts)
            .unwrap();
        let escalate = FrameV1 {
            major: SCHEMA_MAJOR,
            minor: 0,
            kind: FrameKind::Direct.wire(),
            flags: 0,
            sender: CLIENT_ID,
            recipient: None,
            stream_id: 0,
            sequence: 0,
            timestamp_ms: 0,
            extensions: escalate_exts,
            payload: b"{}".to_vec(),
        }
        .encode()
        .unwrap();
        assert!(matches!(
            server.handle_inbound(&escalate),
            PostcardInboundOutcome::Rejected {
                inbound: Inbound::Unsupported,
                ..
            }
        ));

        // Arbitrary unknown TLV (0x0099) is also rejected in legacy fallback.
        let unknown_tlv = FrameV1 {
            major: SCHEMA_MAJOR,
            minor: 0,
            kind: FrameKind::Direct.wire(),
            flags: 0,
            sender: CLIENT_ID,
            recipient: None,
            stream_id: 0,
            sequence: 0,
            timestamp_ms: 0,
            extensions: vec![(0x0099, vec![1])],
            payload: b"{}".to_vec(),
        }
        .encode()
        .unwrap();
        assert!(matches!(
            server.handle_inbound(&unknown_tlv),
            PostcardInboundOutcome::Rejected {
                inbound: Inbound::Unsupported,
                ..
            }
        ));

        // Outbound response in legacy mode is also capped at Standard (65,536 B).
        assert!(server.encode_response(vec![b'a'; 65_536], 0).is_none());
        assert!(server.encode_response(vec![b'a'; 128], 0).is_some());
    }

    /// Oracle: outbound responses under an active profile carry canonical,
    /// strictly sorted metadata TLVs and enforce `Thin`'s `SingleRoom` requirement.
    #[test]
    fn oracle_encode_response_emits_canonical_profile_tlvs() {
        for profile in [
            WireProfile::Thin,
            WireProfile::Standard,
            WireProfile::Rich,
            WireProfile::Server,
        ] {
            let (mut server, negotiated) = negotiate(profile);
            let inbound = negotiated
                .encode_frame(
                    FrameKind::Direct,
                    0,
                    CLIENT_ID,
                    Some(SERVER_ID),
                    0,
                    0,
                    0,
                    &meta_for(profile, QosTier::ControlCritical, SyncState::Live),
                    Vec::new(),
                    b"{}".to_vec(),
                )
                .unwrap();
            assert!(matches!(
                server.handle_inbound(&inbound),
                PostcardInboundOutcome::Data { .. }
            ));
            let reply_bytes = server
                .encode_response(br#"{"ok":true}"#.to_vec(), 0)
                .unwrap();
            let decoded = FrameV1::decode(&reply_bytes).unwrap();
            let meta = FrameMetadata::from_frame(&decoded).unwrap().unwrap();
            assert_eq!(meta.profile, profile);
            assert_eq!(meta.qos, QosTier::StateReliable);
            assert_eq!(meta.sync_state, SyncState::Live);
            if profile == WireProfile::Thin {
                assert_eq!(
                    meta.interest,
                    Some(InterestScope::SingleRoom("lobby".to_owned()))
                );
            }
            for pair in decoded.extensions.windows(2) {
                assert!(pair[0].0 < pair[1].0, "TLVs must be strictly sorted");
            }
        }
    }

    proptest::proptest! {
        /// Oracle: unnegotiated legacy decoder accepts only unflagged, TLV-free
        /// `FrameKind::Direct` frames inside `WireProfile::Standard`.
        #[test]
        fn oracle_legacy_decoder_accepts_only_unflagged_tlv_free_direct(
            kind in 0_u16..=7,
            flags in 0_u8..=u8::MAX,
            has_tlv in proptest::bool::ANY,
        ) {
            let extensions = if has_tlv {
                vec![(0x0020_u16, vec![WireProfile::Rich.wire()])]
            } else {
                Vec::new()
            };
            let frame = FrameV1 {
                major: SCHEMA_MAJOR,
                minor: 0,
                kind,
                flags,
                sender: CLIENT_ID,
                recipient: None,
                stream_id: 0,
                sequence: 0,
                timestamp_ms: 0,
                extensions,
                payload: b"{}".to_vec(),
            };
            let bytes = frame.encode().expect("small test frame encodes");
            let (inbound, sender) = decode_legacy_direct_frame(&bytes);
            let expect_ok = kind == FrameKind::Direct.wire() && flags == 0 && !has_tlv;
            proptest::prop_assert_eq!(matches!(inbound, Inbound::Text(_)), expect_ok);
            proptest::prop_assert_eq!(sender, expect_ok.then_some(CLIENT_ID));
        }
    }
}
