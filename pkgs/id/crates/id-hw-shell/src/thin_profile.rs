//! `WireProfile::Thin` postcard-v1 wire adapter and single-room client state
//! machine (`S3.16`, `#27689`, `#28004`).
//!
//! All thin wire types, constants, validation, varint helpers, and
//! postcard-v1 encoding/decoding live in the `#![no_std]` + `alloc`
//! [`id_wire`] leaf crate so `id-hw-shell`, `id-firmware`, and `id-sync`
//! share strictly one compiled codec implementation without pulling `tokio`,
//! `iroh`, or `reqwest`.
//!
//! Note: this client wrapper is still a standalone state machine not yet
//! wired over an embedded radio, serial, or live iroh transport.

use std::collections::BTreeSet;
use std::fmt;

use id_wire::validate_room_id;
pub use id_wire::{
    ESP32_MAX_FRAME_RAM_STRIP_BYTES, EXT_INTEREST_SCOPE, EXT_QOS_TIER, EXT_SYNC_STATE,
    EXT_WIRE_PROFILE, THIN_MAX_DISPLAY_STRIP_BYTES, THIN_MAX_FRAME_BYTES, THIN_MAX_LABEL_BYTES,
    THIN_MAX_PRESENCE_ITEMS, THIN_MAX_RESUME_TOKEN_BYTES, THIN_MAX_ROOM_ID_BYTES, ThinFrame,
    ThinMessage, ThinQos, ThinSyncState,
};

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

impl From<id_wire::ThinWireError> for ThinError {
    fn from(err: id_wire::ThinWireError) -> Self {
        match err {
            id_wire::ThinWireError::Oversized(len) => Self::Oversized(len),
            id_wire::ThinWireError::Truncated => Self::Truncated,
            id_wire::ThinWireError::Trailing(len) => Self::Trailing(len),
            id_wire::ThinWireError::NonCanonical => Self::NonCanonical,
            id_wire::ThinWireError::PresenceFull => Self::PresenceFull,
            id_wire::ThinWireError::Invalid(msg) => Self::Invalid(msg),
        }
    }
}

impl fmt::Display for ThinError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for ThinError {}

/// Encode a [`ThinFrame`] in canonical postcard-v1 `FrameV1` bytes (`<= 1024` B).
pub fn encode_thin_frame(frame: &ThinFrame) -> Result<Vec<u8>, ThinError> {
    id_wire::encode_thin_frame(frame).map_err(Into::into)
}

/// Decode a [`ThinFrame`], rejecting `> 1024` bytes BEFORE parsing or allocating.
pub fn decode_thin_frame(bytes: &[u8]) -> Result<ThinFrame, ThinError> {
    id_wire::decode_thin_frame(bytes).map_err(Into::into)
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
    use id_wire::{
        Cursor, THIN_VEC_CONFIRM, THIN_VEC_HEAD, THIN_VEC_STRIP, THIN_VEC_SUBSCRIBE, ThinWireError,
        push_bytes, push_varint, validate_label,
    };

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

        let (corr, confirm) = client
            .build_confirm_act([1; 32], "door", "open", 1020)
            .unwrap();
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

    /// Oracle: cross-crate canonical postcard-v1 golden vectors pinned in `id-wire`
    /// and asserted identically across `id-sync` and `id-firmware`.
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
                Err(ThinWireError::Invalid("varint overflow")),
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
            assert_eq!(cur.take_varint(64), Err(ThinWireError::NonCanonical));
        }

        // 3. Width-overflow varints for u8/u16/u32 fields rejected.
        let mut c8 = Cursor::new(&[0x80, 0x02]); // 256
        assert_eq!(
            c8.take_varint(8),
            Err(ThinWireError::Invalid("varint exceeds field width"))
        );
        let mut c16 = Cursor::new(&[0x80, 0x80, 0x04]); // 65536
        assert_eq!(
            c16.take_varint(16),
            Err(ThinWireError::Invalid("varint exceeds field width"))
        );
        let mut c32 = Cursor::new(&[0x80, 0x80, 0x80, 0x80, 0x10]); // 1 << 32
        assert_eq!(
            c32.take_varint(32),
            Err(ThinWireError::Invalid("varint exceeds field width"))
        );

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
        assert!(matches!(
            decode_thin_frame(&dup_tlv),
            Err(ThinError::Invalid(_))
        ));

        // 7. InterestScope room mismatch TLV rejected.
        let mut mismatch = valid.clone();
        let needle = b"lobby";
        let pos = mismatch
            .windows(needle.len())
            .position(|w| w == needle)
            .unwrap();
        mismatch[pos..pos + needle.len()].copy_from_slice(b"other");
        assert!(matches!(
            decode_thin_frame(&mismatch),
            Err(ThinError::Invalid(_))
        ));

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
        for ch in [
            '\x07', '\u{061c}', '\u{200b}', '\u{200e}', '\u{200f}', '\u{202e}', '\u{2066}',
            '\u{2069}', '\u{feff}',
        ] {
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
        assert_eq!(
            client.apply_frame(&delta_full),
            Err(ThinError::PresenceFull)
        );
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
        assert_eq!(
            client.apply_frame(&snap_reg),
            Err(ThinError::SequenceRegression)
        );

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
        assert!(matches!(
            client.apply_frame(&bad_head_sync),
            Err(ThinError::Invalid(_))
        ));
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
        assert!(matches!(
            client.apply_frame(&bad_delta_sync),
            Err(ThinError::Invalid(_))
        ));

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
