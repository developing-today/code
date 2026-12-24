#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::mcp_bridge::{BridgeSession, v1_tool_definitions};
use id_caps::mcp_policy::{
    CapabilityCeiling, CeilingLeg, PolicyOutcome, PolicySession, QUOTA_PARK_EVENT, Quota,
    RefusalKind, RoleGrant, verify_audit_chain,
};
use id_caps::role_config::QuotaClass;
use serde_json::json;

#[test]
fn policy_session_executes_refuses_ceiling_and_verifies_audit_chain() {
    assert!(!QUOTA_PARK_EVENT.is_empty());
    assert!(CeilingLeg::from_detail("tool chat.post is outside the capability ceiling").is_some());

    let host_key = SigningKey::from_bytes(&[5_u8; 32]);
    let grant = RoleGrant {
        agent_key: [1_u8; 32],
        agent_label: "scout".to_owned(),
        owner: "drew".to_owned(),
        world: "arena".to_owned(),
        capability_ref: "grant-1".to_owned(),
        ceiling: CapabilityCeiling {
            tools: BTreeSet::from(["world.join".to_owned()]),
            worlds: BTreeSet::from(["arena".to_owned()]),
            object_classes: BTreeSet::new(),
            program_allowlist: BTreeSet::new(),
        },
        role: "scout".to_owned(),
        quota_class: QuotaClass {
            budget: Quota {
                frames: 10,
                tool_calls: 10,
                program_invocations: 2,
            },
            replenishment: None,
        },
        rate_limits: Vec::new(),
    };

    let bridge = BridgeSession::start(&v1_tool_definitions()).unwrap();
    let mut session = PolicySession::new(grant, bridge, host_key, 1_000);
    assert!(!session.is_parked());

    let join = session.act(
        "world.join",
        &json!({"world": "arena", "capability": "guest"}),
        1_001,
    );
    assert!(matches!(join, PolicyOutcome::Executed(_)));

    let refused = session.act("chat.post", &json!({"text": "hi"}), 1_002);
    match refused {
        PolicyOutcome::Refused(r) => assert_eq!(r.kind, RefusalKind::Ceiling),
        PolicyOutcome::Executed(_) => panic!("expected ceiling refusal"),
    }

    session.verify_audit().unwrap();
    verify_audit_chain(session.audit_events(), &session.host_verifying_key()).unwrap();
    let summary = session.owner_summary(1_003);
    assert_eq!(summary.actions, 2);
    assert_eq!(summary.executed, 1);
    assert_eq!(summary.refusals, 1);
    assert!(!summary.render().is_empty());
}
