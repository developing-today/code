//! Surface oracle for #7914 / #22376: exactly seven supported tools in pinned
//! order; every discovered tool translates, and changed definitions terminate.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_caps::mcp_bridge::{
    BridgeError, BridgeSession, FORBIDDEN_TOOL_NAMES, ToolAction, v1_tool_definitions,
};
use serde_json::json;

#[test]
fn v1_surface_excludes_forbidden_and_unsupported_tools() {
    let definitions = v1_tool_definitions();
    let names: Vec<&str> = definitions
        .iter()
        .map(|definition| definition.name.as_str())
        .collect();

    assert_eq!(
        names,
        [
            "world.join",
            "world.leave",
            "screen.read",
            "screen.subscribe",
            "object.inspect",
            "program.invoke",
            "chat.post",
        ]
    );
    assert!(!names.contains(&"presence.set"));
    for forbidden in FORBIDDEN_TOOL_NAMES {
        assert!(!names.contains(&forbidden));
    }
}

#[test]
fn tampered_definition_terminates_session() {
    let definitions = v1_tool_definitions();
    let mut session = BridgeSession::start(&definitions).expect("the static surface serializes");
    let mut tampered = definitions.clone();
    tampered[0].ceiling = "credential.read".to_owned();

    let error = session
        .verify_definitions(&tampered)
        .expect_err("tampering must terminate");
    assert!(matches!(error, BridgeError::DefinitionChanged { .. }));
    assert!(session.is_terminated());
    assert!(session.verify_definitions(&definitions).is_err());
}

#[test]
fn every_discovered_tool_translates() {
    let definitions = v1_tool_definitions();
    // Oracle: each discovered tool has a successful action for valid arguments.
    // A fresh session per tool keeps join/leave ordering out of the oracle.
    for definition in &definitions {
        let mut session = BridgeSession::start(&definitions).unwrap();
        if definition.name != "world.join" {
            session
                .tool_action("world.join", &json!({ "capability": "cap" }))
                .unwrap();
        }
        let arguments = match definition.name.as_str() {
            "world.join" => json!({ "capability": "cap" }),
            "world.leave" | "screen.read" => json!({}),
            "screen.subscribe" => json!({ "event_classes": ["chat_posted"] }),
            "chat.post" => json!({ "text": "hi" }),
            "object.inspect" => json!({ "entity_ref": "cell-0" }),
            "program.invoke" => {
                json!({ "program": "tic-tac-toe", "object": "board", "arguments": "4" })
            }
            name => panic!("discovered tool {name} needs an action oracle"),
        };
        assert!(
            matches!(
                session.tool_action(&definition.name, &arguments),
                Ok(ToolAction::SendFrame(_) | ToolAction::Local(_) | ToolAction::Close)
            ),
            "{} must translate",
            definition.name
        );
    }
}

#[test]
fn unsupported_presence_set_is_unknown_before_and_after_join() {
    // Oracle: the removed name behaves like any unknown name, without
    // establishing, closing, or terminating the session.
    let mut session = BridgeSession::start(&v1_tool_definitions()).unwrap();
    for joined in [false, true] {
        if joined {
            session
                .tool_action("world.join", &json!({ "capability": "cap" }))
                .unwrap();
        }
        assert_eq!(
            session.tool_action("presence.set", &json!({ "state": "away" })),
            Err(BridgeError::UnknownTool {
                name: "presence.set".to_owned()
            })
        );
        assert_eq!(session.is_joined(), joined);
        assert!(!session.is_terminated());
    }
    for forbidden in FORBIDDEN_TOOL_NAMES {
        assert!(
            matches!(
                session.tool_action(forbidden, &json!({})),
                Err(BridgeError::UnknownTool { .. })
            ),
            "{forbidden} must stay off the bridge"
        );
    }
}
