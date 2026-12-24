#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_web::{WebInterface, WebMode, web_interface_from_app_toml};

#[test]
fn world_app_default_interface_matches_expected_routes() {
    let iface = WebInterface::world_app();
    assert_eq!(iface.route, "/world");
    assert_eq!(iface.socket.as_deref(), Some("/ws/world"));
    assert_eq!(iface.mode, WebMode::Adapter);
    assert!(iface.is_adapter());
}

#[test]
fn web_interface_from_app_toml_parses_direct_and_adapter_configs() {
    let direct_toml = r#"
[interfaces.web]
mode = "direct"
route = "/game"
socket = "/ws/game"
"#;
    let direct = web_interface_from_app_toml(direct_toml).unwrap().unwrap();
    assert_eq!(direct.mode, WebMode::Direct);
    assert_eq!(direct.route, "/game");
    assert_eq!(direct.socket.as_deref(), Some("/ws/game"));
    assert!(!direct.is_adapter());

    let adapter_toml = r#"
[interfaces.web]
mode = "adapter"
route = "/app"
"#;
    let adapter = web_interface_from_app_toml(adapter_toml).unwrap().unwrap();
    assert_eq!(adapter.mode, WebMode::Adapter);
    assert!(adapter.is_adapter());
    assert_eq!(adapter.route, "/app");
}

#[test]
fn web_interface_from_app_toml_handles_absent_section_and_malformed_toml() {
    assert!(
        web_interface_from_app_toml("[app]\nname = \"demo\"\n")
            .unwrap()
            .is_none()
    );
    assert!(web_interface_from_app_toml("not = [valid toml").is_err());
}
