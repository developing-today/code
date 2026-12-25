use fleet_config::{
    DEFAULT_BROKER_SOCKET, DEFAULT_CF_ACCESS_FILE, DEFAULT_CF_HOST, DEFAULT_CONNECT_UDP_LISTEN,
    DEFAULT_EGRESS_PROXY_PORT, DEFAULT_GH_CACHE_PORT, DEFAULT_IDLE_EXIT_SECS,
    DEFAULT_QUEUE_BROKER_SOCKET, DEFAULT_SECRETS_BROKER_SOCKET, DEFAULT_TARGET_HOST,
    PORT_LAPTOP_AGENT, PORT_QUEUE_BROKER, PORT_RUSTDESK, PORT_SECRETS_BROKER,
};

#[test]
fn fleet_config_compiled_defaults_are_pinned() {
    assert_eq!(DEFAULT_BROKER_SOCKET, ".cache/laptop-agent/broker.sock");
    assert_eq!(
        DEFAULT_QUEUE_BROKER_SOCKET,
        ".config/queue-broker/broker.sock"
    );
    assert_eq!(
        DEFAULT_SECRETS_BROKER_SOCKET,
        ".config/secrets-broker/broker.sock"
    );

    assert_eq!(PORT_LAPTOP_AGENT, 4799);
    assert_eq!(PORT_SECRETS_BROKER, 4800);
    assert_eq!(PORT_QUEUE_BROKER, 4801);
    assert_eq!(DEFAULT_GH_CACHE_PORT, 4802);
    assert_eq!(PORT_RUSTDESK, 21118);
    assert_eq!(DEFAULT_EGRESS_PROXY_PORT, 3130);
    assert_eq!(DEFAULT_IDLE_EXIT_SECS, 3600);

    assert_eq!(DEFAULT_TARGET_HOST, "100.99.113.103");
    assert_eq!(DEFAULT_CF_HOST, "sandbox-link.security.cab");
    assert_eq!(DEFAULT_CF_ACCESS_FILE, "tools/laptop-agent-cf-access.json");
    assert_eq!(DEFAULT_CONNECT_UDP_LISTEN, "127.0.0.1:3132");
}
