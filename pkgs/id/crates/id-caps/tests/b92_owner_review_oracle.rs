#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::mcp_bridge::{BridgeSession, v1_tool_definitions};
use id_caps::mcp_policy::{CapabilityCeiling, PolicySession, Quota, RoleGrant};
use id_caps::owner_review::{
    OfferRefusal, ReviewDecision, ReviewError, ReviewQueue, WorldReview, short_key,
};
use id_caps::role_config::{QuotaClass, ReviewPolicy};
use serde_json::json;

fn refused_session() -> PolicySession {
    let grant = RoleGrant {
        agent_key: [9u8; 32],
        agent_label: "bot-9".to_owned(),
        owner: "alice".to_owned(),
        world: "arena".to_owned(),
        capability_ref: "cap:9".to_owned(),
        ceiling: CapabilityCeiling {
            tools: BTreeSet::from(["world.join".to_owned()]),
            worlds: BTreeSet::from(["arena".to_owned()]),
            object_classes: BTreeSet::new(),
            program_allowlist: BTreeSet::new(),
        },
        role: "participant".to_owned(),
        quota_class: QuotaClass {
            budget: Quota {
                frames: 10,
                tool_calls: 10,
                program_invocations: 5,
            },
            replenishment: None,
        },
        rate_limits: Vec::new(),
    };
    let bridge = BridgeSession::start(&v1_tool_definitions()).unwrap();
    let mut sess = PolicySession::new(grant, bridge, SigningKey::from_bytes(&[8u8; 32]), 1_000);
    // The queueable refusal must be a ceiling refusal: world.leave is
    // never refused, so refuse chat.post (outside the ceiling) instead.
    let _ = sess.act("chat.post", &json!({}), 1_001);
    sess
}

#[test]
fn queue_refuses_offer_when_queueing_is_disabled() {
    let sess = refused_session();
    let mut queue = ReviewQueue::new(60);
    let off = ReviewPolicy {
        queue_above_ceiling: false,
        digest_every_refusals: 0,
    };
    assert_eq!(
        queue
            .offer(&sess, &off, "world.leave", &json!({}), 1_002)
            .unwrap_err(),
        OfferRefusal::QueueingOff
    );
}

#[test]
fn owner_can_deny_pending_request_and_non_owner_is_refused() {
    let sess = refused_session();
    let mut queue = ReviewQueue::new(60);
    let on = ReviewPolicy {
        queue_above_ceiling: true,
        digest_every_refusals: 0,
    };
    let req_id = queue
        .offer(&sess, &on, "chat.post", &json!({}), 1_002)
        .unwrap();
    assert_eq!(queue.pending().len(), 1);
    assert!(matches!(
        queue.deny(req_id, "mallory", 1_005).unwrap_err(),
        ReviewError::NotOwner { .. }
    ));
    queue.deny(req_id, "alice", 1_006).unwrap();
    assert!(queue.pending().is_empty());
    assert_eq!(queue.resolutions()[0].decision, ReviewDecision::Denied);
}

#[test]
fn queue_expires_stale_requests_and_world_review_renders() {
    let sess = refused_session();
    let mut queue = ReviewQueue::new(30);
    let on = ReviewPolicy {
        queue_above_ceiling: true,
        digest_every_refusals: 0,
    };
    let req_id = queue
        .offer(&sess, &on, "chat.post", &json!({}), 1_000)
        .unwrap();
    let expired = queue.expire(1_050);
    assert_eq!(expired, vec![req_id]);

    let review = WorldReview::from_audit("arena", [sess.audit_events()], 5);
    assert!(review.agent(&[9u8; 32]).is_some());
    assert!(!short_key(&[9u8; 32]).is_empty());
    assert!(!review.render().is_empty());
}
