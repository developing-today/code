//! Contract tests for `atlas_core::antigravity`.

use std::path::Path;

use atlas_core::antigravity::parse_antigravity_transcript;

#[test]
fn empty_and_invalid_transcripts_return_none() {
    let p = Path::new("transcript.jsonl");
    assert!(parse_antigravity_transcript("s-1", None, p, b"").is_none());
    assert!(parse_antigravity_transcript("s-2", Some("t".to_string()), p, b"not-json\n").is_none());
}
