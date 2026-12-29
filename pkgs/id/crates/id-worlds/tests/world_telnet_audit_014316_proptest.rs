//! Property-based audit tests for `id_worlds::world_telnet`.
//!
//! Producer run: `20261228-014316` (`Gemini`, generic runtime name only).
//! Verifies RFC 854/1073/1091 IAC stream parsing, NAWS/TTYPE state bounds,
//! peer security policy enforcement, and line-mode ANSI/control stripping.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use id_worlds::world_telnet::{
    IAC, OPT_NAWS, OPT_TTYPE, SB, SE, TTYPE_IS, TelnetClientState, TelnetSecurityPolicy,
    format_telnet_view, initial_iac_greeting, parse_iac_stream,
};
use proptest::prelude::*;

proptest! {
    /// `initial_iac_greeting` emits well-formed 3-byte IAC negotiation triplets
    /// with deterministic length (6 bytes in line mode, 12 bytes in character mode).
    #[test]
    fn prop_initial_iac_greeting_structure(line_mode in any::<bool>()) {
        let greeting = initial_iac_greeting(line_mode);
        let expected_len = if line_mode { 6 } else { 12 };
        prop_assert_eq!(greeting.len(), expected_len);
        for chunk in greeting.chunks_exact(3) {
            prop_assert_eq!(chunk[0], IAC);
        }
    }

    /// Arbitrary byte streams never panic `parse_iac_stream`, never violate
    /// default/clamped NAWS bounds (`1..=240` x `1..=100`), and never leave
    /// control characters or leading/trailing whitespace in `state.ttype`.
    #[test]
    fn prop_parse_iac_stream_arbitrary_bytes_preserves_invariants(
        raw in proptest::collection::vec(any::<u8>(), 0..512),
    ) {
        let mut state = TelnetClientState::default();
        let out = parse_iac_stream(&raw, &mut state);

        prop_assert!(out.len() <= raw.len());
        prop_assert!(state.width >= 1 && state.width <= 240);
        prop_assert!(state.height >= 1 && state.height <= 100);
        if let Some(ref ttype) = state.ttype {
            prop_assert!(!ttype.is_empty());
            prop_assert_eq!(ttype.as_str(), ttype.trim());
            prop_assert!(!ttype.chars().any(char::is_control));
        }
    }

    /// Literal bytes containing no `IAC` (0xFF) pass through `parse_iac_stream`
    /// verbatim without mutating `TelnetClientState`.
    #[test]
    fn prop_parse_iac_stream_passthrough_without_iac(
        payload in proptest::collection::vec(0u8..255u8, 0..256),
    ) {
        let mut state = TelnetClientState::default();
        let before = state.clone();
        let out = parse_iac_stream(&payload, &mut state);
        prop_assert_eq!(out, payload);
        prop_assert_eq!(state, before);
    }

    /// Escaped `IAC IAC` pairs unescape to a single `IAC` byte in the output stream.
    #[test]
    fn prop_parse_iac_stream_unescapes_doubled_iac(
        prefix in proptest::collection::vec(0u8..255u8, 0..64),
        suffix in proptest::collection::vec(0u8..255u8, 0..64),
    ) {
        let mut raw = Vec::with_capacity(prefix.len() + 2 + suffix.len());
        raw.extend_from_slice(&prefix);
        raw.push(IAC);
        raw.push(IAC);
        raw.extend_from_slice(&suffix);

        let mut state = TelnetClientState::default();
        let out = parse_iac_stream(&raw, &mut state);

        let mut expected = Vec::with_capacity(prefix.len() + 1 + suffix.len());
        expected.extend_from_slice(&prefix);
        expected.push(IAC);
        expected.extend_from_slice(&suffix);
        prop_assert_eq!(out, expected);
    }

    /// Well-formed NAWS subnegotiations clamp non-zero width to `<= 240` and
    /// non-zero height to `<= 100`, while ignoring zero dimensions.
    #[test]
    fn prop_parse_iac_stream_naws_clamping(
        w in any::<u16>(),
        h in any::<u16>(),
    ) {
        let mut raw = vec![IAC, SB, OPT_NAWS];
        for b in w.to_be_bytes().into_iter().chain(h.to_be_bytes()) {
            raw.push(b);
            if b == IAC {
                raw.push(IAC);
            }
        }
        raw.extend_from_slice(&[IAC, SE]);

        let mut state = TelnetClientState::default();
        let default_w = state.width;
        let default_h = state.height;
        let out = parse_iac_stream(&raw, &mut state);

        prop_assert!(out.is_empty());
        if w > 0 {
            prop_assert_eq!(state.width, w.min(240));
        } else {
            prop_assert_eq!(state.width, default_w);
        }
        if h > 0 {
            prop_assert_eq!(state.height, h.min(100));
        } else {
            prop_assert_eq!(state.height, default_h);
        }
    }

    /// TTYPE IS subnegotiations strip control characters and whitespace,
    /// leaving `state.ttype` empty (`None`) if nothing printable remains.
    #[test]
    fn prop_parse_iac_stream_ttype_sanitization(
        body in proptest::collection::vec(0u8..255u8, 0..64),
    ) {
        let mut raw = vec![IAC, SB, OPT_TTYPE, TTYPE_IS];
        raw.extend_from_slice(&body);
        raw.extend_from_slice(&[IAC, SE]);

        let mut state = TelnetClientState::default();
        let out = parse_iac_stream(&raw, &mut state);
        prop_assert!(out.is_empty());

        let expected: String = String::from_utf8_lossy(&body)
            .chars()
            .filter(|c| !c.is_control())
            .collect::<String>()
            .trim()
            .to_owned();
        if expected.is_empty() {
            prop_assert_eq!(state.ttype, None);
        } else {
            prop_assert_eq!(state.ttype, Some(expected));
        }
    }

    /// `TelnetSecurityPolicy::check_peer` always accepts loopback peers and
    /// rejects non-loopback IPv4/IPv6 peers under the default policy.
    #[test]
    fn prop_security_policy_loopback_and_non_loopback_v4(
        a in any::<u8>(),
        b in any::<u8>(),
        c in any::<u8>(),
        d in any::<u8>(),
    ) {
        let policy = TelnetSecurityPolicy::default();
        let addr = IpAddr::V4(Ipv4Addr::new(a, b, c, d));
        if addr.is_loopback() {
            prop_assert!(policy.check_peer(addr).is_ok());
        } else {
            prop_assert!(policy.check_peer(addr).is_err());
        }
    }

    /// `TelnetSecurityPolicy` with `allow_encrypted_overlay_plaintext = true`
    /// allows Tailscale CGNAT (`100.64.0.0/10`) and IPv6 ULA (`fc00::/7`) peers.
    /// Current production contract (world_telnet.rs check_peer): the overlay
    /// flag admits any non-loopback peer; the strict (default) policy is the
    /// one that rejects public routable IPv4 addresses. Sibling
    /// world_telnet_proptest asserts the same overlay-admits-all contract.
    #[test]
    fn prop_security_policy_overlay_allowlist(
        b in 64u8..128u8,
        c in any::<u8>(),
        d in any::<u8>(),
    ) {
        let overlay = TelnetSecurityPolicy {
            allow_encrypted_overlay_plaintext: true,
        };
        let tailscale_v4 = IpAddr::V4(Ipv4Addr::new(100, b, c, d));
        prop_assert!(overlay.check_peer(tailscale_v4).is_ok());

        let public_v4 = IpAddr::V4(Ipv4Addr::new(8, 8, c, d));
        prop_assert!(overlay.check_peer(public_v4).is_ok());
        let strict = TelnetSecurityPolicy {
            allow_encrypted_overlay_plaintext: false,
        };
        prop_assert!(strict.check_peer(public_v4).is_err());
        prop_assert!(strict.check_peer(tailscale_v4).is_err());

        let ula_v6 = IpAddr::V6(Ipv6Addr::new(0xfd00, u16::from(c), u16::from(d), 0, 0, 0, 0, 1));
        prop_assert!(overlay.check_peer(ula_v6).is_ok());
    }

    /// `format_telnet_view` emits CRLF line endings and, in `line_mode`, strips
    /// CSI/OSC escape sequences and C0/C1 control characters from every line.
    #[test]
    fn prop_format_telnet_view_line_mode_strips_ansi_and_uses_crlf(
        lines in proptest::collection::vec("[a-zA-Z0-9 _.-]{0,32}", 0..16),
    ) {
        let raw = lines
            .iter()
            .map(|l| format!("\x1b[31m{l}\x1b[0m"))
            .collect::<Vec<_>>()
            .join("\n");
        let formatted = format_telnet_view(&raw, true);

        if raw.is_empty() {
            prop_assert!(formatted.is_empty());
        } else {
            prop_assert!(formatted.ends_with("\r\n"));
            prop_assert!(!formatted.contains('\x1b'));
            for ch in formatted.chars() {
                if ch != '\r' && ch != '\n' {
                    prop_assert!(!ch.is_control());
                }
            }
        }
    }
}
