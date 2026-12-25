#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::mcp_bridge::{
    BridgeError, BridgeSession, FORBIDDEN_TOOL_NAMES, ToolAction, v1_tool_definitions,
};
use serde_json::json;

#[test]
fn v1_definitions_exclude_all_forbidden_tool_names() {
    let defs = v1_tool_definitions();
    assert!(!defs.is_empty());
    for forbidden in FORBIDDEN_TOOL_NAMES {
        assert!(
            defs.iter().all(|d| d.name != forbidden),
            "forbidden tool must not appear in v1 definitions: {forbidden}"
        );
    }
    let session = BridgeSession::start(&defs).unwrap();
    assert!(!session.is_terminated());
    assert!(!session.is_joined());
    assert_eq!(session.view_revision(), 0);
}

#[test]
fn verify_definitions_terminates_session_on_mutation() {
    let mut defs = v1_tool_definitions();
    let mut session = BridgeSession::start(&defs).unwrap();
    assert!(session.verify_definitions(&defs).is_ok());

    defs[0].ceiling.push_str("-mutated");
    let err = session.verify_definitions(&defs).unwrap_err();
    assert!(matches!(err, BridgeError::DefinitionChanged { .. }));
    assert!(session.is_terminated());
    assert_eq!(
        session.tool_action("world.leave", &json!({})),
        Err(BridgeError::Terminated)
    );
}

#[test]
fn leave_before_join_is_refused_and_join_then_leave_closes() {
    let defs = v1_tool_definitions();
    let mut session = BridgeSession::start(&defs).unwrap();
    assert!(matches!(
        session.tool_action("world.leave", &json!({})),
        Err(BridgeError::NotJoined { .. })
    ));

    let joined = session.tool_action(
        "world.join",
        &json!({"world": "demo", "capability": "guest"}),
    );
    assert!(joined.is_ok());
    assert!(session.is_joined());
    let closed = session.tool_action("world.leave", &json!({})).unwrap();
    assert_eq!(closed, ToolAction::Close);
    assert!(!session.is_joined());
}
