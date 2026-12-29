//! Property-based integration tests for `id_worlds::world_telnet`.
//!
//! Covers `TelnetSecurityPolicy::check_peer` loopback vs overlay plaintext
//! gate, `initial_iac_greeting` line-mode vs interactive IAC negotiation,
//! `parse_iac_stream` IAC escape decoding (`IAC IAC`), `NAWS` dimension
//! clamping (`1..=240`, `1..=100`, ignoring zero dimensions), `TTYPE IS`
//! control-character stripping, and `format_telnet_view` CRLF line endings
//! and escape-free NVT line mode.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use id_worlds::world_telnet::{
    DO, IAC, OPT_ECHO, OPT_NAWS, OPT_SGA, OPT_TTYPE, SB, SE, TTYPE_IS, TelnetClientState,
    TelnetSecurityPolicy, WILL, format_telnet_view, initial_iac_greeting, parse_iac_stream,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `TelnetSecurityPolicy::check_peer` always permits loopback IPv4/IPv6
    /// addresses, rejects non-loopback peers when `allow_encrypted_overlay_plaintext`
    /// is `false`, and accepts any peer when explicitly allowed.
    #[test]
    fn prop_security_policy_loopback_and_overlay_gate(
        octets in [any::<u8>(), any::<u8>(), any::<u8>(), any::<u8>()],
        allow_overlay in any::<bool>(),
    ) {
        let addr = IpAddr::V4(Ipv4Addr::from(octets));
        let policy = TelnetSecurityPolicy {
            allow_encrypted_overlay_plaintext: allow_overlay,
        };
        let expected_ok = addr.is_loopback() || allow_overlay;
        prop_assert_eq!(policy.check_peer(addr).is_ok(), expected_ok);

        // IPv6 loopback is always permitted regardless of overlay flag.
        let v6_lo = IpAddr::V6(Ipv6Addr::LOCALHOST);
        prop_assert!(policy.check_peer(v6_lo).is_ok());

        // IPv6 unspecified is non-loopback and obeys `allow_overlay`.
        let v6_unspec = IpAddr::V6(Ipv6Addr::UNSPECIFIED);
        prop_assert_eq!(policy.check_peer(v6_unspec).is_ok(), allow_overlay);
    }

    /// `initial_iac_greeting` emits valid 3-byte IAC option triples, always
    /// requesting `DO NAWS` and `DO TTYPE`, and omitting `WILL ECHO` / `WILL SGA`
    /// in line mode.
    #[test]
    fn prop_initial_iac_greeting_structure(line_mode in any::<bool>()) {
        let greeting = initial_iac_greeting(line_mode);
        prop_assert_eq!(greeting.len() % 3, 0);
        for chunk in greeting.chunks_exact(3) {
            prop_assert_eq!(chunk[0], IAC);
            prop_assert!(chunk[1] == WILL || chunk[1] == DO);
        }
        prop_assert!(greeting.windows(3).any(|w| w == [IAC, DO, OPT_NAWS]));
        prop_assert!(greeting.windows(3).any(|w| w == [IAC, DO, OPT_TTYPE]));
        prop_assert_eq!(
            greeting.windows(3).any(|w| w == [IAC, WILL, OPT_ECHO]),
            !line_mode,
        );
        prop_assert_eq!(
            greeting.windows(3).any(|w| w == [IAC, WILL, OPT_SGA]),
            !line_mode,
        );
    }

    /// Plain payload bytes without `IAC` pass through `parse_iac_stream`
    /// verbatim, and doubled `IAC IAC` bytes decode to a single `IAC` byte
    /// without mutating `TelnetClientState`.
    #[test]
    fn prop_parse_iac_stream_escapes_and_plain_bytes(
        raw in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        let mut wire = Vec::with_capacity(raw.len() * 2);
        for &b in &raw {
            wire.push(b);
            if b == IAC {
                wire.push(IAC);
            }
        }
        let mut state = TelnetClientState::default();
        let before = state.clone();
        let decoded = parse_iac_stream(&wire, &mut state);
        prop_assert_eq!(decoded, raw);
        prop_assert_eq!(state, before);
    }

    /// RFC 1073 `NAWS` subnegotiations clamp non-zero widths to `<= 240` and
    /// non-zero heights to `<= 100`, while leaving zero dimensions untouched,
    /// and emit no payload bytes.
    #[test]
    fn prop_parse_iac_stream_naws_clamping(
        width in any::<u16>(),
        height in any::<u16>(),
    ) {
        let mut state = TelnetClientState::default();
        let default_w = state.width;
        let default_h = state.height;

        let mut frame = vec![IAC, SB, OPT_NAWS];
        for b in width.to_be_bytes().into_iter().chain(height.to_be_bytes()) {
            frame.push(b);
            if b == IAC {
                frame.push(IAC);
            }
        }
        frame.extend_from_slice(&[IAC, SE]);

        let payload = parse_iac_stream(&frame, &mut state);
        prop_assert!(payload.is_empty());
        prop_assert_eq!(state.width, if width > 0 { width.min(240) } else { default_w });
        prop_assert_eq!(state.height, if height > 0 { height.min(100) } else { default_h });
    }

    /// RFC 1091 `TTYPE IS` subnegotiations strip control characters, trim
    /// surrounding whitespace, update `state.ttype` when non-empty, and never
    /// leak subnegotiation bytes into payload output.
    #[test]
    fn prop_parse_iac_stream_ttype_sanitization(
        prefix_spaces in 0_usize..=3,
        name in "[A-Za-z0-9_-]{1,24}",
        suffix_spaces in 0_usize..=3,
    ) {
        let mut frame = vec![IAC, SB, OPT_TTYPE, TTYPE_IS];
        frame.extend(std::iter::repeat_n(b' ', prefix_spaces));
        frame.push(0x07); // BEL control byte must be stripped
        frame.extend_from_slice(name.as_bytes());
        frame.push(0x1b); // ESC control byte must be stripped
        frame.extend(std::iter::repeat_n(b' ', suffix_spaces));
        frame.extend_from_slice(&[IAC, SE]);

        let mut state = TelnetClientState::default();
        let payload = parse_iac_stream(&frame, &mut state);
        prop_assert!(payload.is_empty());
        prop_assert_eq!(state.ttype.as_deref(), Some(name.as_str()));
    }

    /// `format_telnet_view` terminates every output line with `\r\n` and in
    /// `line_mode = true` strips all ESC (`0x1B`), CSI (`\u{009B}`), and other
    /// control characters (except `\r` and `\n` line terminators).
    #[test]
    fn prop_format_telnet_view_crlf_and_escape_free_line_mode(
        lines in prop::collection::vec("[A-Za-z0-9 .,:-]{0,32}", 0..=6),
        ansi_code in 30_u8..=37,
    ) {
        let styled: String = lines
            .iter()
            .map(|l| format!("\x1b[{ansi_code}m{l}\x1b[0m"))
            .collect::<Vec<_>>()
            .join("\n");

        let nvt = format_telnet_view(&styled, true);
        prop_assert!(!nvt.contains('\x1b'));
        prop_assert!(!nvt.contains('\u{009b}'), "expected the asserted condition to hold");
        if !nvt.is_empty() {
            prop_assert!(nvt.ends_with("\r\n"));
        }
        for ch in nvt.chars() {
            if ch.is_control() {
                prop_assert!(ch == '\r' || ch == '\n');
            }
        }
    }
}
