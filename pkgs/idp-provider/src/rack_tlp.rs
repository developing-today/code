//! RFC 8985 RACK-TLP loss detection model (code#25108).
//!
//! RACK (Recent ACKnowledgment) detects loss by *time*, not by
//! duplicate-ACK counting: when an acknowledgement proves a
//! later-sent segment arrived, an earlier-sent segment that has
//! been outstanding longer than the reordering window
//! (`RACK.reo_wnd`) is declared lost (§6/§7). TLP (Tail Loss
//! Probe, §8) covers the case RACK cannot see — the tail of a
//! flight, where no later segment exists to be acknowledged — by
//! firing a single probe when the probe timer (PTO) expires.
//!
//! This module is the deterministic core a sender runs those rules
//! over: segments carry the send timestamps RACK compares, and all
//! times are microseconds on a caller-supplied clock, so the unit
//! tests in `tests/rack_tlp_rfc8985.rs` are exact.
//!
//! The two behaviours the issue pins:
//!
//! * **Adaptive `reo_wnd` (§7.2).** The window starts at
//!   `min_RTT / 4`. When reordering is actually detected — a
//!   segment RACK had given up on is later acknowledged, proving
//!   the network reordered rather than dropped it — the window
//!   inflates (here: by one base step per detection, capped at
//!   SRTT) so the same reordering stops producing spurious loss
//!   declarations. Inflation is not permanent: after **16
//!   consecutive recovery episodes with no reordering**, the
//!   window resets to `min_RTT / 4`. A fresh reordering detection
//!   restarts that 16-episode count.
//! * **TLP single-probe invariant (§8).** The PTO is `2 * SRTT`.
//!   When it fires, exactly one probe may be in flight: the sender
//!   records `TLP.end_seq`, the end of the sequence range the
//!   probe covers, and no second probe is armed until an ACK
//!   reaching `end_seq` proves the probe arrived. An ACK that
//!   stops short of `end_seq` leaves the probe in flight.

/// Recovery episodes without reordering after which an inflated
/// reordering window resets to its base value (RFC 8985 §7.2).
pub const REO_WND_RESET_EPISODES: u32 = 16;

/// One transmitted segment, as RACK sees it: its sequence range
/// and the time it was (last) transmitted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Segment {
    /// First sequence number carried.
    pub seq: u64,
    /// One past the last sequence number carried.
    pub end_seq: u64,
    /// Transmit time (microseconds, caller's clock).
    pub xmit_time_us: u64,
    /// Whether the segment has been acknowledged or SACKed.
    pub acked: bool,
}

/// The RACK loss detector: RTT state plus the adaptive reordering
/// window.
#[derive(Clone, Debug)]
pub struct Rack {
    srtt_us: u64,
    min_rtt_us: u64,
    reo_wnd_us: u64,
    /// Recovery episodes completed since the last reordering
    /// detection (or since the window last reset).
    episodes_without_reordering: u32,
}

impl Rack {
    pub fn new(srtt_us: u64, min_rtt_us: u64) -> Rack {
        Rack {
            srtt_us,
            min_rtt_us,
            reo_wnd_us: Self::base_reo_wnd(min_rtt_us),
            episodes_without_reordering: 0,
        }
    }

    /// The un-inflated reordering window: `min_RTT / 4` (§7.2).
    pub fn base_reo_wnd(min_rtt_us: u64) -> u64 {
        min_rtt_us / 4
    }

    pub fn reo_wnd_us(&self) -> u64 {
        self.reo_wnd_us
    }

    pub fn srtt_us(&self) -> u64 {
        self.srtt_us
    }

    pub fn episodes_without_reordering(&self) -> u32 {
        self.episodes_without_reordering
    }

    /// Feed a fresh RTT measurement. The base window tracks
    /// `min_RTT / 4`; an inflated window is never shrunk by an RTT
    /// update alone — only the 16-episode rule resets it.
    pub fn update_rtt(&mut self, srtt_us: u64, min_rtt_us: u64) {
        self.srtt_us = srtt_us;
        self.min_rtt_us = min_rtt_us;
        let base = Self::base_reo_wnd(min_rtt_us);
        if self.reo_wnd_us < base {
            self.reo_wnd_us = base;
        }
    }

    /// Record that reordering was detected: a segment previously
    /// declared lost (or about to be) was in fact delivered, out
    /// of order. The window inflates by one base step, capped at
    /// SRTT, and the no-reordering episode count restarts (§7.2).
    pub fn note_reordering(&mut self) {
        let step = Self::base_reo_wnd(self.min_rtt_us).max(1);
        let cap = self.srtt_us.max(self.reo_wnd_us);
        self.reo_wnd_us = (self.reo_wnd_us + step).min(cap);
        self.episodes_without_reordering = 0;
    }

    /// Record that a loss-recovery episode completed with no
    /// reordering detected during it. On the 16th consecutive such
    /// episode the window resets to base (§7.2).
    pub fn note_recovery_episode(&mut self) {
        self.episodes_without_reordering += 1;
        if self.episodes_without_reordering >= REO_WND_RESET_EPISODES {
            self.reo_wnd_us = Self::base_reo_wnd(self.min_rtt_us);
            self.episodes_without_reordering = 0;
        }
    }

    /// Declare losses (§7): given the transmit time of the most
    /// recently acknowledged segment, every still-unacknowledged
    /// segment transmitted more than `reo_wnd` before it is lost.
    /// Segments sent after it — and the tail of the flight, where
    /// nothing later was ever acknowledged — are *not* declared:
    /// that blind spot is exactly what TLP exists for.
    ///
    /// Returns the starting sequence numbers of the lost segments,
    /// in flight order.
    pub fn detect_losses(&self, flight: &[Segment], latest_acked_xmit_us: u64) -> Vec<u64> {
        flight
            .iter()
            .filter(|seg| !seg.acked && seg.xmit_time_us + self.reo_wnd_us < latest_acked_xmit_us)
            .map(|seg| seg.seq)
            .collect()
    }
}

/// The Tail Loss Probe state (§8): the probe timer and the
/// single-probe-in-flight bookkeeping around `end_seq`.
#[derive(Clone, Debug, Default)]
pub struct Tlp {
    srtt_us: u64,
    probe_in_flight: bool,
    /// `TLP.end_seq`: the highest sequence number covered by the
    /// outstanding probe. Meaningful only while a probe is in
    /// flight.
    end_seq: u64,
}

/// A probe the sender is cleared to transmit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Probe {
    /// Sequence range the probe covers: new unsent data if any,
    /// else a retransmission of the oldest outstanding segment —
    /// either way it ends at the flight's highest sequence number.
    pub end_seq: u64,
}

impl Tlp {
    pub fn new(srtt_us: u64) -> Tlp {
        Tlp {
            srtt_us,
            probe_in_flight: false,
            end_seq: 0,
        }
    }

    pub fn update_rtt(&mut self, srtt_us: u64) {
        self.srtt_us = srtt_us;
    }

    /// The probe timeout: `PTO = 2 * SRTT` (§8).
    pub fn pto_us(&self) -> u64 {
        2 * self.srtt_us
    }

    pub fn probe_in_flight(&self) -> bool {
        self.probe_in_flight
    }

    pub fn end_seq(&self) -> u64 {
        self.end_seq
    }

    /// The PTO expired: arm the one permitted probe, covering up
    /// to `flight_end_seq` (the highest sequence number
    /// transmitted so far). Returns `None` — and arms nothing —
    /// while a previous probe is still in flight: the
    /// single-probe invariant is the whole point of `end_seq`.
    pub fn on_pto_expired(&mut self, flight_end_seq: u64) -> Option<Probe> {
        if self.probe_in_flight {
            return None;
        }
        self.probe_in_flight = true;
        self.end_seq = flight_end_seq;
        Some(Probe {
            end_seq: flight_end_seq,
        })
    }

    /// An ACK arrived covering sequence numbers up to
    /// `acked_end_seq` (one past the last acknowledged sequence
    /// number). The probe is done only when the ACK reaches
    /// `end_seq` — an ACK for earlier data says nothing about
    /// the probe and leaves it in flight.
    pub fn on_ack(&mut self, acked_end_seq: u64) {
        if self.probe_in_flight && acked_end_seq >= self.end_seq {
            self.probe_in_flight = false;
        }
    }
}
