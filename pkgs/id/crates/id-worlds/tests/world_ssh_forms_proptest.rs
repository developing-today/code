//! Property-based tests for `world_ssh` (`form_io`, `form_prompt`,
//! `SshTunnelProtocol`, `id-worlds` audit wave 49, Refs #20785).

#[cfg(feature = "ssh")]
mod world_ssh_props {
    use id_worlds::world_ssh::{SSH_HOST_KEY_FILE, SSH_TUNNEL_ALPN, SshTunnelProtocol};
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn ssh_tunnel_protocol_constants_and_clone_debug_invariants(
            port in 1u16..=u16::MAX,
        ) {
            prop_assert!(!SSH_HOST_KEY_FILE.is_empty());
            prop_assert!(!SSH_TUNNEL_ALPN.is_empty());

            let proto = SshTunnelProtocol::with_port(port);
            let cloned = proto.clone();
            let dbg_a = format!("{proto:?}");
            let dbg_b = format!("{cloned:?}");
            prop_assert_eq!(&dbg_a, &dbg_b);
            prop_assert!(dbg_b.contains(&port.to_string()));
        }

        #[test]
        fn json_string_escaping_roundtrips_arbitrary_form_values(
            text in "[\\x20-\\x7e\\r\\n\\t\"\\\\]{0,64}",
        ) {
            let encoded = serde_json::to_string(&text)
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
            prop_assert!(encoded.starts_with('"') && encoded.ends_with('"'));
            let decoded: String = serde_json::from_str(&encoded)
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
            prop_assert_eq!(decoded, text);
        }
    }
}
