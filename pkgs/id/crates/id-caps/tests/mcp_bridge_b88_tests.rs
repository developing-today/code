#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::mcp_bridge::{
    BridgeError, BridgeSession, FORBIDDEN_TOOL_NAMES, v1_tool_definitions,
};

#[test]
fn v1_tool_definitions_are_non_empty_and_exclude_forbidden_names() {
    let defs = v1_tool_definitions();
    assert!(!defs.is_empty());
    for def in &defs {
        assert!(!FORBIDDEN_TOOL_NAMES.contains(&def.name.as_str()));
        assert!(!def.command.is_empty());
        assert!(!def.ceiling.is_empty());
    }
}

#[test]
fn bridge_session_pins_hash_and_verifies_identical_definitions() {
    let defs = v1_tool_definitions();
    let mut session = BridgeSession::start(&defs).unwrap();
    assert!(!session.is_terminated());
    assert!(!session.is_joined());
    assert!(!session.is_subscribed());
    assert_eq!(session.screen_text(), None);
    assert_eq!(session.view_revision(), 0);
    assert!(session.pending_changes().is_empty());
    assert_ne!(session.pinned_definition_hash(), [0u8; 32]);
    assert!(session.verify_definitions(&defs).is_ok());
}

#[test]
fn bridge_session_terminates_permanently_on_definition_mutation() {
    let defs = v1_tool_definitions();
    let mut mutated = defs.clone();
    mutated[0].ceiling = "tampered.ceiling".to_owned();

    let mut session = BridgeSession::start(&defs).unwrap();
    let err = session.verify_definitions(&mutated).unwrap_err();
    assert!(matches!(err, BridgeError::DefinitionChanged { .. }));
    assert!(session.is_terminated());

    // Even presenting the original definitions cannot un-terminate the session.
    assert!(matches!(
        session.verify_definitions(&defs),
        Err(BridgeError::DefinitionChanged { .. })
    ));
}
