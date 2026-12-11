//! Contract tests for `fleet_laptop_agent::tls`.

use std::time::Duration;

use fleet_laptop_agent::tls::{
    AgentTls, BREAK_GLASS_VALUE, BREAK_GLASS_VAR, CLIENT_CERT_VAR, CLIENT_KEY_VAR,
    HANDSHAKE_DEADLINE, TRUST_STORE_VAR,
};

#[test]
fn tls_constants_are_stable() {
    assert_eq!(TRUST_STORE_VAR, "LAPTOP_AGENT_TLS_TRUST_STORE");
    assert_eq!(BREAK_GLASS_VAR, "LAPTOP_AGENT_TLS_BREAK_GLASS");
    assert_eq!(BREAK_GLASS_VALUE, "laptop-agent");
    assert_eq!(CLIENT_CERT_VAR, "LAPTOP_AGENT_TLS_CLIENT_CERT_FILE");
    assert_eq!(CLIENT_KEY_VAR, "LAPTOP_AGENT_TLS_CLIENT_KEY_FILE");
    assert_eq!(HANDSHAKE_DEADLINE, Duration::from_secs(15));
}

#[test]
fn from_vars_handles_plain_and_break_glass() {
    let plain = AgentTls::from_vars(None, None).expect("plain posture must succeed");
    assert!(matches!(plain, AgentTls::Plain));
    assert!(!plain.presents_client_identity());
    assert_eq!(plain.bundle_version(), None);

    let bg = AgentTls::from_vars(Some(BREAK_GLASS_VALUE), None)
        .expect("break-glass posture must succeed");
    assert!(matches!(bg, AgentTls::BreakGlass { .. }));
    assert!(!bg.presents_client_identity());
    assert_eq!(bg.bundle_version(), None);

    let direct_bg = AgentTls::break_glass();
    assert!(matches!(direct_bg, AgentTls::BreakGlass { .. }));

    assert!(AgentTls::from_vars(Some("wrong-token"), None).is_err());
}
