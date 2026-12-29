#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::mcp_bridge::{BridgeSession, v1_tool_definitions};
use id_caps::mcp_policy::{
    AuditLog, CapabilityCeiling, PolicySession, QUOTA_PARK_EVENT, Quota, RateLimit, RoleGrant,
};
use id_caps::role_config::QuotaClass;

fn sample_grant() -> RoleGrant {
    RoleGrant {
        agent_key: [5u8; 32],
        agent_label: "archivist".to_owned(),
        owner: "drew".to_owned(),
        world: "world-b82".to_owned(),
        capability_ref: "cap-ref-1".to_owned(),
        ceiling: CapabilityCeiling {
            tools: BTreeSet::from(["screen.read".to_owned()]),
            worlds: BTreeSet::from(["world-b82".to_owned()]),
            object_classes: BTreeSet::new(),
            program_allowlist: BTreeSet::new(),
        },
        role: "reader".to_owned(),
        quota_class: QuotaClass {
            budget: Quota {
                frames: 10,
                tool_calls: 10,
                program_invocations: 0,
            },
            replenishment: None,
        },
        rate_limits: vec![RateLimit {
            tool: "screen.read".to_owned(),
            max_calls: 5,
            window_secs: 60,
        }],
    }
}

#[test]
fn quota_zero_and_park_event_constant() {
    assert_eq!(QUOTA_PARK_EVENT, "agent parked, quota exhausted");
    let z = Quota::zero();
    assert_eq!(z.frames, 0);
    assert_eq!(z.tool_calls, 0);
    assert_eq!(z.program_invocations, 0);
}

#[test]
fn audit_log_starts_empty_and_verifies() {
    let key = SigningKey::from_bytes(&[9u8; 32]);
    let log = AuditLog::new(key.clone());
    assert_eq!(log.host_verifying_key(), key.verifying_key());
    assert!(log.events().is_empty());
    log.verify().unwrap();
}

#[test]
fn policy_session_initializes_and_renders_owner_summary() {
    let defs = v1_tool_definitions();
    let bridge = BridgeSession::start(&defs).unwrap();
    let host_key = SigningKey::from_bytes(&[8u8; 32]);
    let session = PolicySession::new(sample_grant(), bridge, host_key, 1_000);

    assert!(!session.is_parked());
    assert_eq!(session.spend(1_000), Quota::zero());
    assert!(session.audit_events().is_empty());
    session.verify_audit().unwrap();

    let summary = session.owner_summary(1_000);
    let rendered = summary.render();
    assert!(rendered.contains("archivist"));
}
