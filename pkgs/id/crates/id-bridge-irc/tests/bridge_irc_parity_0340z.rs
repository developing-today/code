//! Cross-platform bridge standards parity tests for `id-bridge-irc`
//! covering `BridgeDeclaration` TOML validation, case-folded `Channel`
//! membership, `CreationCap` admission, and `OperatorConfig` parsing
//! (Refs #18845).

use std::error::Error;

use id_bridge_irc::bridge::{
    BRIDGE_HOLDER, BridgeDeclaration, MAX_IMPORT_TEXT_BYTES, MAX_KNOWN_MESSAGES,
    MAX_MESSAGE_ID_BYTES, MAX_POST_TEXT_BYTES, MESSAGE_KIND, OperatorConfig, REPLY_KIND,
};
use id_bridge_irc::line::Channel;
use id_caps::creation_cap::{CreationCap, CreationRights};

type TestResult = Result<(), Box<dyn Error>>;

const VALID_APP_TOML: &str = r##"
[app]
id = "irc"

[bridge]
namespace = "irc/parity"
kinds = ["irc-message", "irc-reply"]
quota = 8
channels = ["#ID-Parity", "&Ops-Room"]
capture_ttl_seconds = 900
"##;

const VALID_OPERATOR_TOML: &str = r#"
network = "parity-net"
speaks_as = "id-bridge"

[identities]
Bob = "player:bob"
"#;

#[test]
fn bridge_declaration_constants_channel_folding_and_cap_admission() -> TestResult {
    assert_eq!(BRIDGE_HOLDER, "irc");
    assert_eq!(MESSAGE_KIND, "irc-message");
    assert_eq!(REPLY_KIND, "irc-reply");
    assert_eq!(MAX_IMPORT_TEXT_BYTES, 4096);
    assert_eq!(MAX_POST_TEXT_BYTES, 400);
    assert_eq!(MAX_MESSAGE_ID_BYTES, 128);
    assert_eq!(MAX_KNOWN_MESSAGES, 4096);

    assert_eq!(
        BridgeDeclaration::from_app_toml("[app]\nid = \"none\"\n")?,
        None
    );

    let decl = BridgeDeclaration::from_app_toml(VALID_APP_TOML)?
        .ok_or("expected BridgeDeclaration from valid TOML")?;
    assert_eq!(decl.namespace.as_str(), "irc/parity");
    assert_eq!(decl.rights, CreationRights::ALL);
    assert_eq!(decl.quota, 8);
    assert_eq!(decl.capture_ttl_seconds, 900);

    assert!(decl.channels.contains(&Channel::new("#id-parity")?));
    assert!(decl.channels.contains(&Channel::new("&ops-room")?));

    let cap = CreationCap::issue(decl.grant(20_000, 1))?;
    assert_eq!(cap.holder, BRIDGE_HOLDER);
    assert!(decl.admits(&cap));

    let zero_quota = VALID_APP_TOML.replace("quota = 8", "quota = 0");
    assert!(BridgeDeclaration::from_app_toml(&zero_quota).is_err());

    let operator = OperatorConfig::from_toml(VALID_OPERATOR_TOML)?;
    assert_eq!(operator.network, "parity-net");
    assert_eq!(operator.speaks_as.as_str(), "id-bridge");
    Ok(())
}
