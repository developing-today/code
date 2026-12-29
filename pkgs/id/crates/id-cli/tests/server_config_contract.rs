#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_cli::server_config::ServerConfig;

#[test]
fn server_config_empty_toml_uses_defaults() {
    let cfg = ServerConfig::parse("").unwrap();
    assert!(cfg.users().is_empty());
    assert!(cfg.groups().is_empty());
    assert!(cfg.user_id("missing").is_none());
    assert!(cfg.group_id("missing").is_none());
}

#[test]
fn server_config_rejects_malformed_toml() {
    let err = ServerConfig::parse(
        "[[users]
bad =",
    );
    assert!(err.is_err());
}
