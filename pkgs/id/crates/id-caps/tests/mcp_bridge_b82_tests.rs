#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::mcp_bridge::{
    BridgeSession, FORBIDDEN_TOOL_NAMES, ToolAction, v1_tool_definitions,
};

#[test]
fn v1_tool_definitions_exclude_all_forbidden_names() {
    let defs = v1_tool_definitions();
    assert_eq!(defs.len(), 7);
    assert_eq!(FORBIDDEN_TOOL_NAMES.len(), 5);
    for forbidden in FORBIDDEN_TOOL_NAMES {
        assert!(!defs.iter().any(|d| d.name == forbidden));
    }
}

#[test]
fn session_pins_definitions_and_terminates_on_drift() {
    let defs = v1_tool_definitions();
    let mut session = BridgeSession::start(&defs).unwrap();
    assert!(!session.is_terminated());
    assert!(!session.is_joined());
    assert!(!session.is_subscribed());
    assert_eq!(session.view_revision(), 0);
    assert!(session.screen_text().is_none());
    assert!(session.pending_changes().is_empty());

    session.verify_definitions(&defs).unwrap();

    let mut mutated = defs.clone();
    mutated[0].command = "tampered".to_owned();
    assert!(session.verify_definitions(&mutated).is_err());
    assert!(session.is_terminated());
    assert!(session.verify_definitions(&defs).is_err());
}

#[test]
fn presence_set_is_refused_and_world_leave_closes() {
    let defs = v1_tool_definitions();
    let mut session = BridgeSession::start(&defs).unwrap();
    let args = serde_json::json!({});
    assert!(session.tool_action("presence.set", &args).is_err());
    // Current contract: world.leave from a session that never joined
    // is refused (NotJoined); join first, then leave closes.
    assert!(session.tool_action("world.leave", &args).is_err());
    let join_args = serde_json::json!({"world": "lobby", "capability": "guest"});
    assert!(session.tool_action("world.join", &join_args).is_ok());
    assert_eq!(
        session.tool_action("world.leave", &args).unwrap(),
        ToolAction::Close
    );
}
