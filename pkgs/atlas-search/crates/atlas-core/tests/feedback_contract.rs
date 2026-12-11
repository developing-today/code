//! Contract tests for `atlas_core::feedback`.

use atlas_core::feedback::{
    normalise_requester_kind, FeedbackInput, Vote, FEEDBACK_SCHEMA, LEGACY_REQUESTER_KIND,
    MAX_COMMENT_BYTES, REQUESTER_KINDS,
};

#[test]
fn feedback_constants_and_requester_normalisation() {
    assert_eq!(FEEDBACK_SCHEMA, "atlas-feedback/v1");
    assert_eq!(MAX_COMMENT_BYTES, 256 * 1024);
    assert_eq!(LEGACY_REQUESTER_KIND, "drew");
    assert_eq!(REQUESTER_KINDS, ["owner", "agent", "user", "anonymous"]);

    assert_eq!(normalise_requester_kind("drew"), "owner");
    assert_eq!(normalise_requester_kind("agent"), "agent");
}

#[test]
fn vote_parse_and_feedback_input_validation() {
    assert_eq!(Vote::Up.as_str(), "up");
    assert_eq!(Vote::Down.as_str(), "down");
    assert_eq!(Vote::parse("up").unwrap(), Vote::Up);
    assert_eq!(Vote::parse("down").unwrap(), Vote::Down);
    assert!(Vote::parse("sideways").is_err());

    let valid = FeedbackInput::new("q-123", Vote::Up);
    assert!(valid.validate().is_ok());

    let empty_qid = FeedbackInput::new("", Vote::Down);
    assert!(empty_qid.validate().is_err());
}
