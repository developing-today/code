//! Property-based tests for `id_worlds::world_ssh` (`SshTarget`, `SshServeOptions`,
//! `SshTunnelProtocol`, and host-key persistence invariants).
//!
//! Refs #20785.

#![cfg(feature = "ssh")]
#![allow(missing_docs)]

use id_worlds::world_ssh::{
    HostKeyCheck, SSH_HOST_KEY_FILE, SSH_TUNNEL_ALPN, SshServeOptions, SshTarget,
    SshTunnelProtocol, WORLD_EXEC_COMMAND, host_key_fingerprint, load_or_create_host_key,
};
use proptest::prelude::*;

fn valid_user() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._-]{1,16}"
}

fn valid_host() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9.-]{1,24}"
}

fn valid_port() -> impl Strategy<Value = u16> {
    1_u16..=u16::MAX
}

fn ipv6_addr() -> impl Strategy<Value = String> {
    prop::array::uniform8(any::<u16>()).prop_map(|groups| {
        format!(
            "{:x}:{:x}:{:x}:{:x}:{:x}:{:x}:{:x}:{:x}",
            groups[0], groups[1], groups[2], groups[3], groups[4], groups[5], groups[6], groups[7]
        )
    })
}

fn bad_char() -> impl Strategy<Value = char> {
    prop_oneof![
        Just(' '),
        Just('\t'),
        Just('\n'),
        Just('\r'),
        Just('\0'),
        Just('\x1b'),
        Just('/'),
    ]
}

proptest! {
    #[test]
    fn ssh_target_roundtrip_default_and_explicit_port(
        user in valid_user(),
        host in valid_host(),
        port in valid_port(),
    ) {
        let host_only = host.parse::<SshTarget>();
        prop_assert!(host_only.is_ok(), "host-only target should parse: {host}");
        if let Ok(parsed) = host_only {
            prop_assert_eq!(parsed.user, "id");
            prop_assert_eq!(parsed.host, host.as_str());
            prop_assert_eq!(parsed.port, 22);
        }

        let user_host = format!("{user}@{host}").parse::<SshTarget>();
        prop_assert!(user_host.is_ok(), "user@host should parse");
        if let Ok(parsed) = user_host {
            prop_assert_eq!(parsed.user, user.as_str());
            prop_assert_eq!(parsed.host, host.as_str());
            prop_assert_eq!(parsed.port, 22);
        }

        let full = format!("{user}@{host}:{port}").parse::<SshTarget>();
        prop_assert!(full.is_ok(), "user@host:port should parse");
        if let Ok(parsed) = full {
            prop_assert_eq!(parsed.user, user.as_str());
            prop_assert_eq!(parsed.host, host.as_str());
            prop_assert_eq!(parsed.port, port);
        }
    }

    #[test]
    fn ssh_target_ipv6_bracketed_roundtrip_and_unbracketed_rejected(
        user in valid_user(),
        ipv6 in ipv6_addr(),
        port in valid_port(),
    ) {
        let bracketed_default = format!("{user}@[{ipv6}]").parse::<SshTarget>();
        prop_assert!(bracketed_default.is_ok(), "bracketed IPv6 without port should parse");
        if let Ok(parsed) = bracketed_default {
            prop_assert_eq!(parsed.user, user.as_str());
            prop_assert_eq!(parsed.host, ipv6.as_str());
            prop_assert_eq!(parsed.port, 22);
        }

        let bracketed_port = format!("{user}@[{ipv6}]:{port}").parse::<SshTarget>();
        prop_assert!(bracketed_port.is_ok(), "bracketed IPv6 with port should parse");
        if let Ok(parsed) = bracketed_port {
            prop_assert_eq!(parsed.user, user.as_str());
            prop_assert_eq!(parsed.host, ipv6.as_str());
            prop_assert_eq!(parsed.port, port);
        }

        let unbracketed = format!("{user}@{ipv6}").parse::<SshTarget>();
        prop_assert!(unbracketed.is_err(), "unbracketed IPv6 must be rejected");

        let unclosed = format!("{user}@[{ipv6}").parse::<SshTarget>();
        prop_assert!(unclosed.is_err(), "unclosed IPv6 bracket must be rejected");
    }

    #[test]
    fn ssh_target_rejects_port_zero_empty_parts_and_bad_chars(
        user in valid_user(),
        host in valid_host(),
        bad in bad_char(),
    ) {
        let zero_port = format!("{user}@{host}:0").parse::<SshTarget>();
        prop_assert!(zero_port.is_err(), "port 0 must be rejected");

        let empty_user = format!("@{host}").parse::<SshTarget>();
        prop_assert!(empty_user.is_err(), "empty user must be rejected");

        let empty_host = format!("{user}@").parse::<SshTarget>();
        prop_assert!(empty_host.is_err(), "empty host must be rejected");

        let bad_user = format!("{user}{bad}@{host}").parse::<SshTarget>();
        prop_assert!(bad_user.is_err(), "bad char in user must be rejected");

        let bad_host = format!("{user}@{host}{bad}").parse::<SshTarget>();
        prop_assert!(bad_host.is_err(), "bad char in host must be rejected");
    }

    #[test]
    fn ssh_target_rsplit_at_preserves_at_in_user(
        u1 in valid_user(),
        u2 in valid_user(),
        host in valid_host(),
        port in valid_port(),
    ) {
        let combined_user = format!("{u1}@{u2}");
        let parsed = format!("{combined_user}@{host}:{port}").parse::<SshTarget>();
        prop_assert!(parsed.is_ok(), "user containing @ should split at rightmost @");
        if let Ok(target) = parsed {
            prop_assert_eq!(target.user, combined_user);
            prop_assert_eq!(target.host, host);
            prop_assert_eq!(target.port, port);
        }
    }

    #[test]
    fn ssh_serve_options_and_tunnel_protocol_invariants(
        kitty_keyboard in any::<bool>(),
        port in valid_port(),
        other_port in valid_port(),
    ) {
        let defaults = SshServeOptions::default();
        prop_assert!(!defaults.kitty_keyboard);

        let opts = SshServeOptions { kitty_keyboard };
        let copied = opts;
        prop_assert_eq!(opts, copied);
        prop_assert_eq!(opts.kitty_keyboard, kitty_keyboard);
        let opts_debug = format!("{opts:?}");
        prop_assert!(!opts_debug.is_empty());

        let direct = SshTunnelProtocol::with_port(port);
        let direct_debug = format!("{direct:?}");
        prop_assert!(!direct_debug.is_empty());

        let (deferred, cell) = SshTunnelProtocol::deferred();
        prop_assert!(cell.get().is_none());
        prop_assert_eq!(cell.set(port), Ok(()));
        prop_assert_eq!(cell.get().copied(), Some(port));
        prop_assert_eq!(cell.set(other_port), Err(other_port));
        let deferred_debug = format!("{deferred:?}");
        prop_assert!(!deferred_debug.is_empty());
    }
}

#[test]
fn ssh_protocol_constants_match_contract() {
    assert_eq!(SSH_HOST_KEY_FILE, ".ssh-host-key");
    assert_eq!(SSH_TUNNEL_ALPN, b"/id-ssh-tunnel/1");
    assert_eq!(WORLD_EXEC_COMMAND, "id-world/1");
}

#[tokio::test]
async fn load_or_create_host_key_is_idempotent_and_fingerprints_match() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let key_path = dir.path().join(SSH_HOST_KEY_FILE);
    let path_str = key_path
        .to_str()
        .ok_or_else(|| anyhow::anyhow!("tempdir path was not valid UTF-8"))?;

    let first = load_or_create_host_key(path_str).await?;
    let second = load_or_create_host_key(path_str).await?;
    let fp_first = host_key_fingerprint(&first);
    let fp_second = host_key_fingerprint(&second);

    assert!(fp_first.starts_with("SHA256:"));
    assert_eq!(fp_first, fp_second);

    let check = HostKeyCheck::Fingerprint(fp_first.clone());
    assert!(!format!("{check:?}").is_empty());
    Ok(())
}
