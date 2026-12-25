//! Property-based tests for `world::native_handoff` framing/transport and
//! `world_telnet` security policy, IAC parser, and view formatting (`id-worlds`, Refs #20785).

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::os::unix::net::UnixStream;

use id_worlds::world::{HandoffFrame, HandoffRefusal, MirrorPositionReceipt, NativeLink};
use id_worlds::world_telnet::{
    DO, IAC, OPT_NAWS, OPT_TTYPE, SB, SE, TTYPE_IS, TelnetClientState, TelnetSecurityPolicy, WILL,
    format_telnet_view, initial_iac_greeting, parse_iac_stream,
};
use proptest::prelude::*;

fn arb_slug() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,15}".prop_map(String::from)
}

fn arb_handoff_refusal() -> impl Strategy<Value = HandoffRefusal> {
    prop_oneof![
        any::<u64>().prop_map(|current_epoch| HandoffRefusal::StaleEpoch { current_epoch }),
        (any::<u64>(), any::<u64>(), any::<u64>()).prop_map(
            |(replayed_position, target_position, outgoing_epoch)| {
                HandoffRefusal::BarrierPending {
                    replayed_position,
                    target_position,
                    outgoing_epoch,
                }
            }
        ),
        arb_slug().prop_map(|error| HandoffRefusal::BadPrefix { error }),
    ]
}

fn arb_handoff_frame() -> impl Strategy<Value = HandoffFrame> {
    prop_oneof![
        Just(HandoffFrame::Ping),
        Just(HandoffFrame::Pong),
        (
            arb_slug(),
            any::<u64>(),
            prop::option::of(any::<u64>()),
            prop::option::of(any::<u64>()),
        )
            .prop_map(
                |(to_holder, epoch, expires_at_ms, mirror_confirmed_position)| {
                    HandoffFrame::Initiate {
                        to_holder,
                        epoch,
                        expires_at_ms,
                        journal_prefix: Vec::new(),
                        mirror_confirmed_position,
                    }
                }
            ),
        (
            any::<u64>(),
            any::<u64>(),
            prop::option::of((any::<u64>(), any::<u64>(), arb_slug()).prop_map(
                |(position, epoch, writer)| MirrorPositionReceipt {
                    position,
                    epoch,
                    writer,
                }
            )),
        )
            .prop_map(|(epoch, replayed_position, mirror_receipt)| {
                HandoffFrame::Complete {
                    epoch,
                    replayed_position,
                    mirror_receipt,
                }
            }),
        (any::<u64>(), arb_handoff_refusal())
            .prop_map(|(epoch, reason)| HandoffFrame::Refuse { epoch, reason }),
    ]
}

proptest! {
    #[test]
    fn handoff_frame_json_and_native_link_unix_socket_roundtrip(
        frames in prop::collection::vec(arb_handoff_frame(), 1..=8),
    ) {
        let (a_stream, b_stream) = match UnixStream::pair() {
            Ok(pair) => pair,
            Err(err) => return Err(TestCaseError::fail(format!("UnixStream::pair failed: {err}"))),
        };
        let mut sender = match NativeLink::from_stream(a_stream) {
            Ok(link) => link,
            Err(err) => return Err(TestCaseError::fail(format!("from_stream a failed: {err}"))),
        };
        let mut receiver = match NativeLink::from_stream(b_stream) {
            Ok(link) => link,
            Err(err) => return Err(TestCaseError::fail(format!("from_stream b failed: {err}"))),
        };

        for frame in frames {
            // Serde JSON round-trip.
            let encoded = match serde_json::to_string(&frame) {
                Ok(s) => s,
                Err(err) => return Err(TestCaseError::fail(format!("frame serialize failed: {err}"))),
            };
            let decoded: HandoffFrame = match serde_json::from_str(&encoded) {
                Ok(f) => f,
                Err(err) => return Err(TestCaseError::fail(format!("frame deserialize failed: {err}"))),
            };
            prop_assert_eq!(&decoded, &frame);

            // NativeLink wire framing round-trip over Unix domain socketpair.
            if let Err(err) = sender.send(&frame) {
                return Err(TestCaseError::fail(format!("NativeLink::send failed: {err}")));
            }
            let received = match receiver.recv() {
                Ok(f) => f,
                Err(err) => return Err(TestCaseError::fail(format!("NativeLink::recv failed: {err}"))),
            };
            prop_assert_eq!(received, frame);
        }
    }

    #[test]
    fn telnet_security_policy_enforces_loopback_gate(
        octets in any::<[u8; 4]>(),
        allow_overlay in any::<bool>(),
    ) {
        let policy = TelnetSecurityPolicy {
            allow_encrypted_overlay_plaintext: allow_overlay,
        };
        let ipv4 = IpAddr::V4(Ipv4Addr::from(octets));
        let is_allowed = ipv4.is_loopback() || allow_overlay;
        prop_assert_eq!(policy.check_peer(ipv4).is_ok(), is_allowed);

        // IPv6 loopback is always allowed.
        prop_assert!(policy.check_peer(IpAddr::V6(Ipv6Addr::LOCALHOST)).is_ok());
    }

    #[test]
    fn telnet_parse_iac_stream_naws_clamping_ttype_and_clean_payload(
        prefix in prop::collection::vec(0x20_u8..=0x7E_u8, 0..=32),
        suffix in prop::collection::vec(0x20_u8..=0x7E_u8, 0..=32),
        raw_w in any::<u16>(),
        raw_h in any::<u16>(),
        ttype in "[A-Za-z0-9_-]{1,20}",
    ) {
        let mut raw = Vec::new();
        raw.extend_from_slice(&prefix);

        // Inject a NAWS subnegotiation, escaping any 0xFF byte per RFC 854.
        raw.extend_from_slice(&[IAC, SB, OPT_NAWS]);
        for b in raw_w.to_be_bytes().into_iter().chain(raw_h.to_be_bytes()) {
            raw.push(b);
            if b == IAC {
                raw.push(IAC);
            }
        }
        raw.extend_from_slice(&[IAC, SE]);

        // Inject a TTYPE IS subnegotiation.
        raw.extend_from_slice(&[IAC, SB, OPT_TTYPE, TTYPE_IS]);
        raw.extend_from_slice(ttype.as_bytes());
        raw.extend_from_slice(&[IAC, SE]);

        // Inject a 3-byte option negotiation that must be stripped.
        raw.extend_from_slice(&[IAC, WILL, OPT_NAWS, IAC, DO, OPT_TTYPE]);
        raw.extend_from_slice(&suffix);

        let mut state = TelnetClientState::default();
        let payload = parse_iac_stream(&raw, &mut state);

        let mut expected_payload = prefix;
        expected_payload.extend_from_slice(&suffix);
        prop_assert_eq!(payload, expected_payload);

        let expected_w = if raw_w > 0 { raw_w.min(240) } else { 80 };
        let expected_h = if raw_h > 0 { raw_h.min(100) } else { 24 };
        prop_assert_eq!(state.width, expected_w);
        prop_assert_eq!(state.height, expected_h);
        prop_assert_eq!(state.ttype.as_deref(), Some(ttype.as_str()));
    }

    #[test]
    fn telnet_greeting_and_view_formatting_invariants(
        lines in prop::collection::vec("[a-zA-Z0-9 ]{0,24}", 1..=8),
        line_mode in any::<bool>(),
    ) {
        let greeting = initial_iac_greeting(line_mode);
        prop_assert!(!greeting.is_empty());
        prop_assert_eq!(greeting[0], IAC);

        let raw_view = lines.join("\n");
        let formatted = format_telnet_view(&raw_view, line_mode);
        if line_mode {
            // Line-oriented NVT mode must never emit ANSI ESC bytes.
            prop_assert!(!formatted.as_bytes().contains(&0x1B));
        }
        // Output should never contain bare '\n' without preceding '\r' if CRLF-normalized,
        // and must always be valid UTF-8 (guaranteed by String) and non-panicking.
        prop_assert!(formatted.len() >= raw_view.len() || line_mode);
    }
}
