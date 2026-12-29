//! Cross-module property-based tests for `node_control`, `host_opener`, and
//! `world_telnet` (`id-worlds` audit batch `20261223-203357`).

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use id_worlds::world_telnet::{
    DO, DONT, IAC, OPT_NAWS, OPT_TTYPE, SB, SE, TTYPE_IS, TelnetClientState, TelnetSecurityPolicy,
    WILL, WONT, format_telnet_view, initial_iac_greeting, parse_iac_stream,
};
use proptest::prelude::*;

fn push_iac_escaped(buf: &mut Vec<u8>, byte: u8) {
    buf.push(byte);
    if byte == IAC {
        buf.push(IAC);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `TelnetSecurityPolicy::check_peer` admits an IP address iff it is a
    /// loopback address or `allow_encrypted_overlay_plaintext` is enabled.
    #[test]
    fn telnet_security_policy_loopback_gate(
        octets in prop::array::uniform4(any::<u8>()),
        use_v6_loopback in any::<bool>(),
        allow_overlay in any::<bool>(),
    ) {
        let addr = if use_v6_loopback {
            IpAddr::V6(Ipv6Addr::LOCALHOST)
        } else {
            IpAddr::V4(Ipv4Addr::from(octets))
        };
        let policy = TelnetSecurityPolicy {
            allow_encrypted_overlay_plaintext: allow_overlay,
        };
        let expected_ok = addr.is_loopback() || allow_overlay;
        prop_assert_eq!(policy.check_peer(addr).is_ok(), expected_ok);
    }

    /// `parse_iac_stream` preserves plain data bytes, unescapes `IAC IAC` to a
    /// single `0xFF`, and strips 3-byte option commands without leaking them
    /// into the payload.
    #[test]
    fn telnet_iac_stream_preserves_plain_payload_and_escapes_iac(
        prefix in prop::collection::vec(0_u8..=254, 0..=24),
        suffix in prop::collection::vec(0_u8..=254, 0..=24),
        cmd in prop::sample::select(vec![WILL, WONT, DO, DONT]),
        opt in 0_u8..=254,
        include_escaped_iac in any::<bool>(),
    ) {
        let mut raw = Vec::new();
        raw.extend_from_slice(&prefix);
        raw.extend_from_slice(&[IAC, cmd, opt]);
        if include_escaped_iac {
            raw.extend_from_slice(&[IAC, IAC]);
        }
        raw.extend_from_slice(&suffix);

        let mut state = TelnetClientState::default();
        let out = parse_iac_stream(&raw, &mut state);

        let mut expected = prefix;
        if include_escaped_iac {
            expected.push(IAC);
        }
        expected.extend_from_slice(&suffix);
        prop_assert_eq!(out, expected);

        let line_greet = initial_iac_greeting(true);
        let char_greet = initial_iac_greeting(false);
        prop_assert_eq!(line_greet.first().copied(), Some(IAC));
        prop_assert_eq!(char_greet.first().copied(), Some(IAC));
        prop_assert!(line_greet.len() < char_greet.len());
    }

    /// RFC 1073 `NAWS` subnegotiation clamps nonzero dimensions to `(240, 100)`
    /// while ignoring zero dimensions; RFC 1091 `TTYPE_IS` strips control bytes
    /// and updates `state.ttype` when non-empty.
    #[test]
    fn telnet_naws_and_ttype_subnegotiation_clamping(
        w in 0_u16..=600,
        h in 0_u16..=300,
        ttype in "[A-Za-z0-9_-]{1,20}",
    ) {
        let mut raw = vec![IAC, SB, OPT_NAWS];
        for b in w.to_be_bytes() {
            push_iac_escaped(&mut raw, b);
        }
        for b in h.to_be_bytes() {
            push_iac_escaped(&mut raw, b);
        }
        raw.extend_from_slice(&[IAC, SE]);

        raw.extend_from_slice(&[IAC, SB, OPT_TTYPE, TTYPE_IS]);
        raw.extend_from_slice(ttype.as_bytes());
        raw.extend_from_slice(&[IAC, SE]);

        let mut state = TelnetClientState::default();
        let payload = parse_iac_stream(&raw, &mut state);
        prop_assert!(payload.is_empty());
        prop_assert_eq!(state.width, if w > 0 { w.min(240) } else { 80 });
        prop_assert_eq!(state.height, if h > 0 { h.min(100) } else { 24 });
        prop_assert_eq!(state.ttype.as_deref(), Some(ttype.as_str()));
    }

    /// `format_telnet_view(..., true)` emits CRLF line endings with zero bare
    /// LF bytes and zero ANSI ESC (`0x1b`) bytes.
    #[test]
    fn telnet_format_view_crlf_and_line_mode_escape_free(
        lines in prop::collection::vec("[A-Za-z0-9 _.:-]{0,24}", 1..=6),
    ) {
        let joined = lines
            .iter()
            .map(|l| format!("\x1b[32m{l}\x1b[0m"))
            .collect::<Vec<_>>()
            .join("\n");
        let rendered = format_telnet_view(&joined, true);
        prop_assert!(!rendered.contains('\x1b'));
        let bytes = rendered.as_bytes();
        for (idx, &b) in bytes.iter().enumerate() {
            if b == b'\n' {
                prop_assert!(idx > 0 && bytes[idx - 1] == b'\r');
            }
        }
    }
}

#[cfg(unix)]
proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    /// `NodeControl` exposes the host root, handles `ControlRequest::List`, and
    /// refuses `ControlRequest::Inspect` for any unknown world name;
    /// `HostedOpener` preserves `host()` / `storage()` references.
    #[test]
    fn node_control_and_hosted_opener_root_and_unknown_inspect(
        unknown_world in "missing-[a-z0-9]{1,12}",
    ) {
        use std::sync::Arc;

        use id_worlds::host::HostLifecycle;
        use id_worlds::host_control::ControlRequest;
        use id_worlds::host_opener::HostedOpener;
        use id_worlds::node_control::NodeControl;
        use id_worlds::world::{WorldCore, WorldHandle, WorldLimits};
        use id_worlds::world_hub::{OpenFuture, WorldHub, WorldOpener};
        use id_worlds::world_session::WorldService;

        struct NoopOpener;
        impl WorldOpener for NoopOpener {
            fn open(&self, _name: &str, _create: bool) -> OpenFuture<'_> {
                Box::pin(async { Err(anyhow::anyhow!("noop")) })
            }
            fn exists(&self, _name: &str) -> bool { false }
            fn list(&self) -> Vec<String> { Vec::new() }
            fn durable(&self) -> bool { false }
        }

        let Ok(rt) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        else {
            return Err(TestCaseError::fail("failed to build tokio runtime"));
        };

        let result: Result<(), TestCaseError> = rt.block_on(async {
            let Ok(dir) = tempfile::tempdir() else {
                return Err(TestCaseError::fail("failed to create tempdir"));
            };
            let Ok(host) = HostLifecycle::open(dir.path()) else {
                return Err(TestCaseError::fail("failed to open HostLifecycle"));
            };
            let host = Arc::new(host);
            let opener = HostedOpener::new(NoopOpener, Arc::clone(&host));
            prop_assert!(Arc::ptr_eq(opener.host(), &host));
            let _storage_ref: &NoopOpener = opener.storage();
            prop_assert!(!format!("{opener:?}").is_empty(), "expected match");

            let Ok(core) = WorldCore::new("main", WorldLimits::default()) else {
                return Err(TestCaseError::fail("failed to construct WorldCore"));
            };
            let handle = WorldHandle::spawn(core);
            let hub = WorldHub::single(WorldService::new(handle, None));
            let ctrl = NodeControl::new(hub, host, None);
            prop_assert_eq!(ctrl.root(), dir.path());

            let list_resp = ctrl.handle(ControlRequest::List).await;
            prop_assert!(list_resp.ok);
            prop_assert!(list_resp.body.is_some());

            let inspect_resp = ctrl
                .handle(ControlRequest::Inspect {
                    world: unknown_world,
                })
                .await;
            prop_assert!(!inspect_resp.ok);
            prop_assert!(inspect_resp.error.is_some());
            Ok(())
        });
        result?;
    }
}
