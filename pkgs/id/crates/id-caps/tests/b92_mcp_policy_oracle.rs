#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::mcp_bridge::{v1_tool_definitions, BridgeSession};
use id_caps::mcp_policy::{
    CapabilityCeiling, PolicyOutcome, PolicySession, Quota, RefusalKind, RoleGrant,
};
use id_caps::role_config::QuotaClass;
use serde_json::json;

fn session_with(tools: &[&str], budget_calls: u64) -> PolicySession {
    let grant = RoleGrant {
        agent_key: [5u8; 32],
        agent_label: "bot-1".to_owned(),
        owner: "alice".to_owned(),
        world: "arena".to_owned(),
        capability_ref: "cap:1".to_owned(),
        ceiling: CapabilityCeiling {
            tools: tools.iter().map(|s| (*s).to_owned()).collect(),
            worlds: BTreeSet::from(["arena".to_owned()]),
            object_classes: BTreeSet::new(),
            program_allowlist: BTreeSet::new(),
        },
        role: "participant".to_owned(),
        quota_class: QuotaClass {
            budget: Quota {
                frames: 100,
                tool_calls: budget_calls,
                program_invocations: 10,
            },
            replenishment: None,
        },
        rate_limits: Vec::new(),
    };
    let bridge = BridgeSession::start(&v1_tool_definitions()).unwrap();
    let host_key = SigningKey::from_bytes(&[6u8; 32]);
    PolicySession::new(grant, bridge, host_key, 1_000)
}

#[test]
fn action_outside_tool_ceiling_is_refused_and_audited() {
    let mut sess = session_with(&["world.join"], 10);
    // world.leave is the never-refused exit in current act(); a plain
    // outside-ceiling tool (chat.post) exercises the ceiling refusal.
    let outcome = sess.act("chat.post", &json!({"text": "hi"}), 1_001);
    match outcome {
        PolicyOutcome::Refused(refusal) => assert_eq!(refusal.kind, RefusalKind::Ceiling),
        PolicyOutcome::Executed(_) => assert!(false),
    }
    assert_eq!(sess.audit_events().len(), 1);
    assert!(sess.verify_audit().is_ok());
}

#[test]
fn quota_exhaustion_parks_session_with_park_event() {
    let mut sess = session_with(&["world.join"], 0);
    let outcome = sess.act("world.join", &json!({"world": "arena"}), 1_002);
    match outcome {
        PolicyOutcome::Refused(refusal) => {
            assert_eq!(refusal.kind, RefusalKind::Quota);
            assert!(refusal.park_event.is_some());
        }
        PolicyOutcome::Executed(_) => assert!(false),
    }
    assert!(sess.is_parked());
}

#[test]
fn owner_summary_counts_executed_and_refused_actions() {
    let mut sess = session_with(&["world.join"], 5);
    let _ = sess.act("world.join", &json!({"world": "arena"}), 1_001);
    let _ = sess.act("world.leave", &json!({}), 1_002);
    let summary = sess.owner_summary(1_003);
    assert_eq!(summary.actions, 2);
    assert_eq!(summary.executed, 1);
    assert_eq!(summary.refusals, 1);
    assert!(!summary.render().is_empty());
}
