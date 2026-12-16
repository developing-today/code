//! Contract tests for `atlas_core::muse`.

use std::path::Path;

use atlas_core::muse::parse_muse_session;

#[test]
fn parse_muse_session_returns_none_for_empty_or_invalid() {
    let p = Path::new("session.jsonl");
    assert!(parse_muse_session(p, b"").is_none());
    assert!(parse_muse_session(p, b"not-json\n").is_none());
}
