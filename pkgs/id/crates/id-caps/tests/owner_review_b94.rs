#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::owner_review::{
    DEFAULT_REVIEW_TTL_SECS, ReviewError, ReviewQueue, RoleEdit, WorldReview, refusal_digests,
    reviewed_roles, short_key,
};

#[test]
fn short_key_formats_stable_hex_prefix_and_empty_world_review_renders() {
    let key = [0xab_u8; 32];
    let short = short_key(&key);
    assert!(!short.is_empty());
    assert!(short.chars().all(|c| c.is_ascii_hexdigit()));

    let review = WorldReview::from_audit("empty-world", std::iter::empty(), 10);
    assert_eq!(review.world, "empty-world");
    assert!(review.agents.is_empty());
    assert!(review.agent(&key).is_none());
    assert!(reviewed_roles(&review).is_empty());
    assert!(!review.render().is_empty());
}

#[test]
fn review_queue_refuses_unknown_request_and_handles_empty_expire() {
    let mut queue = ReviewQueue::new(DEFAULT_REVIEW_TTL_SECS);
    assert!(queue.pending().is_empty());
    assert!(queue.resolutions().is_empty());
    assert!(queue.request(42).is_none());
    assert!(queue.expire(1_000).is_empty());
    assert_eq!(
        queue.deny(42, "owner", 1_000),
        Err(ReviewError::NotPending { request_id: 42 })
    );
}

#[test]
fn role_edit_render_and_empty_refusal_digests_behave_deterministically() {
    let edit = RoleEdit::AddTool {
        role: "scout".to_owned(),
        tool: "chat.post".to_owned(),
    };
    let rendered = edit.render();
    assert!(rendered.contains("scout"));
    assert!(rendered.contains("chat.post"));

    let digests = refusal_digests(std::iter::empty(), |_| 1);
    assert!(digests.is_empty());
}
