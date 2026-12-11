#![cfg(feature = "id")]

use fleet::id_proxy::{
    DialFailure, KNOWN_ALPNS, Mode, ProxyRequest, alpn_known, check_connect_response,
    connect_request, ensure_peer_identity, select_mode,
};

#[test]
fn mode_parsing_alpn_check_and_selection_precedence() {
    assert_eq!(KNOWN_ALPNS, &["/iroh-meta/3"]);
    assert!(alpn_known(Some("/iroh-meta/3")));
    assert!(!alpn_known(Some("/other/1")));
    assert!(!alpn_known(None));

    assert_eq!(Mode::parse("1"), Some(Mode::Raw));
    assert_eq!(Mode::parse("relay-aware"), Some(Mode::RelayAware));
    assert_eq!(Mode::parse("initiator"), Some(Mode::Initiator));
    assert_eq!(Mode::parse("unknown"), None);
    assert_eq!(Mode::Initiator.number(), 3);

    let known_req = ProxyRequest {
        alpn: Some("/iroh-meta/3".to_string()),
        ..Default::default()
    };
    assert_eq!(select_mode(&known_req), Mode::Initiator);

    let raw_req = ProxyRequest {
        raw: true,
        alpn: Some("/iroh-meta/3".to_string()),
        ..Default::default()
    };
    assert_eq!(select_mode(&raw_req), Mode::Raw);

    let override_req = ProxyRequest {
        raw: true,
        mode_override: Some(Mode::RelayAware),
        ..Default::default()
    };
    assert_eq!(select_mode(&override_req), Mode::RelayAware);
}

#[test]
fn peer_identity_and_connect_response_never_downgrade() {
    let a = [7u8; 32];
    let b = [8u8; 32];
    assert!(ensure_peer_identity(&a, &a).is_ok());
    assert_eq!(
        ensure_peer_identity(&a, &b).unwrap_err(),
        DialFailure::IdentityMismatch
    );

    let req = connect_request("relay.example:443");
    assert!(req.starts_with("CONNECT relay.example:443 HTTP/1.1\r\n"));
    assert!(check_connect_response("HTTP/1.1 200 Connection Established\r\n\r\n").is_ok());
    assert_eq!(
        check_connect_response("HTTP/1.1 407 Proxy Auth Required\r\n\r\n").unwrap_err(),
        DialFailure::RelayUnreachable
    );
}
