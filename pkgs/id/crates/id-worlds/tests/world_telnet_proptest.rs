//! Property-based tests for `id_worlds::world_telnet` IAC parsing, security
//! gating, and NVT view formatting (`src/world_telnet.rs`, Refs #20785).

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use id_worlds::world_telnet::{
    DO, DONT, IAC, OPT_ECHO, OPT_NAWS, OPT_SGA, OPT_TTYPE, SB, SE, TTYPE_IS, TelnetClientState,
    TelnetSecurityPolicy, WILL, WONT, format_telnet_view, initial_iac_greeting, parse_iac_stream,
};
use proptest::prelude::*;

fn escape_iac_bytes(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len() * 2);
    for &b in bytes {
        if b == IAC {
            out.push(IAC);
            out.push(IAC);
        } else {
            out.push(b);
        }
    }
    out
}

fn arb_non_iac_bytes() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(
        prop::num::u8::ANY.prop_filter("non-IAC", |&b| b != IAC),
        0..=64,
    )
}

fn arb_option_cmd() -> impl Strategy<Value = u8> {
    prop_oneof![Just(WILL), Just(WONT), Just(DO), Just(DONT)]
}

proptest! {
    #[test]
    fn security_policy_enforces_loopback_plaintext_gate_ipv4(octets in prop::array::uniform4(any::<u8>())) {
        let addr = IpAddr::V4(Ipv4Addr::from(octets));
        let strict = TelnetSecurityPolicy::default();
        let overlay = TelnetSecurityPolicy {
            allow_encrypted_overlay_plaintext: true,
        };

        prop_assert_eq!(strict.check_peer(addr).is_ok(), addr.is_loopback());
        prop_assert!(overlay.check_peer(addr).is_ok());
    }

    #[test]
    fn security_policy_enforces_loopback_plaintext_gate_ipv6(segments in prop::array::uniform8(any::<u16>())) {
        let addr = IpAddr::V6(Ipv6Addr::from(segments));
        let strict = TelnetSecurityPolicy::default();
        let overlay = TelnetSecurityPolicy {
            allow_encrypted_overlay_plaintext: true,
        };

        prop_assert_eq!(strict.check_peer(addr).is_ok(), addr.is_loopback());
        prop_assert!(overlay.check_peer(addr).is_ok());
    }

    #[test]
    fn initial_iac_greeting_matches_mode_and_strips_to_empty(line_mode in any::<bool>()) {
        let greeting = initial_iac_greeting(line_mode);
        if line_mode {
            prop_assert_eq!(greeting.clone(), vec![IAC, DO, OPT_NAWS, IAC, DO, OPT_TTYPE]);
        } else {
            prop_assert_eq!(
                greeting.clone(),
                vec![
                    IAC, WILL, OPT_ECHO, IAC, WILL, OPT_SGA, IAC, DO, OPT_NAWS, IAC, DO, OPT_TTYPE,
                ]
            );
        }

        let mut state = TelnetClientState::default();
        let payload = parse_iac_stream(&greeting, &mut state);
        prop_assert!(payload.is_empty());
        prop_assert_eq!(state, TelnetClientState::default());
    }

    #[test]
    fn parse_iac_stream_roundtrips_escaped_bytes_and_preserves_plain_bytes(
        raw in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        let escaped = escape_iac_bytes(&raw);
        let mut state = TelnetClientState::default();
        let decoded = parse_iac_stream(&escaped, &mut state);

        prop_assert_eq!(decoded, raw);
        prop_assert_eq!(state, TelnetClientState::default());
    }

    #[test]
    fn parse_iac_stream_strips_three_byte_option_commands(
        prefix in arb_non_iac_bytes(),
        cmd in arb_option_cmd(),
        opt in any::<u8>(),
        suffix in arb_non_iac_bytes(),
    ) {
        let mut wire = Vec::with_capacity(prefix.len() + 3 + suffix.len());
        wire.extend_from_slice(&prefix);
        wire.extend_from_slice(&[IAC, cmd, opt]);
        wire.extend_from_slice(&suffix);

        let mut state = TelnetClientState::default();
        let payload = parse_iac_stream(&wire, &mut state);

        let mut expected = prefix;
        expected.extend_from_slice(&suffix);
        prop_assert_eq!(payload, expected);
        prop_assert_eq!(state, TelnetClientState::default());
    }

    #[test]
    fn parse_iac_stream_naws_clamps_nonzero_and_preserves_zero_axes(
        init_width in 1u16..=240u16,
        init_height in 1u16..=100u16,
        width in any::<u16>(),
        height in any::<u16>(),
    ) {
        let mut state = TelnetClientState {
            width: init_width,
            height: init_height,
            ttype: None,
            line_mode: false,
        };
        let mut raw_naws = Vec::with_capacity(4);
        raw_naws.extend_from_slice(&width.to_be_bytes());
        raw_naws.extend_from_slice(&height.to_be_bytes());

        let mut wire = vec![IAC, SB, OPT_NAWS];
        wire.extend_from_slice(&escape_iac_bytes(&raw_naws));
        wire.extend_from_slice(&[IAC, SE]);

        let payload = parse_iac_stream(&wire, &mut state);
        prop_assert!(payload.is_empty());

        let expected_w = if width > 0 { width.min(240) } else { init_width };
        let expected_h = if height > 0 { height.min(100) } else { init_height };
        prop_assert_eq!(state.width, expected_w);
        prop_assert_eq!(state.height, expected_h);
    }

    #[test]
    fn parse_iac_stream_ttype_sanitizes_control_characters(
        raw_name in prop::collection::vec(any::<u8>(), 0..=96),
    ) {
        let mut state = TelnetClientState::default();
        let mut wire = vec![IAC, SB, OPT_TTYPE, TTYPE_IS];
        wire.extend_from_slice(&escape_iac_bytes(&raw_name));
        wire.extend_from_slice(&[IAC, SE]);

        let payload = parse_iac_stream(&wire, &mut state);
        prop_assert!(payload.is_empty());

        if let Some(name) = state.ttype {
            prop_assert!(!name.is_empty());
            prop_assert_eq!(name.as_str(), name.trim());
            prop_assert!(name.chars().all(|c| !c.is_control()));
        }
    }

    #[test]
    fn format_telnet_view_line_mode_is_escape_free_and_crlf_terminated(
        prefix in "[ -~]{0,32}",
        csi_body in "[0-9;]{0,8}",
        osc_body in "[a-zA-Z0-9 _-]{0,16}",
        suffix in "[ -~]{0,32}",
    ) {
        let raw = format!("{prefix}\x1b[{csi_body}m\x1b]0;{osc_body}\x07\u{009b}2J\n{suffix}");
        let formatted = format_telnet_view(&raw, true);

        prop_assert!(!formatted.contains('\x1b'));
        prop_assert!(!formatted.contains('\u{009b}'), "formatted output should not contain CSI");
        prop_assert!(formatted.ends_with("\r\n"));

        let bytes = formatted.as_bytes();
        for (idx, &b) in bytes.iter().enumerate() {
            if b == b'\n' {
                prop_assert!(idx > 0 && bytes[idx - 1] == b'\r');
            }
        }
    }

    #[test]
    fn format_telnet_view_plain_ascii_matches_across_modes(
        lines in prop::collection::vec("[a-zA-Z0-9 _.,:-]{1,32}", 0..=8),
    ) {
        let raw = lines.join("\n");
        let line_mode_out = format_telnet_view(&raw, true);
        let ansi_mode_out = format_telnet_view(&raw, false);

        prop_assert_eq!(line_mode_out.clone(), ansi_mode_out);
        if lines.is_empty() {
            prop_assert!(line_mode_out.is_empty());
        } else {
            let expected = format!("{}\r\n", lines.join("\r\n"));
            prop_assert_eq!(line_mode_out, expected);
        }
    }
}
