//! Live per-leg routing that joins mux credit accounting to frame scheduling.
//!
//! Stream IDs are local to one `LiveLeg`; callers must create one instance per
//! transport leg and map IDs at the broker boundary. DATA enters the scheduler
//! only after both stream and connection credit have been consumed.

use crate::serve_proxy::{ErrorReason, Frame, FrameType};
use crate::serve_proxy_mux::{AcceptOutcome, Mux};
use crate::serve_proxy_scheduler::{Scheduler, StreamPriority};

/// Credit-accounted, priority-scheduled state for one serve-proxy leg.
#[derive(Debug, Default)]
pub struct LiveLeg {
    mux: Mux,
    scheduler: Scheduler,
}

impl LiveLeg {
    /// Construct an empty per-leg route with default mux credits and scheduler queues.
    pub fn new() -> Self {
        Self::default()
    }

    /// Register the same leg-local stream with credit accounting and scheduling.
    pub fn open_stream(&mut self, stream_id: u32, priority: StreamPriority) -> bool {
        if !self.mux.open_stream(stream_id) {
            return false;
        }
        if !self.scheduler.register_stream(stream_id, priority) {
            self.mux.close_stream(stream_id);
            return false;
        }
        true
    }

    /// Account DATA against both credit windows before it becomes schedulable.
    pub fn send_data(&mut self, frame: Frame) -> Result<(), Frame> {
        if frame.ty != FrameType::Data {
            return Err(Frame::error(
                ErrorReason::ProtocolViolation,
                "live leg send_data requires a DATA frame",
            ));
        }
        match self
            .mux
            .accept_data(frame.stream_id, frame.payload.len() as u64)
        {
            AcceptOutcome::Accepted => self.scheduler.enqueue(frame),
            AcceptOutcome::UnknownStream => Err(Frame::error(
                ErrorReason::ProtocolViolation,
                "DATA frame for an unopened leg stream",
            )),
            AcceptOutcome::CreditRefused => Err(Frame::error(
                ErrorReason::CreditOverrun,
                "DATA frame exceeds granted leg credit",
            )),
        }
    }

    /// Queue a control frame other than DATA or WINDOW_UPDATE; controls remain ahead of queued DATA.
    /// Each leg has the scheduler's finite control byte/count bounds. Overflow
    /// returns a `BrokerRefused` ERROR without queuing it or evicting controls;
    /// the caller should refuse/close the offending leg.
    pub fn enqueue_control(&mut self, frame: Frame) -> Result<(), Frame> {
        if frame.ty == FrameType::Data {
            return Err(Frame::error(
                ErrorReason::ProtocolViolation,
                "DATA frame must enter through send_data",
            ));
        }
        if frame.ty == FrameType::WindowUpdate {
            return Err(Frame::error(
                ErrorReason::ProtocolViolation,
                "WINDOW_UPDATE frame must enter through apply_window_update",
            ));
        }
        self.scheduler.enqueue(frame)
    }

    /// Apply an incoming WINDOW_UPDATE to this leg's mux windows.
    pub fn apply_window_update(&mut self, frame: &Frame) -> Result<(), Frame> {
        self.mux.apply_window_update(frame)
    }

    /// Close a stream in both the credit and scheduling layers.
    pub fn close_stream(&mut self, stream_id: u32) -> bool {
        let closed = self.mux.close_stream(stream_id);
        let scheduled = self.scheduler.close_stream(stream_id);
        debug_assert_eq!(closed, scheduled);
        closed
    }

    /// Take the next frame to write to this leg's transport.
    pub fn pop_next(&mut self) -> Option<Frame> {
        self.scheduler.pop_next()
    }

    /// Number of control and DATA frames currently queued on this leg.
    pub fn queued_frames(&self) -> usize {
        self.scheduler.queued_frames()
    }

    /// Whether any control or DATA frame is currently queued for transmission.
    pub fn has_queued_frames(&self) -> bool {
        self.scheduler.queued_frames() > 0
    }

    /// Whether `stream_id` is currently open on this leg.
    pub fn is_stream_open(&self, stream_id: u32) -> bool {
        self.mux.stream_available(stream_id).is_some()
    }

    /// Remaining send credit in bytes for `stream_id`, or `None` if closed.
    pub fn stream_available(&self, stream_id: u32) -> Option<u64> {
        self.mux.stream_available(stream_id)
    }

    /// Remaining connection-wide send credit in bytes on this leg.
    pub fn connection_available(&self) -> u64 {
        self.mux.connection_available()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::LiveLeg;
    use crate::serve_proxy::{
        ErrorReason, Frame, FrameType, INITIAL_CONNECTION_CREDIT, INITIAL_STREAM_CREDIT,
    };
    use crate::serve_proxy_scheduler::StreamPriority;

    #[test]
    fn open_and_close_stream_track_liveness_and_reject_duplicates() {
        let mut leg = LiveLeg::new();
        assert!(!leg.has_queued_frames());
        assert!(!leg.is_stream_open(1));
        assert_eq!(leg.connection_available(), INITIAL_CONNECTION_CREDIT);

        assert!(leg.open_stream(1, StreamPriority::Interactive));
        assert!(leg.is_stream_open(1));
        assert_eq!(leg.stream_available(1), Some(INITIAL_STREAM_CREDIT));
        assert!(!leg.open_stream(1, StreamPriority::Interactive));

        assert!(leg.close_stream(1));
        assert!(!leg.is_stream_open(1));
        assert_eq!(leg.stream_available(1), None);
        assert!(!leg.close_stream(1));
    }

    #[test]
    fn send_data_consumes_credit_and_controls_preempt_data() {
        let mut leg = LiveLeg::new();
        assert!(leg.open_stream(1, StreamPriority::Interactive));

        let data = Frame::data(1, 1, vec![0xAB; 64]).unwrap();
        assert!(leg.send_data(data).is_ok());
        assert!(leg.has_queued_frames());
        assert_eq!(leg.queued_frames(), 1);
        assert_eq!(leg.stream_available(1), Some(INITIAL_STREAM_CREDIT - 64));
        assert_eq!(leg.connection_available(), INITIAL_CONNECTION_CREDIT - 64);

        let ping = Frame::new(FrameType::Ping, 0, 0, vec![1, 2, 3, 4]).unwrap();
        assert!(leg.enqueue_control(ping).is_ok());
        assert_eq!(leg.queued_frames(), 2);

        let first = leg.pop_next().expect("control frame should pop first");
        assert_eq!(first.ty, FrameType::Ping);
        let second = leg.pop_next().expect("data frame should pop second");
        assert_eq!(second.ty, FrameType::Data);
        assert!(!leg.has_queued_frames());
        assert!(leg.pop_next().is_none());
    }

    #[test]
    fn send_data_and_enqueue_control_reject_protocol_violations() {
        let mut leg = LiveLeg::new();
        let ping = Frame::new(FrameType::Ping, 0, 0, Vec::new()).unwrap();
        let err = leg.send_data(ping).unwrap_err();
        assert_eq!(
            err.error_reason().unwrap(),
            Some(ErrorReason::ProtocolViolation)
        );

        let unopened_data = Frame::data(3, 1, vec![1, 2, 3]).unwrap();
        let err = leg.send_data(unopened_data).unwrap_err();
        assert_eq!(
            err.error_reason().unwrap(),
            Some(ErrorReason::ProtocolViolation)
        );

        let data_for_control = Frame::data(1, 1, vec![1]).unwrap();
        let err = leg.enqueue_control(data_for_control).unwrap_err();
        assert_eq!(
            err.error_reason().unwrap(),
            Some(ErrorReason::ProtocolViolation)
        );

        let window_update = Frame::new(
            FrameType::WindowUpdate,
            0,
            0,
            1024u32.to_be_bytes().to_vec(),
        )
        .unwrap();
        let err = leg.enqueue_control(window_update).unwrap_err();
        assert_eq!(
            err.error_reason().unwrap(),
            Some(ErrorReason::ProtocolViolation)
        );
    }

    #[test]
    fn send_data_refuses_credit_overrun() {
        let mut leg = LiveLeg::new();
        assert!(leg.open_stream(1, StreamPriority::Bulk));

        // Exhaust the 64 KiB stream window in four 16 KiB DATA frames.
        for seq in 1..=4 {
            let chunk = Frame::data(1, seq, vec![0u8; 16 * 1024]).unwrap();
            assert!(leg.send_data(chunk).is_ok());
        }
        assert_eq!(leg.stream_available(1), Some(0));

        let overrun = Frame::data(1, 5, vec![1u8]).unwrap();
        let err = leg.send_data(overrun).unwrap_err();
        assert_eq!(
            err.error_reason().unwrap(),
            Some(ErrorReason::CreditOverrun)
        );
    }
}
