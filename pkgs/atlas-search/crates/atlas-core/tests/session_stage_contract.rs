//! Contract tests for `atlas_core::session_stage`.

use atlas_core::session_stage::{SESSION_CHUNK_CHARS, chunk_session_text};

#[test]
fn chunk_session_text_respects_chunk_budget() {
    assert_eq!(SESSION_CHUNK_CHARS, 3_500);

    let short = chunk_session_text("brief note");
    assert_eq!(short, vec!["brief note".to_string()]);

    let long_input = "a".repeat(SESSION_CHUNK_CHARS * 2 + 100);
    let chunks = chunk_session_text(&long_input);
    assert!(chunks.len() >= 2);
    assert!(chunks.iter().all(|c| !c.is_empty()));
}
