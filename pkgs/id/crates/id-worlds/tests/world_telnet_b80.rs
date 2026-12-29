#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::net::{IpAddr, Ipv4Addr};

use id_worlds::world_telnet::{
    IAC, OPT_NAWS, OPT_TTYPE, SB, SE, TTYPE_IS, TelnetClientState, TelnetSecurityPolicy,
    format_telnet_view, initial_iac_greeting, parse_iac_stream,
};

#[test]
fn telnet_security_policy_allows_loopback_and_refuses_public_ip() {
    let policy = TelnetSecurityPolicy {
        allow_encrypted_overlay_plaintext: false,
    };
    assert!(policy.check_peer(IpAddr::V4(Ipv4Addr::LOCALHOST)).is_ok());
    assert!(
        policy
            .check_peer(IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8)))
            .is_err()
    );
}

#[test]
fn parses_naws_and_ttype_iac_subnegotiations_and_formats_view() {
    let greeting = initial_iac_greeting(false);
    assert!(greeting.contains(&IAC));

    let mut state = TelnetClientState::default();
    let mut raw = vec![
        IAC, SB, OPT_NAWS, 0, 120, 0, 40, IAC, SE, IAC, SB, OPT_TTYPE, TTYPE_IS,
    ];
    raw.extend_from_slice(b"xterm-256color");
    raw.extend_from_slice(&[IAC, SE]);
    raw.extend_from_slice(b"hello");

    let text = parse_iac_stream(&raw, &mut state);
    assert_eq!(text, b"hello");
    assert_eq!(state.width, 120);
    assert_eq!(state.height, 40);
    assert_eq!(state.ttype.as_deref(), Some("xterm-256color"));

    let formatted = format_telnet_view("line1\nline2", true);
    assert!(formatted.contains("\r\n"));
}
