//! Property-based tests for `id_worlds::world_ssh::SshTarget`.

#![cfg(feature = "ssh")]

use id_worlds::world_ssh::SshTarget;
use proptest::prelude::*;

fn arb_user() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._-]{1,20}"
}

fn arb_hostname() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9.-]{1,24}".prop_filter("non-bracketed host", |h| !h.starts_with('['))
}

fn arb_ipv6() -> impl Strategy<Value = String> {
    (any::<u16>(), any::<u16>(), any::<u16>(), any::<u16>())
        .prop_map(|(a, b, c, d)| format!("{a:x}:{b:x}::{c:x}:{d:x}"))
}

proptest! {
    #[test]
    fn parses_host_only_with_default_user_and_port(host in arb_hostname()) {
        let parsed: SshTarget = host
            .parse()
            .map_err(|err| TestCaseError::fail(format!("failed to parse {host:?}: {err}")))?;
        prop_assert_eq!(parsed.user, "id");
        prop_assert_eq!(parsed.host, host);
        prop_assert_eq!(parsed.port, 22);
    }

    #[test]
    fn parses_explicit_user_host_and_port(
        user in arb_user(),
        host in arb_hostname(),
        port in 1u16..=u16::MAX,
    ) {
        let raw = format!("{user}@{host}:{port}");
        let parsed: SshTarget = raw
            .parse()
            .map_err(|err| TestCaseError::fail(format!("failed to parse {raw:?}: {err}")))?;
        prop_assert_eq!(parsed.user, user);
        prop_assert_eq!(parsed.host, host);
        prop_assert_eq!(parsed.port, port);
    }

    #[test]
    fn parses_bracketed_ipv6_with_optional_user_and_port(
        user in prop::option::of(arb_user()),
        ipv6 in arb_ipv6(),
        port in prop::option::of(1u16..=u16::MAX),
    ) {
        let mut raw = String::new();
        if let Some(ref u) = user {
            raw.push_str(u);
            raw.push('@');
        }
        raw.push('[');
        raw.push_str(&ipv6);
        raw.push(']');
        if let Some(p) = port {
            raw.push(':');
            raw.push_str(&p.to_string());
        }

        let parsed: SshTarget = raw
            .parse()
            .map_err(|err| TestCaseError::fail(format!("failed to parse {raw:?}: {err}")))?;
        prop_assert_eq!(parsed.user, user.unwrap_or_else(|| "id".to_owned()));
        prop_assert_eq!(parsed.host, ipv6);
        prop_assert_eq!(parsed.port, port.unwrap_or(22));
    }

    #[test]
    fn rejects_unbracketed_ipv6_and_unclosed_brackets(
        user in prop::option::of(arb_user()),
        ipv6 in arb_ipv6(),
    ) {
        let prefix = user.map_or_else(String::new, |u| format!("{u}@"));
        let unbracketed = format!("{prefix}{ipv6}");
        prop_assert!(unbracketed.parse::<SshTarget>().is_err());

        let unclosed = format!("{prefix}[{ipv6}");
        prop_assert!(unclosed.parse::<SshTarget>().is_err());
    }

    #[test]
    fn rejects_port_zero_and_overflow_ports(
        host in arb_hostname(),
        overflow in 65_536u32..=200_000u32,
    ) {
        let zero = format!("{host}:0");
        prop_assert!(zero.parse::<SshTarget>().is_err());

        let too_large = format!("{host}:{overflow}");
        prop_assert!(too_large.parse::<SshTarget>().is_err());

        let signed = format!("{host}:+22");
        prop_assert!(signed.parse::<SshTarget>().is_err());
    }

    #[test]
    fn rejects_whitespace_control_chars_and_slashes(
        user in arb_user(),
        host in arb_hostname(),
        bad in prop::sample::select(vec![' ', '\t', '\n', '\r', '\0', '\x1b', '/']),
        in_user in any::<bool>(),
    ) {
        let raw = if in_user {
            format!("{user}{bad}@{host}:22")
        } else {
            format!("{user}@{host}{bad}:22")
        };
        prop_assert!(raw.parse::<SshTarget>().is_err());
    }
}

#[test]
fn rejects_empty_user_or_host_components() {
    for invalid in [
        "",
        "@example.com",
        "alice@",
        "alice@:22",
        ":22",
        "[]",
        "[]:22",
    ] {
        assert!(
            invalid.parse::<SshTarget>().is_err(),
            "expected {invalid:?} to fail"
        );
    }
}
