//! Property-based integration tests for `id_worlds::world_ssh::SshTarget`
//! covering `[user@]host[:port]` parsing, bracketed IPv6 handling,
//! port validation, and `#3267` rejection of whitespace, control chars,
//! and `/` in user or host components.

#![cfg(feature = "ssh")]

use id_worlds::world_ssh::SshTarget;
use proptest::prelude::*;

fn safe_user_strategy() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._-]{1,24}"
}

fn safe_host_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9][a-z0-9.-]{0,30}[a-z0-9]"
}

fn ipv6_literal_strategy() -> impl Strategy<Value = String> {
    (
        "[0-9a-f]{1,4}",
        "[0-9a-f]{1,4}",
        "[0-9a-f]{1,4}",
    )
        .prop_map(|(a, b, c)| format!("{a}:{b}::{c}"))
}

fn forbidden_char_strategy() -> impl Strategy<Value = char> {
    prop::sample::select(vec![' ', '\t', '\n', '\r', '\0', '/'])
}

proptest! {
    #[test]
    fn prop_bare_host_and_user_host_port_roundtrip(
        user in safe_user_strategy(),
        host in safe_host_strategy(),
        port in 1u16..=65535u16,
    ) {
        let bare = host.parse::<SshTarget>();
        prop_assert!(bare.is_ok());
        if let Ok(parsed) = bare {
            prop_assert_eq!(parsed.user.as_str(), "id");
            prop_assert_eq!(parsed.host.as_str(), host.as_str());
            prop_assert_eq!(parsed.port, 22);
        }

        let with_user = format!("{user}@{host}").parse::<SshTarget>();
        prop_assert!(with_user.is_ok());
        if let Ok(parsed) = with_user {
            prop_assert_eq!(parsed.user.as_str(), user.as_str());
            prop_assert_eq!(parsed.host.as_str(), host.as_str());
            prop_assert_eq!(parsed.port, 22);
        }

        let full = format!("{user}@{host}:{port}").parse::<SshTarget>();
        prop_assert!(full.is_ok());
        if let Ok(parsed) = full {
            prop_assert_eq!(parsed.user.as_str(), user.as_str());
            prop_assert_eq!(parsed.host.as_str(), host.as_str());
            prop_assert_eq!(parsed.port, port);
        }
    }

    #[test]
    fn prop_bracketed_ipv6_parses_and_unbracketed_is_rejected(
        user in safe_user_strategy(),
        ipv6 in ipv6_literal_strategy(),
        port in 1u16..=65535u16,
    ) {
        let bracketed = format!("[{ipv6}]").parse::<SshTarget>();
        prop_assert!(bracketed.is_ok());
        if let Ok(parsed) = bracketed {
            prop_assert_eq!(parsed.user.as_str(), "id");
            prop_assert_eq!(parsed.host.as_str(), ipv6.as_str());
            prop_assert_eq!(parsed.port, 22);
        }

        let full = format!("{user}@[{ipv6}]:{port}").parse::<SshTarget>();
        prop_assert!(full.is_ok());
        if let Ok(parsed) = full {
            prop_assert_eq!(parsed.user.as_str(), user.as_str());
            prop_assert_eq!(parsed.host.as_str(), ipv6.as_str());
            prop_assert_eq!(parsed.port, port);
        }

        // Unbracketed IPv6 contains multiple colons and must be refused.
        prop_assert!(ipv6.parse::<SshTarget>().is_err());
    }

    #[test]
    fn prop_zero_or_non_numeric_port_rejected(
        host in safe_host_strategy(),
        bad_port in "[a-zA-Z]{1,8}",
    ) {
        let zero_port = format!("{host}:0");
        let alpha_port = format!("{host}:{bad_port}");
        let empty_port = format!("{host}:");
        prop_assert!(zero_port.parse::<SshTarget>().is_err());
        prop_assert!(alpha_port.parse::<SshTarget>().is_err());
        prop_assert!(empty_port.parse::<SshTarget>().is_err());
    }

    #[test]
    fn prop_whitespace_control_and_slash_rejected_in_user_or_host(
        user in safe_user_strategy(),
        host in safe_host_strategy(),
        bad in forbidden_char_strategy(),
    ) {
        let bad_user = format!("{user}{bad}x@{host}");
        prop_assert!(bad_user.parse::<SshTarget>().is_err());

        let bad_host = format!("{user}@{host}{bad}x");
        prop_assert!(bad_host.parse::<SshTarget>().is_err());
    }
}
