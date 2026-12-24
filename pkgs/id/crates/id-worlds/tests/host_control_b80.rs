#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use id_worlds::host_control::{
    CONTROL_SOCKET_NAME, ControlRequest, ControlResponse, parse_source, socket_path,
};

#[test]
fn socket_path_and_source_key_parsing() {
    let path = socket_path(Path::new("/tmp/id-host-test"));
    assert_eq!(path.file_name().unwrap(), CONTROL_SOCKET_NAME);

    let hex_key = "ab".repeat(32);
    let parsed = parse_source(&hex_key).unwrap();
    assert_eq!(parsed, [0xab_u8; 32]);

    assert!(parse_source("too-short").is_err());
    assert!(parse_source(&"zz".repeat(32)).is_err());
}

#[test]
fn control_request_and_response_json_round_trip() {
    let req = ControlRequest::SetPinned {
        world: "world-1".to_owned(),
        pinned: true,
    };
    let req_json = serde_json::to_string(&req).unwrap();
    let req_back: ControlRequest = serde_json::from_str(&req_json).unwrap();
    assert!(matches!(
        req_back,
        ControlRequest::SetPinned {
            ref world,
            pinned: true
        } if world == "world-1"
    ));

    let resp = ControlResponse {
        ok: true,
        error: None,
        body: Some(serde_json::json!({"worlds": 2})),
    };
    let resp_json = serde_json::to_string(&resp).unwrap();
    let resp_back: ControlResponse = serde_json::from_str(&resp_json).unwrap();
    assert!(resp_back.ok);
    assert!(resp_back.error.is_none());
}
