//! Contract tests for `fleet_laptop_agent::legs`.

use std::path::PathBuf;

use fleet_laptop_agent::ladder::{Leg, LegError, Request};
use fleet_laptop_agent::legs::{
    BrokerLeg, NO_SSH_FALLBACK_ENV, TAILNET_PROXY_PORT, b64_decode, cf_access_headers, sh_quote,
    ssh_inner,
};
use serde_json::json;

#[test]
fn leg_constants_and_helpers() {
    assert_eq!(TAILNET_PROXY_PORT, 3130);
    assert_eq!(NO_SSH_FALLBACK_ENV, "LAPTOP_AGENT_NO_SSH_FALLBACK");

    assert_eq!(b64_decode("aGVsbG8="), b"hello");
    assert_eq!(b64_decode(""), b"");

    let quoted = sh_quote("a b'c");
    assert!(quoted.starts_with('\''));
    assert!(quoted.ends_with('\''));

    let inner = ssh_inner(&json!({"argv": ["echo", "hi"]}));
    assert!(!inner.is_empty());

    assert!(cf_access_headers("not-json").is_none());
    let headers = cf_access_headers(r#"{"client_id":"id-1","client_secret":"sec-1"}"#);
    assert!(headers.is_some());
}

#[test]
fn broker_leg_reports_absent_when_socket_missing() {
    let leg = BrokerLeg {
        socket: PathBuf::from("/nonexistent/path/fleet-broker-contract.sock"),
    };
    assert_eq!(leg.name(), "broker");
    let req = Request {
        method: "GET",
        path: "/health".to_string(),
        body: None,
        trip: "000000000001".to_string(),
        idempotent: true,
        direct_only: false,
    };
    assert!(matches!(leg.call(&req), Err(LegError::Absent(_))));
}
