#![cfg(feature = "ssh")]
//! Property-based edge-case tests for `id_worlds::world_ssh`.
//!
//! Exercises public SSH protocol constants, `SshServeOptions` defaults/equality,
//! `SshTunnelProtocol` eager and deferred port-binding invariants, and
//! idempotent `load_or_create_host_key` / `host_key_fingerprint` round-trips.

use std::sync::atomic::{AtomicU64, Ordering};

use id_worlds::world_ssh::{
    SSH_HOST_KEY_FILE, SSH_TUNNEL_ALPN, SshServeOptions, SshTunnelProtocol, WORLD_EXEC_COMMAND,
    host_key_fingerprint, load_or_create_host_key,
};
use proptest::prelude::*;

static TEMP_KEY_COUNTER: AtomicU64 = AtomicU64::new(0);

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Public SSH protocol constants stay canonical and `SshServeOptions`
    /// defaults to legacy behavior (`kitty_keyboard == false`) while preserving
    /// `Copy` / `Eq` / `Debug` semantics across arbitrary boolean settings.
    #[test]
    fn ssh_constants_and_serve_options_defaults_are_stable(kitty_keyboard in any::<bool>()) {
        prop_assert_eq!(SSH_HOST_KEY_FILE, ".ssh-host-key");
        prop_assert_eq!(SSH_TUNNEL_ALPN, b"/id-ssh-tunnel/1");
        prop_assert_eq!(WORLD_EXEC_COMMAND, "id-world/1");

        let default_opts = SshServeOptions::default();
        prop_assert!(!default_opts.kitty_keyboard);

        let opts = SshServeOptions { kitty_keyboard };
        let copied = opts;
        prop_assert_eq!(opts, copied);
        prop_assert_eq!(opts == default_opts, !kitty_keyboard);
        prop_assert!(!format!("{opts:?}").is_empty(), "serve options need a debug representation");
    }

    /// `SshTunnelProtocol::with_port` and `SshTunnelProtocol::deferred`
    /// maintain write-once port-cell invariants across arbitrary `u16` ports.
    #[test]
    fn ssh_tunnel_protocol_with_port_and_deferred_cell_invariants(
        first_port in any::<u16>(),
        second_port in any::<u16>(),
    ) {
        let eager = SshTunnelProtocol::with_port(first_port);
        let eager_clone = eager.clone();
        prop_assert_eq!(format!("{eager:?}"), format!("{eager_clone:?}"));

        let (deferred, cell) = SshTunnelProtocol::deferred();
        prop_assert!(cell.get().is_none());
        prop_assert_eq!(cell.set(first_port), Ok(()));
        prop_assert_eq!(cell.get().copied(), Some(first_port));
        prop_assert_eq!(cell.set(second_port), Err(second_port));
        prop_assert_eq!(cell.get().copied(), Some(first_port));
        prop_assert!(!format!("{deferred:?}").is_empty(), "deferred protocol needs a debug representation");
    }

    /// `load_or_create_host_key` creates an Ed25519 key on first use, yields a
    /// `SHA256:`-prefixed fingerprint, and reloads the identical key without
    /// regeneration on subsequent calls.
    #[test]
    fn load_or_create_host_key_is_idempotent_with_stable_sha256_fingerprint(
        tag in "[a-z0-9]{1,12}",
    ) {
        let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else {
            prop_assert!(false, "tokio runtime build should succeed");
            return Ok(());
        };
        let seq = TEMP_KEY_COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "id-worlds-ssh-edge-{}-{seq}-{tag}.key",
            std::process::id(),
        ));
        let Some(path_str) = path.to_str() else {
            prop_assert!(false, "temp path must be valid UTF-8");
            return Ok(());
        };

        let result = rt.block_on(async {
            let created = load_or_create_host_key(path_str).await?;
            let fp_a = host_key_fingerprint(&created);
            let reloaded = load_or_create_host_key(path_str).await?;
            let fp_b = host_key_fingerprint(&reloaded);
            Ok::<(String, String), anyhow::Error>((fp_a, fp_b))
        });
        let _ = std::fs::remove_file(&path);

        prop_assert!(result.is_ok(), "load_or_create_host_key round-trip failed");
        if let Ok((fp_a, fp_b)) = result {
            prop_assert!(fp_a.starts_with("SHA256:"), "unexpected fingerprint {fp_a:?}");
            prop_assert_eq!(fp_a, fp_b);
        }
    }
}
