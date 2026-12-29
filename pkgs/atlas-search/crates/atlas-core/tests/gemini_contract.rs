//! Contract tests for `atlas_core::gemini`.

use std::path::Path;

use atlas_core::gemini::parse_gemini_root;

#[test]
fn parse_gemini_root_returns_empty_vec() {
    let sessions = parse_gemini_root(Path::new("/nonexistent")).expect("gemini root succeeds");
    assert!(sessions.is_empty());
}
