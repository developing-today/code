//! Property-based tests for `world_ssh` target parsing, serve options,
//! tunnel protocol setup, and kitty/input-framing reply filtering.
//!
//! Audited modules (Wave 5, run `20261223-232302`):
//! - `src/world_ssh.rs`
//! - `src/world_ssh/explorer.rs`
//! - `src/world_ssh/form_io.rs`
//! - `src/world_ssh/form_prompt.rs`
//! - `src/world_ssh/kitty.rs`
//!
//! Refs #20785

#![cfg(feature = "ssh")]
use std::str::FromStr;
use std::time::Instant;

use id_worlds::input_framing::{InputAssembler, Limits, ReplyDisposition, ReplyFilter};
use id_worlds::world_ssh::{
    SSH_HOST_KEY_FILE, SSH_TUNNEL_ALPN, SshServeOptions, SshTarget, SshTunnelProtocol,
    WORLD_EXEC_COMMAND,
};
use proptest::prelude::*;

/// One-shot filter mirroring `world_ssh::kitty::VerifyFilter`: consumes only
/// the first `CSI ? <digits> u` flags report while outstanding and forwards
/// every other token unchanged.
#[derive(Debug)]
struct OneShotKittyFlagsFilter {
    outstanding: bool,
    seen_flags: Option<u32>,
}

impl OneShotKittyFlagsFilter {
    fn new() -> Self {
        Self {
            outstanding: true,
            seen_flags: None,
        }
    }

    fn parse_flags(token: &[u8]) -> Option<u32> {
        let body = token.strip_prefix(b"\x1b[?")?.strip_suffix(b"u")?;
        if body.is_empty() || !body.iter().all(u8::is_ascii_digit) {
            return None;
        }
        body.iter().try_fold(0_u32, |acc, &digit| {
            acc.checked_mul(10)?.checked_add(u32::from(digit - b'0'))
        })
    }
}

impl ReplyFilter for OneShotKittyFlagsFilter {
    fn classify(&mut self, token: &[u8]) -> ReplyDisposition {
        if self.outstanding
            && let Some(flags) = Self::parse_flags(token)
        {
            self.outstanding = false;
            self.seen_flags = Some(flags);
            return ReplyDisposition::Consume;
        }
        ReplyDisposition::Forward
    }
}

fn valid_ident() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._-]{1,24}"
}

fn valid_ipv6_literal() -> impl Strategy<Value = String> {
    prop::collection::vec("[0-9a-f]{1,4}", 2..=6).prop_map(|parts| parts.join(":"))
}

proptest! {
    #[test]
    fn ssh_target_parses_user_host_and_port_roundtrip(
        user in valid_ident(),
        host in valid_ident(),
        port in 1_u16..=u16::MAX,
    ) {
        let formatted = format!("{user}@{host}:{port}");
        let parsed = SshTarget::from_str(&formatted);
        prop_assert!(parsed.is_ok(), "expected valid SshTarget for {formatted}");
        if let Ok(target) = parsed {
            prop_assert_eq!(target.user, user);
            prop_assert_eq!(target.host, host);
            prop_assert_eq!(target.port, port);
        }
    }

    #[test]
    fn ssh_target_defaults_user_to_id_and_port_to_22(host in valid_ident()) {
        let parsed = SshTarget::from_str(&host);
        prop_assert!(parsed.is_ok(), "expected valid default SshTarget for {host}");
        if let Ok(target) = parsed {
            prop_assert_eq!(target.user, "id");
            prop_assert_eq!(target.host, host);
            prop_assert_eq!(target.port, 22);
        }
    }

    #[test]
    fn ssh_target_parses_bracketed_ipv6_with_optional_port(
        user in valid_ident(),
        v6 in valid_ipv6_literal(),
        port in prop::option::of(1_u16..=u16::MAX),
    ) {
        let text = match port {
            Some(p) => format!("{user}@[{v6}]:{p}"),
            None => format!("{user}@[{v6}]"),
        };
        let parsed = SshTarget::from_str(&text);
        prop_assert!(parsed.is_ok(), "expected valid IPv6 SshTarget for {text}");
        if let Ok(target) = parsed {
            prop_assert_eq!(target.user, user);
            prop_assert_eq!(target.host, v6);
            prop_assert_eq!(target.port, port.unwrap_or(22));
        }
    }

    #[test]
    fn ssh_target_rejects_unbracketed_ipv6(
        v6 in valid_ipv6_literal().prop_filter("multi-colon", |s| s.matches(':').count() >= 2),
    ) {
        prop_assert!(SshTarget::from_str(&v6).is_err());
    }

    #[test]
    fn ssh_target_rejects_port_zero_and_out_of_range(
        host in valid_ident(),
        overflow_port in 65536_u32..=131_072_u32,
    ) {
        prop_assert!(SshTarget::from_str(&format!("{host}:0")).is_err(), "expected match");
        prop_assert!(SshTarget::from_str(&format!("{host}:{overflow_port}")).is_err(), "expected match");
    }

    #[test]
    fn ssh_target_rejects_whitespace_control_or_slash(
        prefix in "[a-z]{1,6}",
        suffix in "[a-z]{1,6}",
        bad in prop::sample::select(vec![' ', '\t', '\n', '\r', '/', '\x00', '\x1b']),
    ) {
        let bad_user = format!("{prefix}{bad}{suffix}@example.com:22");
        let bad_host = format!("id@{prefix}{bad}{suffix}:22");
        prop_assert!(SshTarget::from_str(&bad_user).is_err());
        prop_assert!(SshTarget::from_str(&bad_host).is_err());
    }

    #[test]
    fn ssh_tunnel_protocol_deferred_accepts_single_port(port in 1_u16..=u16::MAX) {
        let (_proto, cell) = SshTunnelProtocol::deferred();
        prop_assert_eq!(cell.get().copied(), None);
        prop_assert!(cell.set(port).is_ok());
        prop_assert_eq!(cell.get().copied(), Some(port));
        let _direct = SshTunnelProtocol::with_port(port);
    }

    #[test]
    fn input_assembler_chunk_split_invariance_for_printable_ascii(
        payload in prop::collection::vec(0x20_u8..=0x7e_u8, 1..64),
        split_at in 0_usize..64,
    ) {
        let now = Instant::now();
        let mut whole = InputAssembler::new(Limits::default());
        let whole_tokens = whole.push(&payload, now);
        prop_assert!(whole_tokens.is_ok());
        prop_assert!(whole.finish().is_ok());

        let idx = split_at.min(payload.len());
        let mut split = InputAssembler::new(Limits::default());
        let first = split.push(&payload[..idx], now);
        let second = split.push(&payload[idx..], now);
        prop_assert!(first.is_ok());
        prop_assert!(second.is_ok());
        prop_assert!(split.finish().is_ok());

        if let (Ok(w), Ok(mut a), Ok(b)) = (whole_tokens, first, second) {
            a.extend(b);
            prop_assert_eq!(w, a);
        }
    }

    #[test]
    fn kitty_flags_reply_filter_consumes_first_report_and_preserves_surrounding_keys(
        before in prop::collection::vec(b'a'..=b'z', 0..16),
        after in prop::collection::vec(b'A'..=b'Z', 0..16),
        flags in 0_u32..=31_u32,
    ) {
        let now = Instant::now();
        let reply = format!("\x1b[?{flags}u");
        let mut stream = Vec::with_capacity(before.len() + reply.len() + after.len());
        stream.extend_from_slice(&before);
        stream.extend_from_slice(reply.as_bytes());
        stream.extend_from_slice(&after);

        let mut assembler = InputAssembler::new(Limits::default());
        let mut filter = OneShotKittyFlagsFilter::new();
        let emitted = assembler.push_filtered(&stream, now, &mut filter);
        prop_assert!(emitted.is_ok());
        prop_assert!(assembler.finish().is_ok());
        prop_assert_eq!(filter.seen_flags, Some(flags));
        prop_assert!(!filter.outstanding);

        if let Ok(tokens) = emitted {
            let flattened: Vec<u8> = tokens.into_iter().flatten().collect();
            let mut expected = before;
            expected.extend_from_slice(&after);
            prop_assert_eq!(flattened, expected);
        }
    }
}

#[test]
fn ssh_constants_and_default_options_are_stable() {
    assert_eq!(SSH_HOST_KEY_FILE, ".ssh-host-key");
    assert_eq!(SSH_TUNNEL_ALPN, b"/id-ssh-tunnel/1");
    assert_eq!(WORLD_EXEC_COMMAND, "id-world/1");
    assert!(!SshServeOptions::default().kitty_keyboard);

    let now = Instant::now();
    let mut assembler = InputAssembler::new(Limits::default());
    let pushed = assembler.push(b"\x1b[", now);
    assert!(pushed.is_ok());
    assert!(assembler.finish().is_err());
}
