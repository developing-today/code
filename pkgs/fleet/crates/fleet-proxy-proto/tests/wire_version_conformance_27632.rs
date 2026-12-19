//! Bounded wire-frame and protocol-version conformance vectors for
//! `fleet-proxy-proto` (Refs #27632, #27622, #20785).
//!
//! Written source contract: `pkgs/fleet/crates/fleet-proxy-proto/src/lib.rs`
//! (8-byte big-endian length prefix, `MAX_FRAME_BYTES` ceiling, N/N-1
//! `PROTO_MAJOR`/`PROTO_WINDOW` acceptance window, `proto_too_old` error frame).

use fleet_proxy_proto::{
    MAX_FRAME_BYTES, PROTO_LEGACY, PROTO_MAJOR, PROTO_TOO_OLD, PROTO_WINDOW, ProtoError, Request,
    Response, broker_accepts, is_hello_frame, is_proto_too_old, min_accepted_major,
    proto_too_old_frame, read_frame, read_typed, unwrap_hello, write_frame,
};
use serde_json::json;
use std::io::Cursor;

#[test]
fn version_window_truth_table_accepts_only_n_and_n_minus_one() {
    let cases = [
        (PROTO_LEGACY, true),
        (PROTO_MAJOR, true),
        (PROTO_MAJOR + 1, false),
        (2, false),
        (100, false),
        (u32::MAX, false),
    ];
    for (major, expected) in cases {
        assert_eq!(
            broker_accepts(major),
            expected,
            "broker_accepts({major}) mismatch (window={PROTO_WINDOW}, major={PROTO_MAJOR})"
        );
    }
    assert_eq!(min_accepted_major(), PROTO_MAJOR - PROTO_WINDOW);
}

#[test]
fn proto_too_old_frame_envelope_round_trips_and_avoids_underflow() {
    let frame_cases = [
        (0u32, 0u32),
        (PROTO_MAJOR, PROTO_MAJOR - PROTO_WINDOW),
        (3u32, 3 - PROTO_WINDOW),
    ];
    for (broker_major, expected_min) in frame_cases {
        let frame = proto_too_old_frame(broker_major);
        assert!(is_proto_too_old(&frame));
        assert!(!is_hello_frame(&frame));
        assert_eq!(frame["error"], PROTO_TOO_OLD);
        assert_eq!(frame["min_proto"], expected_min);
        assert_eq!(frame["proto"], broker_major);

        let mut buf = Vec::new();
        assert!(write_frame(&mut buf, &frame).is_ok());
        let decoded = read_frame(&mut Cursor::new(buf));
        assert!(decoded.is_ok());
        assert_eq!(decoded.ok().as_ref(), Some(&frame));
    }
}

#[test]
fn read_frame_rejects_eof_truncation_oversize_and_invalid_json() {
    // Empty stream -> Closed
    assert!(matches!(
        read_frame(&mut Cursor::new(Vec::<u8>::new())),
        Err(ProtoError::Closed)
    ));

    // Truncated length prefix (7 bytes instead of 8) -> Closed
    assert!(matches!(
        read_frame(&mut Cursor::new(vec![0u8; 7])),
        Err(ProtoError::Closed)
    ));

    // Truncated payload (declared 10 bytes, only 4 available) -> Closed
    let mut short_body = Vec::new();
    short_body.extend_from_slice(&10u64.to_be_bytes());
    short_body.extend_from_slice(b"{\"a\"");
    assert!(matches!(
        read_frame(&mut Cursor::new(short_body)),
        Err(ProtoError::Closed)
    ));

    // Oversize length prefixes (exact boundary +1 and u64::MAX saturation)
    for bad_len in [(MAX_FRAME_BYTES as u64) + 1, u64::MAX] {
        let err = read_frame(&mut Cursor::new(bad_len.to_be_bytes().to_vec()));
        match err {
            Err(ProtoError::Oversize(reported)) => {
                let expected = bad_len.min(usize::MAX as u64) as usize;
                assert_eq!(reported, expected);
            }
            other => panic!("expected Oversize for len={bad_len}, got {other:?}"),
        }
    }

    // Invalid UTF-8 / malformed JSON payload -> BadFrame
    for raw in [&b"{not-json"[..], &b""[..], &[0xff, 0xfe]] {
        let mut frame = Vec::new();
        frame.extend_from_slice(&(raw.len() as u64).to_be_bytes());
        frame.extend_from_slice(raw);
        assert!(
            matches!(
                read_frame(&mut Cursor::new(frame)),
                Err(ProtoError::BadFrame(_))
            ),
            "expected BadFrame for payload {raw:?}"
        );
    }
}

#[test]
fn typed_decode_and_hello_unwrap_reject_shape_mismatches() {
    // Valid Request round-trip with additive transport fields
    let req = Request {
        method: "POST".to_owned(),
        path: "/v1/claim".to_owned(),
        body: Some(json!({"task": 42})),
        port: Some(4799),
        token_file: Some("/run/tok".to_owned()),
        trip: Some("trip-1".to_owned()),
        transport: Some("ts".to_owned()),
        cf_ok: Some(false),
        ctx: None,
    };
    let mut buf = Vec::new();
    assert!(write_frame(&mut buf, &req).is_ok());
    let decoded_req: Result<Request, ProtoError> = read_typed(&mut Cursor::new(&buf));
    assert_eq!(decoded_req.ok().as_ref(), Some(&req));

    // Wrong target type for the same frame -> BadFrame
    let wrong: Result<Response, ProtoError> = read_typed(&mut Cursor::new(&buf));
    assert!(matches!(wrong, Err(ProtoError::BadFrame(_))));

    // Hello unwrap rejects missing key or non-object payload
    assert!(matches!(
        unwrap_hello::<Request>(&json!({"status": 200})),
        Err(ProtoError::BadFrame(_))
    ));
    assert!(!is_hello_frame(&json!({"hello": "not-an-object"})));
    assert!(!is_hello_frame(&json!({"hello": [1, 2, 3]})));
}
