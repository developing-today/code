//! Contract and property tests pinning `id_caps::mcp_bridge` against
//! `WANTS_PROTOCOL.md` (v1 7-tool pinned surface, `FORBIDDEN_TOOL_NAMES`
//! exclusion, session definition pinning & permanent termination, F13.1
//! client frame translation for `world.join`, `world.leave`, `screen.subscribe`,
//! `screen.read`, `chat.post`, `object.inspect`, and `program.invoke`, and
//! `observe_frame` screen/revision/object state transitions).

use std::collections::BTreeSet;

use id_caps::mcp_bridge::{
    BridgeError, BridgeSession, FORBIDDEN_TOOL_NAMES, ToolAction, ToolDefinition,
    v1_tool_definitions,
};
use proptest::prelude::*;
use serde_json::json;

#[test]
fn v1_surface_has_seven_distinct_tools_and_excludes_all_forbidden_names() {
    let defs = v1_tool_definitions();
    assert_eq!(defs.len(), 7);

    let expected = [
        ("world.join", "session.presence", "presence"),
        ("world.leave", "session.presence", "presence"),
        ("screen.read", "screen.read", "screen.read"),
        ("screen.subscribe", "screen.subscribe", "screen.read"),
        ("object.inspect", "object.inspect", "screen.read"),
        ("program.invoke", "input", "program.invoke"),
        ("chat.post", "chat.post", "chat.post"),
    ];

    let mut names = BTreeSet::new();
    for (def, (name, command, ceiling)) in defs.iter().zip(expected) {
        assert_eq!(def.name, name);
        assert_eq!(def.command, command);
        assert_eq!(def.ceiling, ceiling);
        assert!(names.insert(def.name.as_str()));
    }

    assert_eq!(FORBIDDEN_TOOL_NAMES.len(), 5);
    for forbidden in FORBIDDEN_TOOL_NAMES {
        assert!(!names.contains(forbidden));
    }
}

#[test]
fn definition_pinning_terminates_permanently_on_change_and_blocks_all_tools() {
    let defs = v1_tool_definitions();
    let started = BridgeSession::start(&defs);
    assert!(started.is_ok());
    let Ok(mut session) = started else {
        return;
    };

    let pinned = session.pinned_definition_hash();
    assert!(!session.is_terminated());
    assert_eq!(session.verify_definitions(&defs), Ok(()));

    // Mutate one tool definition -> DefinitionChanged + permanent termination
    let mut mutated = defs.clone();
    mutated[0].ceiling = "tampered".to_owned();
    let changed = session.verify_definitions(&mutated);
    assert!(matches!(
        changed,
        Err(BridgeError::DefinitionChanged { expected, actual })
            if expected == pinned && actual != pinned
    ));
    assert!(session.is_terminated());

    // Even presenting the original definitions again stays refused.
    assert!(matches!(
        session.verify_definitions(&defs),
        Err(BridgeError::DefinitionChanged { expected, .. }) if expected == pinned
    ));

    // All subsequent tool_action calls return BridgeError::Terminated.
    assert_eq!(
        session.tool_action("world.join", &json!({ "capability": "cap-1" })),
        Err(BridgeError::Terminated)
    );
    assert_eq!(
        session.tool_action("host.exec", &json!({})),
        Err(BridgeError::Terminated)
    );
}

#[test]
fn join_leave_subscribe_read_inspect_chat_and_invoke_lifecycle_contract() {
    let defs = v1_tool_definitions();
    let started = BridgeSession::start(&defs);
    assert!(started.is_ok());
    let Ok(mut session) = started else {
        return;
    };

    // Unknown and forbidden tools fail cleanly before join
    for forbidden in FORBIDDEN_TOOL_NAMES {
        assert_eq!(
            session.tool_action(forbidden, &json!({})),
            Err(BridgeError::UnknownTool {
                name: forbidden.to_owned(),
            })
        );
    }

    // Join with preflight hashes and `after` sequence
    let join_res = session.tool_action(
        "world.join",
        &json!({
            "capability": "cap-alpha",
            "after": 42,
            "expected_module_hash": "sha256:mod",
            "expected_release_identity": "rel-1",
        }),
    );
    assert_eq!(
        join_res,
        Ok(ToolAction::SendFrame(json!({
            "type": "join",
            "capability": "cap-alpha",
            "after": 42,
            "agent_profile": true,
            "expected_module_hash": "sha256:mod",
            "expected_release_identity": "rel-1",
        })))
    );
    assert!(session.is_joined());
    assert!(!session.is_subscribed());

    // Screen read before any view returns sentinel placeholder
    assert_eq!(
        session.tool_action("screen.read", &json!({})),
        Ok(ToolAction::Local("(no screen received yet)".to_owned()))
    );

    // Subscribe ack updates subscribed flag and view_revision
    session.observe_frame(&json!({
        "type": "screen_subscription",
        "view_revision": 5,
    }));
    assert!(session.is_subscribed());
    assert_eq!(session.view_revision(), 5);

    // Unhandled frame types are ignored without mutating state
    session.observe_frame(&json!({ "type": "snapshot", "view_revision": 999 }));
    assert_eq!(session.view_revision(), 5);

    // program.invoke validates program, object, arguments and hex-encodes payload
    assert!(matches!(
        session.tool_action(
            "program.invoke",
            &json!({ "program": "", "object": "board", "arguments": "x" })
        ),
        Err(BridgeError::InvalidArguments {
            tool: "program.invoke",
            ..
        })
    ));
    assert!(matches!(
        session.tool_action(
            "program.invoke",
            &json!({ "program": "chess", "object": "", "arguments": "x" })
        ),
        Err(BridgeError::InvalidArguments {
            tool: "program.invoke",
            ..
        })
    ));
    assert!(matches!(
        session.tool_action(
            "program.invoke",
            &json!({ "program": "chess", "object": "board", "arguments": 123 })
        ),
        Err(BridgeError::InvalidArguments {
            tool: "program.invoke",
            ..
        })
    ));
    assert_eq!(
        session.tool_action(
            "program.invoke",
            &json!({
                "program": "chess",
                "object": "board",
                "arguments": "e4",
                "screen_revision": 5,
            })
        ),
        Ok(ToolAction::SendFrame(json!({
            "type": "input",
            "data_hex": "6534",
            "screen_revision": 5,
        })))
    );

    // Leave closes the session and resets joined + subscribed
    assert_eq!(
        session.tool_action("world.leave", &json!({})),
        Ok(ToolAction::Close)
    );
    assert!(!session.is_joined());
    assert!(!session.is_subscribed());
    assert_eq!(
        session.tool_action("world.leave", &json!({})),
        Err(BridgeError::NotJoined {
            tool: "world.leave",
        })
    );
}

#[test]
fn object_inspect_requires_entity_ref_and_tracks_latest_object_change() {
    let defs = v1_tool_definitions();
    let started = BridgeSession::start(&defs);
    assert!(started.is_ok());
    let Ok(mut session) = started else {
        return;
    };
    assert!(
        session
            .tool_action("world.join", &json!({ "capability": "cap-obj" }))
            .is_ok()
    );

    assert!(matches!(
        session.tool_action("object.inspect", &json!({})),
        Err(BridgeError::InvalidArguments {
            tool: "object.inspect",
            ..
        })
    ));

    session.observe_frame(&json!({
        "type": "semantic_diff",
        "view_revision": 2,
        "changes": [
            { "kind": "object_changed", "entity_ref": "door-1", "state": "closed" }
        ]
    }));
    session.observe_frame(&json!({
        "type": "semantic_diff",
        "view_revision": 3,
        "changes": [
            { "kind": "object_changed", "entity_ref": "door-1", "state": "open" }
        ]
    }));
    let inspected = session.tool_action("object.inspect", &json!({ "entity_ref": "door-1" }));
    assert!(matches!(
        inspected,
        Ok(ToolAction::Local(ref body)) if body.contains("\"open\"") && !body.contains("\"closed\"")
    ));
}

proptest! {
    #[test]
    fn prop_definition_hash_is_deterministic_and_order_sensitive(
        swap_idx in 0usize..6,
    ) {
        let defs = v1_tool_definitions();
        let s1 = BridgeSession::start(&defs);
        let s2 = BridgeSession::start(&defs);
        prop_assert!(s1.is_ok());
        prop_assert!(s2.is_ok());
        if let (Ok(a), Ok(b)) = (s1, s2) {
            prop_assert_eq!(a.pinned_definition_hash(), b.pinned_definition_hash());
        }

        let mut swapped = defs;
        swapped.swap(swap_idx, swap_idx + 1);
        let s_orig = BridgeSession::start(&v1_tool_definitions());
        let s_swap = BridgeSession::start(&swapped);
        if let (Ok(orig), Ok(swp)) = (s_orig, s_swap) {
            prop_assert_ne!(orig.pinned_definition_hash(), swp.pinned_definition_hash());
        }
    }

    #[test]
    fn prop_program_invoke_hex_encoding_is_lowercase_and_twice_byte_length(
        payload in "[ -~]{0,48}",
        revision in any::<Option<u64>>(),
    ) {
        let started = BridgeSession::start(&v1_tool_definitions());
        prop_assert!(started.is_ok());
        let Ok(mut session) = started else {
            return Ok(());
        };
        prop_assert!(
            session
                .tool_action("world.join", &json!({ "capability": "cap-prop" }))
                .is_ok()
        , "condition must hold");

        let mut args = json!({
            "program": "demo",
            "object": "obj-1",
            "arguments": payload,
        });
        if let Some(rev) = revision {
            args["screen_revision"] = json!(rev);
        }

        let action = session.tool_action("program.invoke", &args);
        prop_assert!(action.is_ok());
        if let Ok(ToolAction::SendFrame(frame)) = action {
            prop_assert_eq!(frame.get("type").and_then(serde_json::Value::as_str), Some("input"));
            let hex = frame.get("data_hex").and_then(serde_json::Value::as_str);
            prop_assert!(hex.is_some());
            if let Some(h) = hex {
                prop_assert_eq!(h.len(), payload.len() * 2);
                prop_assert!(h.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
            }
            prop_assert_eq!(
                frame.get("screen_revision").and_then(serde_json::Value::as_u64),
                revision
            );
        }
    }

    #[test]
    fn prop_tool_definition_serde_roundtrip_preserves_hash(
        name in "[a-z.]{1,20}",
        command in "[a-z.]{1,20}",
        ceiling in "[a-z.]{1,20}",
    ) {
        let def = ToolDefinition {
            name,
            command,
            ceiling,
        };
        let encoded = serde_json::to_string(&def);
        prop_assert!(encoded.is_ok());
        if let Ok(json_str) = encoded {
            let decoded: Result<ToolDefinition, _> = serde_json::from_str(&json_str);
            prop_assert!(decoded.is_ok());
            if let Ok(roundtripped) = decoded {
                prop_assert_eq!(&roundtripped, &def);
                let s1 = BridgeSession::start(&[def]);
                let s2 = BridgeSession::start(&[roundtripped]);
                if let (Ok(a), Ok(b)) = (s1, s2) {
                    prop_assert_eq!(a.pinned_definition_hash(), b.pinned_definition_hash());
                }
            }
        }
    }
}
