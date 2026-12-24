#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use id_worlds::host_control::{
    CONTROL_SOCKET_NAME, ControlRequest, ControlResponse, parse_source, socket_path,
};

#[test]
fn host_control_socket_path_source_parsing_and_serde_round_trip() {
    assert_eq!(CONTROL_SOCKET_NAME, "host.sock");
    assert_eq!(
        socket_path(Path::new("/tmp/id-host")),
        Path::new("/tmp/id-host/host.sock")
    );

    let key_hex = "ab".repeat(32);
    assert_eq!(parse_source(&key_hex).unwrap(), [0xABu8; 32]);
    assert!(parse_source("not-hex").is_err());
    assert!(parse_source("abcd").is_err());

    let req = ControlRequest::Inspect {
        world: "lobby".to_owned(),
    };
    let json = serde_json::to_string(&req).unwrap();
    let decoded: ControlRequest = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded, req);

    let resp = ControlResponse {
        ok: true,
        error: None,
        body: Some(serde_json::json!({"world": "lobby"})),
    };
    let resp_json = serde_json::to_string(&resp).unwrap();
    let decoded_resp: ControlResponse = serde_json::from_str(&resp_json).unwrap();
    assert_eq!(decoded_resp, resp);
}
