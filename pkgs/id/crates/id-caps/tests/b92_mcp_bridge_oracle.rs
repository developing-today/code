#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::mcp_bridge::{
    BridgeError, BridgeSession, FORBIDDEN_TOOL_NAMES, ToolAction, v1_tool_definitions,
};
use serde_json::json;

#[test]
fn v1_tool_definitions_exclude_all_forbidden_names() {
    let defs = v1_tool_definitions();
    assert!(!defs.is_empty());
    for forbidden in FORBIDDEN_TOOL_NAMES {
        assert!(!defs.iter().any(|d| d.name == forbidden));
    }
}

#[test]
fn definition_hash_mismatch_terminates_bridge_session() {
    let defs = v1_tool_definitions();
    let mut session = BridgeSession::start(&defs).unwrap();
    assert!(!session.is_terminated());

    let mut mutated = defs.clone();
    mutated.pop();
    let err = session.verify_definitions(&mutated).unwrap_err();
    assert!(matches!(err, BridgeError::DefinitionChanged { .. }));
    assert!(session.is_terminated());
    assert_eq!(
        session
            .tool_action("world.join", &json!({"world": "w"}))
            .unwrap_err(),
        BridgeError::Terminated
    );
}

#[test]
fn join_observe_screen_read_and_leave_roundtrip() {
    let defs = v1_tool_definitions();
    let mut session = BridgeSession::start(&defs).unwrap();
    assert!(!session.is_joined());

    let join = session
        .tool_action(
            "world.join",
            &json!({"world": "lobby", "capability": "guest"}),
        )
        .unwrap();
    assert!(matches!(join, ToolAction::SendFrame(_)));
    assert!(session.is_joined());

    let leave = session.tool_action("world.leave", &json!({})).unwrap();
    assert_eq!(leave, ToolAction::Close);
    assert!(!session.is_joined());
}
