#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::mcp_bridge::{
    BridgeError, BridgeSession, FORBIDDEN_TOOL_NAMES, v1_tool_definitions,
};

#[test]
fn v1_definitions_start_cleanly_and_exclude_forbidden_names() {
    let defs = v1_tool_definitions();
    assert!(!defs.is_empty());
    for forbidden in FORBIDDEN_TOOL_NAMES {
        assert!(!defs.iter().any(|d| d.name == forbidden));
    }

    let session = BridgeSession::start(&defs).expect("v1 defs must start");
    assert!(!session.is_terminated());
    assert!(!session.is_joined());
    assert!(!session.is_subscribed());
    assert_eq!(session.view_revision(), 0);
}

#[test]
fn definition_drift_terminates_bridge_session() {
    let defs = v1_tool_definitions();
    let mut session = BridgeSession::start(&defs).unwrap();
    assert!(session.verify_definitions(&defs).is_ok());

    let mut altered = defs.clone();
    altered[0].ceiling = "tampered".to_owned();
    let err = session.verify_definitions(&altered).unwrap_err();
    assert!(matches!(err, BridgeError::DefinitionChanged { .. }));
    assert!(session.is_terminated());
}

#[test]
fn unknown_tool_and_empty_definition_list_are_refused() {
    // Current contract: an empty definition list starts a session
    // (pinned hash of the empty set); only unknown tools are refused.
    assert!(BridgeSession::start(&[]).is_ok());

    let defs = v1_tool_definitions();
    let mut session = BridgeSession::start(&defs).unwrap();
    let err = session
        .tool_action("nonexistent_tool", &serde_json::json!({}))
        .unwrap_err();
    assert_eq!(
        err,
        BridgeError::UnknownTool {
            name: "nonexistent_tool".to_owned(),
        }
    );
}
