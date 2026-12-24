#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::net::{IpAddr, Ipv4Addr};

use id_worlds::world_telnet::{
    IAC, OPT_NAWS, OPT_TTYPE, SB, SE, TTYPE_IS, TelnetClientState, TelnetSecurityPolicy,
    format_telnet_view, initial_iac_greeting, parse_iac_stream,
};

#[test]
fn telnet_security_policy_allows_loopback_and_blocks_public_by_default() {
    let default_policy = TelnetSecurityPolicy::default();
    assert!(
        default_policy
            .check_peer(IpAddr::V4(Ipv4Addr::LOCALHOST))
            .is_ok()
    );
    assert!(
        default_policy
            .check_peer(IpAddr::V4(Ipv4Addr::new(192, 0, 2, 10)))
            .is_err()
    );

    let overlay_policy = TelnetSecurityPolicy {
        allow_encrypted_overlay_plaintext: true,
    };
    assert!(
        overlay_policy
            .check_peer(IpAddr::V4(Ipv4Addr::new(192, 0, 2, 10)))
            .is_ok()
    );
}

#[test]
fn iac_stream_parses_naws_ttype_and_escapes_doubled_iac() {
    assert!(!initial_iac_greeting(false).is_empty());

    let mut state = TelnetClientState::default();
    let mut stream = vec![
        IAC, SB, OPT_NAWS, 0, 120, 0, 40, IAC, SE, IAC, SB, OPT_TTYPE, TTYPE_IS, b'x', b't', b'e',
        b'r', b'm', IAC, SE, b'h', b'i', IAC, IAC,
    ];
    let payload = parse_iac_stream(&stream, &mut state);
    assert_eq!(state.width, 120);
    assert_eq!(state.height, 40);
    assert_eq!(state.ttype.as_deref(), Some("xterm"));
    assert_eq!(payload, vec![b'h', b'i', IAC]);

    stream.clear();
    let plain = format_telnet_view(
        "hello
world",
        true,
    );
    assert!(plain.contains("hello"));
    assert!(plain.contains("world"));
}
