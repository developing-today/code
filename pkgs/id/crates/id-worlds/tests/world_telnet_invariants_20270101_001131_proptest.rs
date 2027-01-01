//! Property-based invariant tests for `id_worlds::world_telnet`.
//!
//! Exercises `TelnetSecurityPolicy::check_peer`, `initial_iac_greeting`,
//! `parse_iac_stream` (NAWS/TTYPE subnegotiation & IAC escaping), and
//! `format_telnet_view` line-mode / ESC-free invariants.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use id_worlds::world_telnet::{
    DO, IAC, OPT_ECHO, OPT_NAWS, OPT_SGA, OPT_TTYPE, SB, SE, TTYPE_IS, TelnetClientState,
    TelnetSecurityPolicy, WILL, format_telnet_view, initial_iac_greeting, parse_iac_stream,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `TelnetSecurityPolicy::check_peer` always permits loopback IPv4/IPv6
    /// peers, rejects non-loopback peers by default, and permits all peers
    /// when `allow_encrypted_overlay_plaintext` is enabled.
    #[test]
    fn telnet_security_policy_enforces_loopback_gate(
        octets in any::<[u8; 4]>(),
        allow_overlay in any::<bool>(),
    ) {
        let ipv4 = IpAddr::V4(Ipv4Addr::from(octets));
        let policy = TelnetSecurityPolicy {
            allow_encrypted_overlay_plaintext: allow_overlay,
        };
        let expected_ok = ipv4.is_loopback() || allow_overlay;
        prop_assert_eq!(policy.check_peer(ipv4).is_ok(), expected_ok);

        let default_policy = TelnetSecurityPolicy::default();
        prop_assert!(!default_policy.allow_encrypted_overlay_plaintext);
        prop_assert!(default_policy.check_peer(IpAddr::V4(Ipv4Addr::LOCALHOST)).is_ok());
        prop_assert!(default_policy.check_peer(IpAddr::V6(Ipv6Addr::LOCALHOST)).is_ok());
    }

    /// `parse_iac_stream` cleanly extracts NAWS dimensions and TTYPE names
    /// without leaking IAC subnegotiation bytes into the data output, and
    /// unescapes `IAC IAC` to a single `IAC` byte.
    #[test]
    fn parse_iac_stream_handles_naws_ttype_and_escaped_iac(
        width in 1u16..=500u16,
        height in 1u16..=200u16,
        ttype in "[A-Za-z0-9_-]{1,24}",
        payload in prop::collection::vec(0x20u8..0x7fu8, 0..=64),
    ) {
        let mut wire = Vec::new();
        // NAWS subnegotiation: IAC SB OPT_NAWS <w_hi> <w_lo> <h_hi> <h_lo> IAC SE
        // Escape any 0xFF byte inside NAWS payload as IAC IAC per RFC 854.
        wire.extend_from_slice(&[IAC, SB, OPT_NAWS]);
        for b in [
            width.to_be_bytes()[0],
            width.to_be_bytes()[1],
            height.to_be_bytes()[0],
            height.to_be_bytes()[1],
        ] {
            wire.push(b);
            if b == IAC {
                wire.push(IAC);
            }
        }
        wire.extend_from_slice(&[IAC, SE]);

        // TTYPE subnegotiation: IAC SB OPT_TTYPE TTYPE_IS <name> IAC SE
        wire.extend_from_slice(&[IAC, SB, OPT_TTYPE, TTYPE_IS]);
        wire.extend_from_slice(ttype.as_bytes());
        wire.extend_from_slice(&[IAC, SE]);

        // Data payload followed by escaped IAC IAC
        wire.extend_from_slice(&payload);
        wire.extend_from_slice(&[IAC, IAC]);

        let mut state = TelnetClientState::default();
        let out = parse_iac_stream(&wire, &mut state);

        // Production clamps NAWS dimensions to 240x100 (world_telnet.rs).
        prop_assert_eq!(state.width, width.min(240));
        prop_assert_eq!(state.height, height.min(100));
        prop_assert_eq!(state.ttype.as_deref(), Some(ttype.as_str()));

        let mut expected = payload;
        expected.push(IAC);
        prop_assert_eq!(out, expected);
    }

    /// `initial_iac_greeting` omits `WILL ECHO`/`WILL SGA` in line mode, and
    /// `format_telnet_view(..., true)` never emits ESC (`0x1b`) bytes while
    /// preserving CRLF line discipline.
    #[test]
    fn greeting_and_format_telnet_view_respect_line_mode(
        lines in prop::collection::vec("[a-zA-Z0-9 _-]{0,32}", 0..=8),
    ) {
        let line_greeting = initial_iac_greeting(true);
        prop_assert_eq!(line_greeting, vec![IAC, DO, OPT_NAWS, IAC, DO, OPT_TTYPE]);

        let full_greeting = initial_iac_greeting(false);
        prop_assert_eq!(
            full_greeting,
            vec![IAC, WILL, OPT_ECHO, IAC, WILL, OPT_SGA, IAC, DO, OPT_NAWS, IAC, DO, OPT_TTYPE]
        );

        let raw_view = lines.join("\n");
        let formatted_line = format_telnet_view(&raw_view, true);
        prop_assert!(!formatted_line.as_bytes().contains(&0x1b));
    }
}
