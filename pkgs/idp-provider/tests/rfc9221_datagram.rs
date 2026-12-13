//! RFC 9221 QUIC datagram transport tests (issue #24885).
//! Oracles: RFC 9221 §3 — `max_datagram_frame_size` (0x20) is
//! negotiated, and a zero or absent value disables datagram
//! sending; §4 — datagram sizing is bounded by the current PMTU
//! estimate and oversized datagrams are not sent; §5 — expired
//! datagrams are dropped locally under congestion-window
//! saturation rather than queued indefinitely.

use idp_provider::rfc9221::{
    DATAGRAM_FRAME_TYPE_WITH_LEN, DATAGRAM_STATE_ERROR, DatagramEndpoint, DatagramSendQueue,
    MAX_DATAGRAM_FRAME_SIZE_TP, ReceiveError, SendError, datagram_frame_len, varint_len,
};

#[test]
fn transport_parameter_id_is_rfc9221() {
    assert_eq!(MAX_DATAGRAM_FRAME_SIZE_TP, 0x20);
    assert_eq!(DATAGRAM_FRAME_TYPE_WITH_LEN, 0x31);
    assert_eq!(DATAGRAM_STATE_ERROR, 0x33);
}

#[test]
fn absent_or_zero_peer_parameter_disables_sending() {
    // Absent parameter: datagrams are not negotiated at all.
    let ep = DatagramEndpoint::new(Some(1200), None, 1200, 0);
    assert!(!ep.send_enabled());
    assert_eq!(ep.check_send(10), Err(SendError::DatagramsDisabled));

    // Explicit zero: the peer will receive no DATAGRAM frames.
    let ep = DatagramEndpoint::new(Some(1200), Some(0), 1200, 0);
    assert!(!ep.send_enabled());
    assert_eq!(ep.check_send(10), Err(SendError::DatagramsDisabled));

    // A positive value enables sending up to that frame size.
    let ep = DatagramEndpoint::new(Some(1200), Some(1200), 1200, 0);
    assert!(ep.send_enabled());
    assert_eq!(ep.check_send(10), Ok(12));
}

#[test]
fn datagram_frame_received_while_disabled_is_state_error() {
    let ep = DatagramEndpoint::new(None, Some(1200), 1200, 0);
    assert!(!ep.receive_enabled());
    let err = ep.check_receive(12).unwrap_err();
    assert_eq!(err, ReceiveError::DatagramsDisabled);
    assert_eq!(err.error_code(), DATAGRAM_STATE_ERROR);

    // Zero advertised locally disables receiving the same way.
    let ep = DatagramEndpoint::new(Some(0), Some(1200), 1200, 0);
    assert_eq!(ep.check_receive(12), Err(ReceiveError::DatagramsDisabled));
}

#[test]
fn frame_size_boundaries_follow_the_advertised_limit() {
    // Peer accepts frames up to 100 bytes: payload 97 fits with
    // the 1-byte type + 2-byte length, payload 98 does not.
    let ep = DatagramEndpoint::new(Some(100), Some(100), 1200, 0);
    assert_eq!(datagram_frame_len(97), 100);
    assert_eq!(ep.check_send(97), Ok(100));
    assert_eq!(ep.check_send(98), Err(SendError::ExceedsPeerLimit));

    // The same bound applies symmetrically to what we receive.
    assert_eq!(ep.check_receive(100), Ok(()));
    assert_eq!(
        ep.check_receive(101),
        Err(ReceiveError::ExceedsAdvertisedLimit)
    );
}

#[test]
fn varint_length_boundaries_match_rfc9000() {
    assert_eq!(varint_len(63), 1);
    assert_eq!(varint_len(64), 2);
    assert_eq!(varint_len(16_383), 2);
    assert_eq!(varint_len(16_384), 4);
    assert_eq!(varint_len(1_073_741_823), 4);
    assert_eq!(varint_len(1_073_741_824), 8);
    // A 64-byte payload needs the 2-byte length form.
    assert_eq!(datagram_frame_len(64), 1 + 2 + 64);
}

#[test]
fn pmtu_bound_rejects_oversized_datagrams() {
    // Peer allows 65,535-byte frames, but the path only carries
    // 1,200-byte packets with 50 bytes of packet overhead, so the
    // frame budget is 1,150 bytes.
    let ep = DatagramEndpoint::new(Some(65_535), Some(65_535), 1200, 50);
    assert_eq!(ep.pmtu_frame_budget(), 1150);
    assert_eq!(ep.check_send(1147), Ok(1150));
    assert_eq!(ep.check_send(1148), Err(SendError::ExceedsPathMtu));

    // A PMTU drop (path probing lowers the estimate) turns a
    // previously sendable payload into a drop, not a send.
    let mut ep = ep;
    ep.set_pmtu(512);
    assert_eq!(ep.check_send(600), Err(SendError::ExceedsPathMtu));
}

#[test]
fn oversized_datagrams_are_never_queued() {
    let ep = DatagramEndpoint::new(Some(1200), Some(1200), 1200, 0);
    let mut q = DatagramSendQueue::new();
    assert_eq!(
        q.enqueue(&ep, vec![0u8; 5000], 100),
        Err(SendError::ExceedsPeerLimit)
    );
    assert!(q.is_empty());
}

#[test]
fn expired_datagrams_drop_under_congestion_saturation() {
    let ep = DatagramEndpoint::new(Some(1200), Some(1200), 1200, 0);
    let mut q = DatagramSendQueue::new();
    q.enqueue(&ep, vec![1u8; 100], 10).unwrap();
    q.enqueue(&ep, vec![2u8; 100], 20).unwrap();

    // The congestion window is saturated (0 bytes available):
    // nothing sends, and time passes both deadlines.
    assert_eq!(q.next_sendable(5, 0), None);
    assert_eq!(q.next_sendable(25, 0), None);

    // When the window finally opens, the expired datagrams are
    // gone — dropped locally, never sent late, never retransmitted.
    assert_eq!(q.next_sendable(25, 1200), None);
    assert_eq!(q.dropped_expired(), 2);
    assert!(q.is_empty());
}

#[test]
fn live_datagrams_send_fifo_once_the_window_opens() {
    let ep = DatagramEndpoint::new(Some(1200), Some(1200), 1200, 0);
    let mut q = DatagramSendQueue::new();
    q.enqueue(&ep, vec![1u8; 100], 100).unwrap();
    q.enqueue(&ep, vec![2u8; 100], 100).unwrap();

    // Frame is 103 bytes; a 102-byte window cannot carry it.
    assert_eq!(q.next_sendable(1, 102), None);
    assert_eq!(q.len(), 2);

    let (payload, frame_len) = q.next_sendable(1, 103).unwrap();
    assert_eq!(frame_len, 103);
    assert_eq!(payload, vec![1u8; 100]);
    let (payload, _) = q.next_sendable(1, 1200).unwrap();
    assert_eq!(payload, vec![2u8; 100]);
    assert_eq!(q.dropped_expired(), 0);
}

#[test]
fn purge_expired_counts_only_deadline_passed() {
    let ep = DatagramEndpoint::new(Some(1200), Some(1200), 1200, 0);
    let mut q = DatagramSendQueue::new();
    q.enqueue(&ep, vec![1u8; 10], 10).unwrap();
    q.enqueue(&ep, vec![2u8; 10], 11).unwrap();
    // At tick 10 the first datagram is expired (now >= deadline),
    // the second is still live.
    assert_eq!(q.purge_expired(10), 1);
    assert_eq!(q.len(), 1);
    assert_eq!(q.dropped_expired(), 1);
}
