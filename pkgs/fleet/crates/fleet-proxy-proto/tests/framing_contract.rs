#![allow(clippy::unwrap_used, clippy::expect_used)]

use fleet_proxy_proto::{
    Hello, HelloResponse, MAX_FRAME_BYTES, PROTO_LEGACY, PROTO_MAJOR, PROTO_TOO_OLD, PROTO_WINDOW,
    ServiceInfo, broker_accepts, hello_frame, hello_response_frame, is_hello_frame,
    is_proto_too_old, min_accepted_major, proto_too_old_frame, read_frame, read_typed,
    unwrap_hello, write_frame,
};
use std::collections::BTreeMap;

#[test]
fn protocol_versioning_and_hello_frames() {
    assert_eq!(PROTO_MAJOR, 1);
    assert_eq!(PROTO_LEGACY, 0);
    assert_eq!(PROTO_WINDOW, 1);
    assert_eq!(MAX_FRAME_BYTES, 64 * 1024 * 1024);
    assert_eq!(PROTO_TOO_OLD, "proto_too_old");

    assert!(broker_accepts(PROTO_MAJOR));
    assert!(broker_accepts(min_accepted_major()));
    assert!(!broker_accepts(PROTO_MAJOR + 1));

    let too_old = proto_too_old_frame(PROTO_MAJOR);
    assert!(is_proto_too_old(&too_old));
    assert!(!is_hello_frame(&too_old));

    let hello = Hello {
        proto: PROTO_MAJOR,
        client: "fleet-connect 0.1.0".to_owned(),
        capabilities: vec!["proxy-connect".to_owned()],
    };
    let hframe = hello_frame(&hello);
    assert!(is_hello_frame(&hframe));
    let unwrapped: Hello = unwrap_hello(&hframe).unwrap();
    assert_eq!(unwrapped.client, "fleet-connect 0.1.0");

    let mut services = BTreeMap::new();
    services.insert(
        "4799".to_owned(),
        ServiceInfo {
            name: "laptop-agent".to_owned(),
            version: "1.0".to_owned(),
        },
    );
    let resp_frame = hello_response_frame(&HelloResponse {
        proto: PROTO_MAJOR,
        services,
        capabilities: vec!["proxy-serve".to_owned()],
    });
    let unwrapped_resp: HelloResponse = unwrap_hello(&resp_frame).unwrap();
    assert!(unwrapped_resp.services.contains_key("4799"));
}

#[test]
fn write_frame_and_read_frame_round_trip() {
    let hello = Hello {
        proto: PROTO_MAJOR,
        client: "test-client".to_owned(),
        capabilities: vec![],
    };
    let mut buf = Vec::new();
    write_frame(&mut buf, &hello).unwrap();
    assert!(buf.len() > 8);

    let mut cur = std::io::Cursor::new(&buf);
    let val = read_frame(&mut cur).unwrap();
    assert_eq!(val["client"], "test-client");

    let mut cur2 = std::io::Cursor::new(&buf);
    let typed: Hello = read_typed(&mut cur2).unwrap();
    assert_eq!(typed.client, "test-client");
}
