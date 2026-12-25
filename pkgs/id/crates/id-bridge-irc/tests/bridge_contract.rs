#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_bridge_irc::bridge::{
    BRIDGE_HOLDER, BridgeDeclaration, DeclarationError, MAX_IMPORT_TEXT_BYTES, MAX_KNOWN_MESSAGES,
    MAX_MESSAGE_ID_BYTES, MAX_POST_TEXT_BYTES, MESSAGE_KIND, OperatorConfig, REPLY_KIND,
};

#[test]
fn bridge_declaration_parses_valid_toml_and_rejects_zero_quota() {
    assert_eq!(BRIDGE_HOLDER, "irc");
    assert_eq!(MESSAGE_KIND, "irc-message");
    assert_eq!(REPLY_KIND, "irc-reply");
    assert_eq!(MAX_IMPORT_TEXT_BYTES, 4096);
    assert_eq!(MAX_POST_TEXT_BYTES, 400);
    assert_eq!(MAX_MESSAGE_ID_BYTES, 128);
    assert_eq!(MAX_KNOWN_MESSAGES, 4096);

    assert_eq!(
        BridgeDeclaration::from_app_toml("[app]\nid = \"x\"\n").unwrap(),
        None
    );

    let valid = r##"
[bridge]
namespace = "irc-archive"
kinds = ["irc-message", "irc-reply"]
quota = 100
channels = ["#dev"]
capture_ttl_seconds = 3600
"##;
    let decl = BridgeDeclaration::from_app_toml(valid).unwrap().unwrap();
    assert_eq!(decl.quota, 100);
    assert_eq!(decl.capture_ttl_seconds, 3600);
    let _grant = decl.grant(9_999, 1);

    let zero_quota = valid.replace("quota = 100", "quota = 0");
    assert_eq!(
        BridgeDeclaration::from_app_toml(&zero_quota),
        Err(DeclarationError::ZeroQuota)
    );
}

#[test]
fn operator_config_parses_and_rejects_bad_network() {
    let toml = r#"
network = "libera.chat"
speaks_as = "idbot"
[identities]
alice = "principal-alice"
"#;
    let cfg = OperatorConfig::from_toml(toml).unwrap();
    assert_eq!(cfg.network, "libera.chat");
    assert_eq!(cfg.speaks_as.as_str(), "idbot");
    assert_eq!(cfg.identities.len(), 1);

    assert!(OperatorConfig::from_toml("network = \"\"\nspeaks_as = \"idbot\"\n").is_err());
}
