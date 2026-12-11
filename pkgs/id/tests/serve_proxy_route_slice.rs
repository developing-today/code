//! Integration oracles for live serve-proxy mux/leg routing (#14918).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id::serve_proxy::{Frame, FrameType};
use id::serve_proxy_leg::{PairedLegSide, route_paired_frame};
use id::serve_proxy_mux::StreamIdMap;
use id::serve_proxy_route::LiveLeg;
use id::serve_proxy_scheduler::StreamPriority;
use proptest::prelude::*;
use std::collections::VecDeque;

// Oracle: a per-leg FIFO admits at most 256 controls and 1 MiB of header +
// payload bytes. Refusal is atomic; dequeue (not transport write) frees capacity.
const CONTROL_COUNT: usize = 256;
const CONTROL_BYTES: usize = 1024 * 1024;

fn ping(payload: Vec<u8>) -> Frame {
    Frame::new(FrameType::Ping, 0, 0, payload).unwrap()
}

fn window_update(stream_id: u32, amount: u32) -> Frame {
    Frame::new(
        FrameType::WindowUpdate,
        stream_id,
        0,
        amount.to_be_bytes().to_vec(),
    )
    .unwrap()
}

#[test]
fn mapped_stream_zero_control_flood_is_bounded_and_drain_releases_capacity() {
    let mut source = LiveLeg::default();
    let mut destination = LiveLeg::new();
    let mapping = StreamIdMap::default();
    assert!(destination.open_stream(1, StreamPriority::Bulk));
    destination
        .send_data(Frame::data(1, 0, vec![42]).unwrap())
        .unwrap();
    let credit = destination.connection_available();
    for index in 0..CONTROL_COUNT {
        route_paired_frame(
            &mut source,
            &mut destination,
            &mapping,
            PairedLegSide::Left,
            ping(index.to_be_bytes().to_vec()),
        )
        .unwrap();
    }
    let error = route_paired_frame(
        &mut source,
        &mut destination,
        &mapping,
        PairedLegSide::Right,
        ping(vec![]),
    )
    .unwrap_err();
    assert_eq!(
        error.error_reason().unwrap(),
        Some(id::serve_proxy::ErrorReason::BrokerRefused)
    );
    assert_eq!(destination.queued_frames(), CONTROL_COUNT + 1);
    assert_eq!(destination.connection_available(), credit);
    // Capacity is local: the opposite leg remains writable.
    source.enqueue_control(ping(vec![])).unwrap();
    assert_eq!(
        destination.pop_next(),
        Some(ping(0usize.to_be_bytes().to_vec()))
    );
    destination.enqueue_control(ping(vec![99])).unwrap();
    for index in 1..CONTROL_COUNT {
        assert_eq!(
            destination.pop_next(),
            Some(ping(index.to_be_bytes().to_vec()))
        );
    }
    assert_eq!(destination.pop_next(), Some(ping(vec![99])));
    assert_eq!(destination.pop_next().unwrap().ty, FrameType::Data);
    assert_eq!(destination.pop_next(), None);
}

#[test]
fn control_byte_limit_rejects_atomically_including_frames_bypassing_codec() {
    // Oracle: exactly 1 MiB is admitted; an extra header is refused, then the
    // same frame fits after dequeue. Public Frame fields cannot bypass the cap.
    let mut leg = LiveLeg::default();
    let frame = ping(vec![1; 256 * 1024 - id::serve_proxy::HEADER_BYTES]);
    for _ in 0..4 {
        leg.enqueue_control(frame.clone()).unwrap();
    }
    assert!(leg.enqueue_control(ping(vec![])).is_err());
    assert_eq!(leg.queued_frames(), 4);
    assert_eq!(leg.pop_next(), Some(frame.clone()));
    leg.enqueue_control(frame).unwrap();
    assert!(
        leg.enqueue_control(Frame {
            ty: FrameType::Ping,
            stream_id: 0,
            seq: 0,
            payload: vec![0; CONTROL_BYTES + 1]
        })
        .is_err()
    );
    assert_eq!(leg.queued_frames(), 4);
    while leg.pop_next().is_some() {}
    leg.enqueue_control(ping(vec![])).unwrap();
}

#[test]
fn enqueue_control_rejects_window_update_without_credit_or_queue_changes() {
    // Oracle: WINDOW_UPDATE is a source-leg credit mutation, never a control
    // frame; rejection preserves both mux windows and never emits the frame.
    let mut leg = LiveLeg::new();
    assert!(leg.open_stream(1, StreamPriority::Bulk));
    leg.send_data(Frame::data(1, 0, vec![0; 4]).unwrap())
        .unwrap();
    let before_stream = leg.stream_available(1);
    let before_connection = leg.connection_available();

    let error = leg.enqueue_control(window_update(1, 4)).unwrap_err();
    assert_eq!(
        error.error_reason().unwrap(),
        Some(id::serve_proxy::ErrorReason::ProtocolViolation)
    );
    assert_eq!(leg.stream_available(1), before_stream);
    assert_eq!(leg.connection_available(), before_connection);
    assert_eq!(leg.queued_frames(), 1);
    assert_eq!(leg.pop_next().unwrap().ty, FrameType::Data);
    assert_eq!(leg.pop_next(), None);

    leg.enqueue_control(ping(vec![])).unwrap();
    assert_eq!(leg.pop_next(), Some(ping(vec![])));
}

#[test]
fn paired_window_update_still_grants_credit_on_the_source_leg() {
    // Oracle: a valid paired WINDOW_UPDATE replenishes only source-leg credit
    // and is consumed rather than forwarded to the destination leg.
    let mut source = LiveLeg::new();
    let mut destination = LiveLeg::new();
    assert!(source.open_stream(1, StreamPriority::Bulk));
    assert!(destination.open_stream(2, StreamPriority::Bulk));
    let mut stream_ids = StreamIdMap::default();
    assert!(stream_ids.register(1, 2));
    source
        .send_data(Frame::data(1, 0, vec![0; 4]).unwrap())
        .unwrap();
    let destination_credit = destination.stream_available(2);

    route_paired_frame(
        &mut source,
        &mut destination,
        &stream_ids,
        PairedLegSide::Left,
        window_update(1, 4),
    )
    .unwrap();

    assert_eq!(
        source.stream_available(1),
        Some(id::serve_proxy::INITIAL_STREAM_CREDIT)
    );
    assert_eq!(destination.stream_available(2), destination_credit);
    assert_eq!(destination.queued_frames(), 0);
}

proptest! {
    /// Oracle: independent bounded FIFO model, including byte/count admission,
    /// atomic rejection, payload order, and capacity reuse after any dequeue.
    #[test]
    fn control_queue_matches_bounded_fifo_model(
        events in prop::collection::vec((any::<bool>(), 0u8..3, any::<u8>()), 0..600)
    ) {
        let mut leg = LiveLeg::default();
        let mut model = VecDeque::new();
        let mut bytes = 0;
        for (drain, size, value) in events {
            if drain {
                let expected: Option<Frame> = model.pop_front();
                if let Some(frame) = &expected { bytes -= id::serve_proxy::HEADER_BYTES + frame.payload.len(); }
                prop_assert_eq!(leg.pop_next(), expected);
            } else {
                let frame = ping(vec![value; [0, 8192, 256 * 1024][size as usize]]);
                let cost = id::serve_proxy::HEADER_BYTES + frame.payload.len();
                let accepted = model.len() < CONTROL_COUNT && cost <= CONTROL_BYTES - bytes;
                let result = leg.enqueue_control(frame.clone());
                prop_assert_eq!(result.is_ok(), accepted);
                if accepted { bytes += cost; model.push_back(frame); }
                else { prop_assert_eq!(result.unwrap_err().error_reason().unwrap(), Some(id::serve_proxy::ErrorReason::BrokerRefused)); }
            }
            prop_assert_eq!(leg.queued_frames(), model.len());
            prop_assert!(bytes <= CONTROL_BYTES);
            prop_assert!(model.len() <= CONTROL_COUNT);
        }
        while let Some(frame) = model.pop_front() { prop_assert_eq!(leg.pop_next(), Some(frame)); }
        prop_assert_eq!(leg.pop_next(), None);
    }
}

#[test]
fn controls_preempt_data_and_priority_and_round_robin_are_composed() {
    // Oracle: the scheduler contract is control FIFO, then interactive,
    // then bulk; within a class each stream gets one frame per turn.
    let mut leg = LiveLeg::new();
    for (id, priority) in [
        (1, StreamPriority::Interactive),
        (3, StreamPriority::Interactive),
        (2, StreamPriority::Bulk),
    ] {
        assert!(leg.open_stream(id, priority));
    }
    leg.send_data(Frame::data(1, 1, vec![1]).unwrap()).unwrap();
    leg.send_data(Frame::data(1, 2, vec![2]).unwrap()).unwrap();
    leg.send_data(Frame::data(3, 1, vec![3]).unwrap()).unwrap();
    leg.send_data(Frame::data(2, 1, vec![4]).unwrap()).unwrap();
    leg.enqueue_control(Frame::new(FrameType::Ping, 0, 0, Vec::new()).unwrap())
        .unwrap();

    assert_eq!(leg.pop_next().unwrap().ty, FrameType::Ping);
    let frame = leg.pop_next().unwrap();
    assert_eq!((frame.stream_id, frame.seq), (1, 1));
    let frame = leg.pop_next().unwrap();
    assert_eq!((frame.stream_id, frame.seq), (3, 1));
    let frame = leg.pop_next().unwrap();
    assert_eq!((frame.stream_id, frame.seq), (1, 2));
    assert_eq!(leg.pop_next().unwrap().stream_id, 2);
    assert_eq!(leg.pop_next(), None);
}

#[test]
fn credit_refusal_does_not_queue_data_or_consume_connection_credit() {
    // Oracle: rejected DATA leaves mux windows untouched and is not emitted.
    let mut leg = LiveLeg::new();
    assert!(leg.open_stream(1, StreamPriority::Bulk));
    let payload = vec![0; 16 * 1024];
    for seq in 0..4 {
        leg.send_data(Frame::data(1, seq, payload.clone()).unwrap())
            .unwrap();
    }
    let before_connection = leg.connection_available();
    let error = leg
        .send_data(Frame::data(1, 4, payload).unwrap())
        .unwrap_err();
    assert_eq!(
        error.error_reason().unwrap(),
        Some(id::serve_proxy::ErrorReason::CreditOverrun)
    );
    assert_eq!(leg.stream_available(1), Some(0));
    assert_eq!(leg.connection_available(), before_connection);
    assert_eq!(leg.queued_frames(), 4);
}

#[test]
fn close_discards_scheduled_frames_and_rejects_later_data() {
    // Oracle: closing removes scheduler state and mux state together.
    let mut leg = LiveLeg::new();
    assert!(leg.open_stream(5, StreamPriority::Interactive));
    leg.send_data(Frame::data(5, 0, vec![9]).unwrap()).unwrap();
    assert!(leg.close_stream(5));
    assert!(!leg.close_stream(5));
    assert_eq!(leg.stream_available(5), None);
    assert_eq!(leg.queued_frames(), 0);
    let error = leg
        .send_data(Frame::data(5, 1, vec![10]).unwrap())
        .unwrap_err();
    assert_eq!(
        error.error_reason().unwrap(),
        Some(id::serve_proxy::ErrorReason::ProtocolViolation)
    );
}
