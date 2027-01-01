//! Property-based and boundary audit tests for `id_worlds::world_telnet`.
//!
//! Additive audit suite verifying the `#13929 Q4` plaintext peer security gate,
//! RFC 854/1073/1091 IAC stream parsing (`NAWS` clamping, `TTYPE` control
//! stripping, `IAC IAC` unescaping), `initial_iac_greeting`, and NVT line-mode
//! escape-free CRLF formatting.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use id_worlds::world_telnet::{
    DO, IAC, OPT_ECHO, OPT_NAWS, OPT_SGA, OPT_TTYPE, SB, SE, TTYPE_IS, TelnetClientState,
    TelnetSecurityPolicy, WILL, format_telnet_view, initial_iac_greeting, parse_iac_stream,
};
use proptest::prelude::*;

fn push_iac_escaped(buf: &mut Vec<u8>, bytes: &[u8]) {
    for &b in bytes {
        buf.push(b);
        if b == IAC {
            buf.push(IAC);
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_security_policy_loopback_and_overlay_gate(
        v4 in any::<[u8; 4]>(),
        v6 in any::<[u16; 8]>(),
    ) {
        let strict = TelnetSecurityPolicy::default();
        let overlay = TelnetSecurityPolicy {
            allow_encrypted_overlay_plaintext: true,
        };

        let ip4 = IpAddr::V4(Ipv4Addr::from(v4));
        prop_assert_eq!(strict.check_peer(ip4).is_ok(), ip4.is_loopback());
        prop_assert!(overlay.check_peer(ip4).is_ok());

        let ip6 = IpAddr::V6(Ipv6Addr::from(v6));
        prop_assert_eq!(strict.check_peer(ip6).is_ok(), ip6.is_loopback());
        prop_assert!(overlay.check_peer(ip6).is_ok());
    }

    #[test]
    fn prop_parse_iac_stream_naws_clamping_and_escaped_iac(
        prefix in prop::collection::vec(0u8..=254u8, 0..=32),
        suffix in prop::collection::vec(0u8..=254u8, 0..=32),
        w in any::<u16>(),
        h in any::<u16>(),
        include_escaped_iac in any::<bool>(),
    ) {
        let mut raw = Vec::new();
        raw.extend_from_slice(&prefix);
        if include_escaped_iac {
            raw.extend_from_slice(&[IAC, IAC]);
        }
        raw.extend_from_slice(&[IAC, SB, OPT_NAWS]);
        push_iac_escaped(&mut raw, &w.to_be_bytes());
        push_iac_escaped(&mut raw, &h.to_be_bytes());
        raw.extend_from_slice(&[IAC, SE]);
        raw.extend_from_slice(&suffix);

        let mut state = TelnetClientState::default();
        let out = parse_iac_stream(&raw, &mut state);

        let mut expected_payload = prefix;
        if include_escaped_iac {
            expected_payload.push(IAC);
        }
        expected_payload.extend_from_slice(&suffix);
        prop_assert_eq!(out, expected_payload);

        let expected_w = if w > 0 { w.min(240) } else { 80 };
        let expected_h = if h > 0 { h.min(100) } else { 24 };
        prop_assert_eq!(state.width, expected_w);
        prop_assert_eq!(state.height, expected_h);
    }

    #[test]
    fn prop_parse_iac_stream_ttype_sanitization(
        term in "[A-Za-z0-9_-]{1,32}",
        pad_left in " {0,3}",
        pad_right in " {0,3}",
    ) {
        let mut raw = vec![IAC, SB, OPT_TTYPE, TTYPE_IS];
        raw.extend_from_slice(pad_left.as_bytes());
        raw.push(0x07);
        raw.extend_from_slice(term.as_bytes());
        raw.push(0x00);
        raw.extend_from_slice(pad_right.as_bytes());
        raw.extend_from_slice(&[IAC, SE]);

        let mut state = TelnetClientState::default();
        let out = parse_iac_stream(&raw, &mut state);

        prop_assert!(out.is_empty());
        prop_assert_eq!(state.ttype.as_deref(), Some(term.as_str()));
    }

    #[test]
    fn prop_format_telnet_view_line_mode_escape_free_and_crlf(
        line_a in "[A-Za-z0-9 _.-]{0,24}",
        line_b in "[A-Za-z0-9 _.-]{0,24}",
        color in 30u8..=37u8,
    ) {
        let raw = format!(
            "\x1b[{color}m{line_a}\x1b[0m\n\x1b]0;title\x07\u{009b}1m{line_b}\x07"
        );

        let nvt = format_telnet_view(&raw, true);
        prop_assert!(!nvt.contains('\x1b'));
        // Hoisted out of prop_assert!: the '\u{009b}' brace escape is parsed
        // as a format capture by prop_assert!'s concat-based message.
        // Production: format_telnet_view strips controls in line mode via
        // strip_ansi_and_controls (world_telnet.rs:303-312).
        let has_csi = nvt.contains('\u{009b}');
        prop_assert!(!has_csi);
        prop_assert!(nvt.contains(&line_a));
        prop_assert!(nvt.contains(&line_b));
        for ch in nvt.chars() {
            prop_assert!(!ch.is_control() || ch == '\r' || ch == '\n');
        }
        for (idx, byte) in nvt.bytes().enumerate() {
            if byte == b'\n' {
                prop_assert!(idx > 0 && nvt.as_bytes().get(idx - 1) == Some(&b'\r'));
            }
        }

        let ansi = format_telnet_view(&raw, false);
        for (idx, byte) in ansi.bytes().enumerate() {
            if byte == b'\n' {
                prop_assert!(idx > 0 && ansi.as_bytes().get(idx - 1) == Some(&b'\r'));
            }
        }
    }
}

#[test]
fn initial_iac_greeting_bytes_and_client_state_defaults() {
    let state = TelnetClientState::default();
    assert_eq!(state.width, 80);
    assert_eq!(state.height, 24);
    assert!(state.ttype.is_none());
    assert!(!state.line_mode);

    assert_eq!(
        initial_iac_greeting(true),
        vec![IAC, DO, OPT_NAWS, IAC, DO, OPT_TTYPE]
    );
    assert_eq!(
        initial_iac_greeting(false),
        vec![
            IAC, WILL, OPT_ECHO, IAC, WILL, OPT_SGA, IAC, DO, OPT_NAWS, IAC, DO, OPT_TTYPE
        ]
    );
}

#[test]
fn oversized_subnegotiation_and_zero_naws_boundaries() {
    let mut state = TelnetClientState::default();

    // (0, 0) NAWS frame must leave defaults untouched.
    let zero_naws = [IAC, SB, OPT_NAWS, 0, 0, 0, 0, IAC, SE];
    assert!(parse_iac_stream(&zero_naws, &mut state).is_empty());
    assert_eq!(state.width, 80);
    assert_eq!(state.height, 24);

    // (u16::MAX, u16::MAX) NAWS frame (with 0xFF escaped as IAC IAC) clamps to (240, 100).
    let max_naws = [
        IAC, SB, OPT_NAWS, IAC, IAC, IAC, IAC, IAC, IAC, IAC, IAC, IAC, SE,
    ];
    assert!(parse_iac_stream(&max_naws, &mut state).is_empty());
    assert_eq!(state.width, 240);
    assert_eq!(state.height, 100);

    // Oversized (>512 byte) TTYPE subnegotiation must be truncated safely without panic.
    let mut big_ttype = vec![IAC, SB, OPT_TTYPE, TTYPE_IS];
    big_ttype.extend(std::iter::repeat_n(b'x', 1024));
    big_ttype.extend_from_slice(&[IAC, SE]);
    assert!(parse_iac_stream(&big_ttype, &mut state).is_empty());
    assert!(state.ttype.as_deref().is_some_and(|t| t.len() <= 512));
}
