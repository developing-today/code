#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::owner_review::{
    DEFAULT_REVIEW_TTL_SECS, ReviewError, ReviewQueue, RoleEdit, WorldReview, refusal_digests,
    reviewed_roles, short_key,
};

#[test]
fn short_key_produces_deterministic_non_empty_hex_prefix() {
    let k1 = short_key(&[0xAB; 32]);
    let k2 = short_key(&[0xAB; 32]);
    let k3 = short_key(&[0xCD; 32]);
    assert_eq!(k1, k2);
    assert_ne!(k1, k3);
    assert!(!k1.is_empty());
}

#[test]
fn empty_review_queue_handles_deny_and_expire_cleanly() {
    let mut queue = ReviewQueue::new(DEFAULT_REVIEW_TTL_SECS);
    assert!(queue.pending().is_empty());
    assert!(queue.resolutions().is_empty());
    assert!(queue.expire(1_000).is_empty());
    assert_eq!(
        queue.deny(99, "owner-1", 1_000),
        Err(ReviewError::NotPending { request_id: 99 })
    );
}

#[test]
fn empty_world_review_and_role_edit_render_cleanly() {
    let review = WorldReview::from_audit("w1", std::iter::empty::<&[_]>(), 10);
    assert_eq!(review.world, "w1");
    assert!(review.agents.is_empty());
    assert!(reviewed_roles(&review).is_empty());
    assert!(refusal_digests(std::iter::empty::<&[_]>(), |_| 3).is_empty());

    let edit = RoleEdit::AddTool {
        role: "helper".to_owned(),
        tool: "screen.read".to_owned(),
    };
    let rendered = edit.render();
    assert!(rendered.contains("helper"));
    assert!(rendered.contains("screen.read"));
}
