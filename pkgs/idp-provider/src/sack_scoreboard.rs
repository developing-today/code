//! RFC 6675 SACK scoreboard: `IsLost()`, `SetPipe()`, and
//! `NextSeg()` with the RescueRxt tail-loss rescue (issue #25087).
//!
//! Oracle: RFC 6675 — §4 defines `IsLost (SeqNum)`: a segment is
//! considered lost when at least `DupThresh` discontiguous segments
//! with higher sequence numbers have been SACKed. §5.1 defines
//! `SetPipe ()`: Pipe is the number
//! of segments estimated to be outstanding in the network —
//! segments sent but not cumulatively ACKed and not SACKed; a
//! rescue retransmission in flight adds one. §5.2 defines
//! `NextSeg ()`, the rules that pick the next segment to transmit:
//! Rule 1 prefers new data while Pipe is below the congestion
//! window, Rule 2 retransmits the oldest lost segment not yet
//! retransmitted, and the RescueRxt rule retransmits the oldest
//! unacknowledged segment exactly once when a SACK for the tail
//! segment (HighData) shows the segments below it can never reach
//! DupThresh — the tail-loss case DupThresh cannot detect.
//!
//! Simplification, stated once: this model counts unit segments
//! (sequence numbers are segment indices starting at 1), so the
//! RFC's byte arithmetic `(DupThresh - 1) * SMSS` reduces to the
//! segment-count form. The algorithms' decision structure —
//! threshold, pipe accounting, rule order, rescue-once guard — is
//! the RFC's.

/// The number of discontiguous SACKed segments above a segment
/// that marks it lost (RFC 6675 §3, `DupThresh`).
pub const DUP_THRESH: usize = 3;

/// Per-segment scoreboard state (RFC 6675 §3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Segment {
    /// The receiver has SACKed this segment.
    sacked: bool,
    /// This segment has been retransmitted at least once.
    rexmit: bool,
}

/// What `NextSeg()` decided to transmit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NextSeg {
    /// Rule 1: send the first unsent segment (its sequence number).
    NewData(u64),
    /// Rule 2: retransmit this lost segment.
    Retransmit(u64),
    /// RescueRxt rule: retransmit this oldest unacknowledged
    /// segment as a tail-loss rescue.
    Rescue(u64),
    /// Nothing may be transmitted now.
    None,
}

/// A SACK scoreboard over unit segments `1..=high_data`.
#[derive(Clone, Debug, Default)]
pub struct Scoreboard {
    /// Segments by index; `segments[n - 1]` is segment `n`.
    segments: Vec<Segment>,
    /// Highest cumulative ACK point: segments `<= high_ack` are
    /// cumulatively acknowledged (RFC 6675 `HighAck`).
    high_ack: u64,
    /// Highest segment retransmitted so far (`HighRxt`).
    high_rxt: u64,
    /// HighData at the time of the last rescue retransmission
    /// (`RescueRxt`); the rescue fires at most once per tail.
    rescue_rxt: u64,
    /// Whether a rescue retransmission is currently outstanding
    /// (sent, not yet SACKed or cumulatively ACKed).
    rescue_outstanding: bool,
    /// Cached result of the last `set_pipe()` computation (`Pipe`).
    pipe: usize,
}

impl Scoreboard {
    /// An empty scoreboard: nothing sent, nothing ACKed.
    pub fn new() -> Self {
        Self::default()
    }

    /// The highest segment sent so far (RFC 6675 `HighData`).
    pub fn high_data(&self) -> u64 {
        self.segments.len() as u64
    }

    /// The highest cumulatively ACKed segment (`HighAck`).
    pub fn high_ack(&self) -> u64 {
        self.high_ack
    }

    /// The highest retransmitted segment (`HighRxt`).
    pub fn high_rxt(&self) -> u64 {
        self.high_rxt
    }

    /// The current Pipe estimate, as of the last `set_pipe()`.
    pub fn pipe(&self) -> usize {
        self.pipe
    }

    /// Record sending segment `seq` for the first time. Segments
    /// must be sent in order: `seq` must be `high_data() + 1`.
    pub fn on_send(&mut self, seq: u64) {
        assert_eq!(
            seq,
            self.high_data() + 1,
            "segments are sent in order in this model"
        );
        self.segments.push(Segment::default());
    }

    /// Record a cumulative ACK through `seq` (here simply
    /// `HighAck = seq`). SACK state
    /// at or below the point is subsumed; an outstanding rescue at
    /// or below the point is discharged.
    pub fn on_cumulative_ack(&mut self, seq: u64) {
        assert!(seq <= self.high_data(), "cannot ACK unsent data");
        let rescue = self.rescue_segment();
        if seq > self.high_ack {
            self.high_ack = seq;
        }
        if self.rescue_outstanding && rescue <= self.high_ack {
            self.rescue_outstanding = false;
        }
    }

    /// Record a SACK block covering `first..=last` (inclusive).
    /// A SACK of the rescue segment discharges the outstanding
    /// rescue.
    pub fn on_sack(&mut self, first: u64, last: u64) {
        assert!(first >= 1 && first <= last && last <= self.high_data());
        for seq in first..=last {
            self.segments[(seq - 1) as usize].sacked = true;
        }
        if self.rescue_outstanding {
            let rescue = self.rescue_segment();
            if (first..=last).contains(&rescue) {
                self.rescue_outstanding = false;
            }
        }
    }

    /// Whether segment `seq` is marked SACKed.
    pub fn is_sacked(&self, seq: u64) -> bool {
        seq >= 1 && seq <= self.high_data() && self.segments[(seq - 1) as usize].sacked
    }

    /// Whether segment `seq` has been retransmitted.
    pub fn is_rexmit(&self, seq: u64) -> bool {
        seq >= 1 && seq <= self.high_data() && self.segments[(seq - 1) as usize].rexmit
    }

    fn rescue_segment(&self) -> u64 {
        self.high_ack + 1
    }

    /// RFC 6675 §4 `IsLost (SeqNum)`: true when at least
    /// `DupThresh` segments above `seq` are marked SACKed or have
    /// been retransmitted. Cumulatively ACKed segments are never
    /// lost.
    pub fn is_lost(&self, seq: u64) -> bool {
        if seq <= self.high_ack || seq > self.high_data() {
            return false;
        }
        let above = (seq + 1..=self.high_data())
            .filter(|&s| self.segments[(s - 1) as usize].sacked)
            .count();
        above >= DUP_THRESH
    }

    /// RFC 6675 §5.1 `SetPipe ()`: recompute and return Pipe — the
    /// segments in `(HighAck, HighData]` that are not SACKed, plus
    /// one while a rescue retransmission is outstanding.
    pub fn set_pipe(&mut self) -> usize {
        let mut pipe = (self.high_ack + 1..=self.high_data())
            .filter(|&s| !self.segments[(s - 1) as usize].sacked)
            .count();
        if self.rescue_outstanding {
            pipe += 1;
        }
        self.pipe = pipe;
        pipe
    }

    /// Record the (re)transmission of segment `seq` chosen by
    /// `next_seg`: marks the segment retransmitted and updates
    /// `HighRxt`; a rescue choice arms the rescue bookkeeping.
    pub fn on_transmit(&mut self, choice: NextSeg) {
        match choice {
            NextSeg::NewData(seq) => self.on_send(seq),
            NextSeg::Retransmit(seq) => {
                self.segments[(seq - 1) as usize].rexmit = true;
                self.high_rxt = self.high_rxt.max(seq);
            }
            NextSeg::Rescue(seq) => {
                debug_assert_eq!(seq, self.rescue_segment());
                self.segments[(seq - 1) as usize].rexmit = true;
                self.high_rxt = self.high_rxt.max(seq);
                self.rescue_rxt = self.high_data();
                self.rescue_outstanding = true;
            }
            NextSeg::None => {}
        }
    }

    /// RFC 6675 §5.2 `NextSeg ()`: pick the next segment to
    /// transmit, given the congestion window `cwnd` (in segments)
    /// and whether unsent data remains (`has_unsent`). Call
    /// `set_pipe()` first so Pipe is current.
    ///
    /// - Rule 1: unsent data and Pipe < cwnd → new data.
    /// - Rule 2: the oldest segment that `IsLost()` and has not
    ///   been retransmitted → retransmit it.
    /// - RescueRxt rule: the tail segment (HighData) is SACKed,
    ///   the oldest unacknowledged segment is not SACKed, and no
    ///   rescue has fired for this tail yet → rescue it, once.
    /// - Otherwise nothing.
    pub fn next_seg(&self, cwnd: usize, has_unsent: bool) -> NextSeg {
        if has_unsent && self.pipe < cwnd {
            return NextSeg::NewData(self.high_data() + 1);
        }
        for seq in self.high_ack + 1..=self.high_data() {
            let seg = &self.segments[(seq - 1) as usize];
            if !seg.sacked && !seg.rexmit && self.is_lost(seq) {
                return NextSeg::Retransmit(seq);
            }
        }
        let oldest_unacked = self.rescue_segment();
        if self.high_data() > self.high_ack
            && self.is_sacked(self.high_data())
            && !self.is_sacked(oldest_unacked)
            && !self.is_rexmit(oldest_unacked)
            && self.rescue_rxt != self.high_data()
        {
            return NextSeg::Rescue(oldest_unacked);
        }
        NextSeg::None
    }
}
