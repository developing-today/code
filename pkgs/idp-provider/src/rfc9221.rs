//! RFC 9221 QUIC unreliable datagram transport contract
//! (issue #24885). Oracles: RFC 9221 §3 — the
//! `max_datagram_frame_size` transport parameter (0x20); a value of
//! zero, or the parameter's absence, means the endpoint will not
//! receive DATAGRAM frames, and a DATAGRAM frame received anyway is
//! a connection error of type DATAGRAM_STATE_ERROR (0x33). RFC 9221
//! §4 — a sender must size datagrams so the containing QUIC packet
//! does not exceed the path MTU bound; oversized datagrams are
//! dropped, never fragmented. RFC 9221 §5 — DATAGRAM frames are
//! never retransmitted and carry no flow-control credit; a queued
//! datagram whose application deadline passes while the congestion
//! window is saturated is dropped locally, never queued
//! indefinitely.
//!
//! This module is the executable form of those rules: negotiation
//! state, the send/receive size checks, and the bounded send queue
//! with drop-on-expiration. It is deliberately transport-free (no
//! sockets, no packet I/O) so the contract can be tested in the
//! crate's normal test path.

use std::collections::VecDeque;

/// Transport parameter id for `max_datagram_frame_size` (RFC 9221 §3).
pub const MAX_DATAGRAM_FRAME_SIZE_TP: u64 = 0x20;

/// Connection error code sent when a DATAGRAM frame arrives from a
/// peer that was told datagrams are disabled (RFC 9221 §3).
pub const DATAGRAM_STATE_ERROR: u64 = 0x33;

/// DATAGRAM frame type without a length field (RFC 9221 §5).
pub const DATAGRAM_FRAME_TYPE_NO_LEN: u64 = 0x30;

/// DATAGRAM frame type with a length field (RFC 9221 §5).
pub const DATAGRAM_FRAME_TYPE_WITH_LEN: u64 = 0x31;

/// Bytes a QUIC variable-length integer occupies at `value`
/// (RFC 9000 §16): the two most-significant bits select 1, 2, 4 or
/// 8 bytes.
pub fn varint_len(value: u64) -> usize {
    match value {
        0..=63 => 1,
        64..=16_383 => 2,
        16_384..=1_073_741_823 => 4,
        _ => 8,
    }
}

/// Wire length of a DATAGRAM frame carrying `payload_len` bytes,
/// using the with-length frame type: one type byte, the varint
/// length, then the payload.
pub fn datagram_frame_len(payload_len: usize) -> usize {
    1 + varint_len(payload_len as u64) + payload_len
}

/// Why a datagram may not be sent.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SendError {
    /// The peer's `max_datagram_frame_size` was zero or absent.
    DatagramsDisabled,
    /// The DATAGRAM frame would exceed the peer's advertised
    /// `max_datagram_frame_size`.
    ExceedsPeerLimit,
    /// The DATAGRAM frame would exceed the current PMTU bound, so
    /// the containing packet could not be sent (RFC 9221 §4).
    ExceedsPathMtu,
}

/// Why a received DATAGRAM frame is a connection error.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReceiveError {
    /// We advertised zero / no `max_datagram_frame_size` but a
    /// DATAGRAM frame arrived anyway: DATAGRAM_STATE_ERROR.
    DatagramsDisabled,
    /// The frame exceeds the `max_datagram_frame_size` we
    /// advertised: DATAGRAM_STATE_ERROR.
    ExceedsAdvertisedLimit,
}

impl ReceiveError {
    /// The QUIC connection error code for this failure.
    pub fn error_code(&self) -> u64 {
        DATAGRAM_STATE_ERROR
    }
}

/// Negotiated datagram state for one endpoint of a connection.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DatagramEndpoint {
    /// The `max_datagram_frame_size` we advertised to the peer;
    /// `None` models the parameter being absent from our transport
    /// parameters, which disables receiving exactly like zero.
    local_max_frame_size: Option<u64>,
    /// The `max_datagram_frame_size` the peer advertised to us.
    peer_max_frame_size: Option<u64>,
    /// Current path MTU estimate, in bytes of QUIC packet.
    pmtu: usize,
    /// Non-frame bytes each packet spends on headers and
    /// encryption overhead, charged against the PMTU bound.
    packet_overhead: usize,
}

impl DatagramEndpoint {
    pub fn new(
        local_max_frame_size: Option<u64>,
        peer_max_frame_size: Option<u64>,
        pmtu: usize,
        packet_overhead: usize,
    ) -> Self {
        DatagramEndpoint {
            local_max_frame_size,
            peer_max_frame_size,
            pmtu,
            packet_overhead,
        }
    }

    /// Sending is enabled only when the peer advertised a
    /// `max_datagram_frame_size` greater than zero (RFC 9221 §3).
    pub fn send_enabled(&self) -> bool {
        matches!(self.peer_max_frame_size, Some(v) if v > 0)
    }

    /// Receiving is enabled only when we advertised a
    /// `max_datagram_frame_size` greater than zero.
    pub fn receive_enabled(&self) -> bool {
        matches!(self.local_max_frame_size, Some(v) if v > 0)
    }

    /// Update the PMTU estimate (path probing may raise or lower
    /// it at any time).
    pub fn set_pmtu(&mut self, pmtu: usize) {
        self.pmtu = pmtu;
    }

    /// The largest DATAGRAM frame, in bytes on the wire, that fits
    /// the current PMTU bound after packet overhead.
    pub fn pmtu_frame_budget(&self) -> usize {
        self.pmtu.saturating_sub(self.packet_overhead)
    }

    /// Check one outbound payload against negotiation, the peer's
    /// frame-size limit and the PMTU bound. On success returns the
    /// DATAGRAM frame's wire length.
    pub fn check_send(&self, payload_len: usize) -> Result<usize, SendError> {
        let peer_max = match self.peer_max_frame_size {
            Some(v) if v > 0 => v as usize,
            _ => return Err(SendError::DatagramsDisabled),
        };
        let frame_len = datagram_frame_len(payload_len);
        if frame_len > peer_max {
            return Err(SendError::ExceedsPeerLimit);
        }
        if frame_len > self.pmtu_frame_budget() {
            return Err(SendError::ExceedsPathMtu);
        }
        Ok(frame_len)
    }

    /// Check one inbound DATAGRAM frame's wire length against the
    /// limit we advertised.
    pub fn check_receive(&self, frame_len: usize) -> Result<(), ReceiveError> {
        match self.local_max_frame_size {
            Some(v) if v > 0 => {
                if frame_len > v as usize {
                    Err(ReceiveError::ExceedsAdvertisedLimit)
                } else {
                    Ok(())
                }
            }
            _ => Err(ReceiveError::DatagramsDisabled),
        }
    }
}

/// One queued outbound datagram.
#[derive(Clone, Debug, Eq, PartialEq)]
struct QueuedDatagram {
    payload: Vec<u8>,
    frame_len: usize,
    /// Deadline tick at which the datagram expires; a datagram is
    /// expired when `now >= expires_at`.
    expires_at: u64,
}

/// A bounded FIFO of outbound datagrams with drop-on-expiration.
///
/// The queue is bounded by the congestion window: `next_sendable`
/// only releases a datagram while its frame fits the caller's
/// available window, and every release path first drops the
/// datagrams that expired while waiting — expired datagrams are
/// counted in `dropped_expired` and are never sent late
/// (RFC 9221 §5: no retransmission, no indefinite queueing).
#[derive(Clone, Debug, Default)]
pub struct DatagramSendQueue {
    queue: VecDeque<QueuedDatagram>,
    dropped_expired: u64,
}

impl DatagramSendQueue {
    pub fn new() -> Self {
        DatagramSendQueue::default()
    }

    /// Validate `payload` against the negotiated endpoint state and
    /// queue it with deadline `expires_at`. Oversized and disabled
    /// datagrams are rejected here, so nothing unsendable ever
    /// occupies the queue.
    pub fn enqueue(
        &mut self,
        endpoint: &DatagramEndpoint,
        payload: Vec<u8>,
        expires_at: u64,
    ) -> Result<(), SendError> {
        let frame_len = endpoint.check_send(payload.len())?;
        self.queue.push_back(QueuedDatagram {
            payload,
            frame_len,
            expires_at,
        });
        Ok(())
    }

    /// Drop every queued datagram whose deadline has passed at
    /// `now`; returns how many were dropped by this call.
    pub fn purge_expired(&mut self, now: u64) -> u64 {
        let before = self.queue.len();
        self.queue.retain(|d| d.expires_at > now);
        let dropped = (before - self.queue.len()) as u64;
        self.dropped_expired += dropped;
        dropped
    }

    /// Release the oldest live datagram if its frame fits
    /// `cwnd_available`. Expired datagrams are dropped first, so a
    /// saturated window converts waiting datagrams into drops, not
    /// into late sends. Returns the payload and its frame length.
    pub fn next_sendable(
        &mut self,
        now: u64,
        cwnd_available: usize,
    ) -> Option<(Vec<u8>, usize)> {
        self.purge_expired(now);
        let front = self.queue.front()?;
        if front.frame_len > cwnd_available {
            return None;
        }
        let d = self.queue.pop_front().expect("front checked above");
        Some((d.payload, d.frame_len))
    }

    /// Datagrams currently queued.
    pub fn len(&self) -> usize {
        self.queue.len()
    }

    pub fn is_empty(&self) -> bool {
        self.queue.is_empty()
    }

    /// Total datagrams dropped for expiring while queued.
    pub fn dropped_expired(&self) -> u64 {
        self.dropped_expired
    }
}
