#![allow(clippy::unwrap_used, clippy::expect_used)]

use fleet_proxy_proto::mux::{
    CAP_PROXY_MUX, DEFAULT_STREAM_TIMEOUT, INITIAL_STREAM_WINDOW_BYTES, MAX_DATA_PAYLOAD_BYTES,
    MAX_STREAM_TIMEOUT, MUX_IDLE_EXIT_S, MUX_KEEPALIVE_S, OpenIntent, RST_CANCELLED,
    RST_PORT_NOT_SERVED, RST_PROTOCOL_ERROR, RST_TIMEOUT, RST_TUNNEL_LOST, StreamCeiling,
    StreamFrame, StreamId, StreamWindow, is_stream_frame, mux_negotiated, parse_stream_frame,
};
use std::time::Duration;

#[test]
fn mux_constants_negotiation_and_stream_frames() {
    assert_eq!(CAP_PROXY_MUX, "proxy-mux");
    assert_eq!(MAX_DATA_PAYLOAD_BYTES, 64 * 1024);
    assert_eq!(INITIAL_STREAM_WINDOW_BYTES, 256 * 1024);
    assert_eq!(DEFAULT_STREAM_TIMEOUT, Duration::from_secs(10));
    assert_eq!(MAX_STREAM_TIMEOUT, Duration::from_secs(15));
    assert_eq!(MUX_KEEPALIVE_S, 180);
    assert_eq!(MUX_IDLE_EXIT_S, 3600);
    assert!(!RST_CANCELLED.is_empty());
    assert!(!RST_TIMEOUT.is_empty());
    assert!(!RST_TUNNEL_LOST.is_empty());
    assert!(!RST_PORT_NOT_SERVED.is_empty());
    assert!(!RST_PROTOCOL_ERROR.is_empty());

    assert!(mux_negotiated(
        &[CAP_PROXY_MUX.to_owned()],
        &[CAP_PROXY_MUX.to_owned()]
    ));
    assert!(!mux_negotiated(&[CAP_PROXY_MUX.to_owned()], &[]));

    let sid = StreamId::client(1).unwrap();
    assert!(sid.is_client_initiated());
    assert!(StreamId::client(2).is_err());

    let open = StreamFrame::open_request(sid, 4800, "GET", "/health", Some("t1".to_owned()));
    open.validate().unwrap();
    assert_eq!(open.stream(), Some(sid));
    assert!(matches!(
        open.intent().unwrap(),
        Some(OpenIntent::Request { .. })
    ));

    let data = StreamFrame::data(sid, b"payload", true).unwrap();
    data.validate().unwrap();
    assert_eq!(
        data.payload().unwrap().as_deref(),
        Some(b"payload".as_slice())
    );

    let json_val = serde_json::to_value(&data).unwrap();
    assert!(is_stream_frame(&json_val));
    let parsed = parse_stream_frame(&json_val).unwrap();
    assert_eq!(parsed.stream(), Some(sid));
}

#[test]
fn mux_stream_window_and_ceiling() {
    let mut win = StreamWindow::new();
    assert_eq!(win.send_credit(), INITIAL_STREAM_WINDOW_BYTES);
    win.send(1024).unwrap();
    assert_eq!(win.send_credit(), INITIAL_STREAM_WINDOW_BYTES - 1024);
    win.grant(512);
    assert_eq!(win.send_credit(), INITIAL_STREAM_WINDOW_BYTES - 512);

    win.receive(256).unwrap();
    let _ = win.consume(256);

    let ceiling = StreamCeiling::new(DEFAULT_STREAM_TIMEOUT).unwrap();
    assert_eq!(ceiling.timeout(), DEFAULT_STREAM_TIMEOUT);
    assert!(StreamCeiling::new(Duration::from_secs(999)).is_err());
}
