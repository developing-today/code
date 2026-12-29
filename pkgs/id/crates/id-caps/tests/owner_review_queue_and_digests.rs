#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::mcp_bridge::{BridgeSession, v1_tool_definitions};
use id_caps::mcp_policy::{CapabilityCeiling, PolicyOutcome, PolicySession, Quota, RoleGrant};
use id_caps::owner_review::{
    DEFAULT_REVIEW_TTL_SECS, ReviewQueue, WorldReview, refusal_digests, reviewed_roles, short_key,
};
use id_caps::role_config::{QuotaClass, ReviewPolicy};
use serde_json::json;

#[test]
fn review_queue_offer_deny_world_review_and_digests() {
    assert!(DEFAULT_REVIEW_TTL_SECS > 0);
    let agent_key = [4_u8; 32];
    assert!(!short_key(&agent_key).is_empty());

    let host_key = SigningKey::from_bytes(&[7_u8; 32]);
    let grant = RoleGrant {
        agent_key,
        agent_label: "helper".to_owned(),
        owner: "drew".to_owned(),
        world: "atlas".to_owned(),
        capability_ref: "grant-4".to_owned(),
        ceiling: CapabilityCeiling {
            tools: BTreeSet::from(["world.join".to_owned()]),
            worlds: BTreeSet::from(["atlas".to_owned()]),
            object_classes: BTreeSet::new(),
            program_allowlist: BTreeSet::new(),
        },
        role: "helper".to_owned(),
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
    let _ = session.act(
        "world.join",
        &json!({"world": "atlas", "capability": "guest"}),
        1_001,
    );
    let refused = session.act("chat.post", &json!({"text": "hi"}), 1_002);
    assert!(matches!(refused, PolicyOutcome::Refused(_)));

    let mut queue = ReviewQueue::new(DEFAULT_REVIEW_TTL_SECS);
    let policy = ReviewPolicy {
        queue_above_ceiling: true,
        digest_every_refusals: 1,
    };
    let req_id = queue
        .offer(
            &session,
            &policy,
            "chat.post",
            &json!({"text": "hi"}),
            1_002,
        )
        .unwrap();
    assert_eq!(queue.pending().len(), 1);
    assert!(queue.request(req_id).is_some());

    queue.deny(req_id, "drew", 1_005).unwrap();
    assert!(queue.pending().is_empty());
    assert_eq!(queue.resolutions().len(), 1);

    let review = WorldReview::from_audit("atlas", [session.audit_events()], 10);
    assert!(review.agent(&agent_key).is_some());
    assert!(!review.render().is_empty());
    assert!(reviewed_roles(&review).contains("helper"));

    let digests = refusal_digests([session.audit_events()], |_| 1);
    assert_eq!(digests.len(), 1);
    assert!(!digests[0].render().is_empty());
}
