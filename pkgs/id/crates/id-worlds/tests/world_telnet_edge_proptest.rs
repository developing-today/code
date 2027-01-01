//! Property-based edge-case tests for [`id_worlds::world_telnet`].
//!
//! Exercises the `#13929 Q4` plaintext security gate, initial IAC negotiation
//! greetings, RFC 1073 `NAWS` clamping and `IAC IAC` unescaping, RFC 1091
//! `TTYPE IS` control stripping, and escape-free NVT line-mode formatting.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use id_worlds::world_telnet::{
    DO, IAC, OPT_ECHO, OPT_NAWS, OPT_SGA, OPT_TTYPE, SB, SE, TTYPE_IS, TelnetClientState,
    TelnetSecurityPolicy, WILL, format_telnet_view, initial_iac_greeting, parse_iac_stream,
};
use proptest::prelude::*;

fn push_escaped_iac(dst: &mut Vec<u8>, bytes: &[u8]) {
    for &b in bytes {
        dst.push(b);
        if b == IAC {
            dst.push(IAC);
        }
    }
}

proptest! {
    #[test]
    fn telnet_security_policy_enforces_q4_loopback_gate(
        v4 in proptest::array::uniform4(any::<u8>()),
        v6 in proptest::array::uniform16(any::<u8>()),
    ) {
        let strict = TelnetSecurityPolicy::default();
        let overlay = TelnetSecurityPolicy {
            allow_encrypted_overlay_plaintext: true,
        };

        let ip4 = IpAddr::V4(Ipv4Addr::from(v4));
        let ip6 = IpAddr::V6(Ipv6Addr::from(v6));

        prop_assert_eq!(strict.check_peer(ip4).is_ok(), ip4.is_loopback());
        prop_assert_eq!(strict.check_peer(ip6).is_ok(), ip6.is_loopback());
        prop_assert!(overlay.check_peer(ip4).is_ok());
        prop_assert!(overlay.check_peer(ip6).is_ok());
    }

    #[test]
    fn initial_iac_greeting_matches_mode(line_mode in any::<bool>()) {
        let greeting = initial_iac_greeting(line_mode);
        if line_mode {
            prop_assert_eq!(greeting, vec![IAC, DO, OPT_NAWS, IAC, DO, OPT_TTYPE]);
        } else {
            prop_assert_eq!(
                greeting,
                vec![
                    IAC, WILL, OPT_ECHO, IAC, WILL, OPT_SGA, IAC, DO, OPT_NAWS, IAC, DO, OPT_TTYPE,
                ]
            );
        }
    }

    #[test]
    fn parse_iac_stream_naws_clamping_and_payload_roundtrip(
        width in any::<u16>(),
        height in any::<u16>(),
        prefix in proptest::collection::vec(any::<u8>(), 0..32),
        suffix in proptest::collection::vec(any::<u8>(), 0..32),
    ) {
        let mut state = TelnetClientState::default();
        let init_w = state.width;
        let init_h = state.height;

        let mut wire = Vec::new();
        push_escaped_iac(&mut wire, &prefix);
        wire.extend_from_slice(&[IAC, SB, OPT_NAWS]);
        let mut naws_body = Vec::with_capacity(4);
        naws_body.extend_from_slice(&width.to_be_bytes());
        naws_body.extend_from_slice(&height.to_be_bytes());
        push_escaped_iac(&mut wire, &naws_body);
        wire.extend_from_slice(&[IAC, SE]);
        push_escaped_iac(&mut wire, &suffix);

        let payload = parse_iac_stream(&wire, &mut state);
        let mut expected_payload = prefix;
        expected_payload.extend_from_slice(&suffix);
        prop_assert_eq!(payload, expected_payload);

        let expected_w = if width > 0 { width.min(240) } else { init_w };
        let expected_h = if height > 0 { height.min(100) } else { init_h };
        prop_assert_eq!(state.width, expected_w);
        prop_assert_eq!(state.height, expected_h);
    }

    #[test]
    fn parse_iac_stream_ttype_sanitizes_controls(
        name in "[a-zA-Z0-9_-]{1,24}",
        ctrl_byte in 0x00_u8..=0x1f_u8,
    ) {
        let mut state = TelnetClientState::default();
        let mut wire = vec![IAC, SB, OPT_TTYPE, TTYPE_IS];
        wire.push(ctrl_byte);
        wire.extend_from_slice(name.as_bytes());
        wire.push(ctrl_byte);
        wire.extend_from_slice(&[IAC, SE]);

        let payload = parse_iac_stream(&wire, &mut state);
        prop_assert!(payload.is_empty());
        prop_assert_eq!(state.ttype.as_deref(), Some(name.as_str()));

        // Control/whitespace-only TTYPE leaves existing ttype untouched.
        let blank = [IAC, SB, OPT_TTYPE, TTYPE_IS, b' ', b'\t', ctrl_byte, IAC, SE];
        let _ = parse_iac_stream(&blank, &mut state);
        prop_assert_eq!(state.ttype.as_deref(), Some(name.as_str()));
    }

    #[test]
    fn format_telnet_view_line_mode_is_escape_free_and_crlf(
        lines in proptest::collection::vec("[a-zA-Z0-9 .,!?_-]{0,32}", 1..8),
        color in 30_u8..=37_u8,
    ) {
        let mut raw = String::new();
        for (idx, line) in lines.iter().enumerate() {
            if idx > 0 {
                raw.push('\n');
            }
            raw.push_str(&format!("\x1b[{color}m{line}\x1b[0m\x1b]0;title\x07\u{009b}1m"));
        }

        let formatted = format_telnet_view(&raw, true);
        prop_assert!(!formatted.contains('\x1b'));
        let has_csi = formatted.contains('\u{009b}');
        prop_assert!(!has_csi);
        prop_assert!(formatted.ends_with("\r\n"));
        let stripped_lines: Vec<&str> = formatted.split("\r\n").collect();
        // Trailing "\r\n" yields one empty segment at the end.
        prop_assert_eq!(stripped_lines.len(), lines.len() + 1);
        for (got, want) in stripped_lines.iter().zip(lines.iter()) {
            prop_assert_eq!(*got, want.as_str());
        }
    }
}
