#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::owner_review::{
    DEFAULT_REVIEW_TTL_SECS, ReviewLine, ReviewQueue, ReviewVerdict, short_key,
};

#[test]
fn short_key_formats_lowercase_hex_prefix() {
    let key = [0xabu8; 32];
    let short = short_key(&key);
    assert!(!short.is_empty());
    assert!(short.chars().all(|c| c.is_ascii_hexdigit()));
    assert_eq!(DEFAULT_REVIEW_TTL_SECS, 24 * 60 * 60);
}

#[test]
fn review_queue_starts_empty_and_rejects_unknown_deny() {
    let mut queue = ReviewQueue::new(DEFAULT_REVIEW_TTL_SECS);
    assert!(queue.pending().is_empty());
    assert!(queue.resolutions().is_empty());
    assert!(queue.request(1).is_none());
    assert!(queue.expire(1_700_000_000).is_empty());
    assert!(queue.deny(999, "owner-a", 1_700_000_000).is_err());
}

#[test]
fn review_line_and_verdict_round_trip_through_json() {
    let line = ReviewLine {
        seq: 42,
        tool: "chat.post".to_owned(),
        object: Some("room-1".to_owned()),
        verdict: ReviewVerdict::OwnerApproved {
            request_id: 7,
            approver: "alice".to_owned(),
        },
    };
    let json = serde_json::to_string(&line).unwrap();
    let decoded: ReviewLine = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded, line);
}
