//! Gemini conversation-export adapter (#14162).
//!
//! Mirrors `adapt_gemini` in the original `atlas-ingest.py`: Gemini has
//! no local app store — the source is Google Takeout (My Activity /
//! Gemini Apps activity, `.json` or `.html`) and the parser is a TODO
//! there. The Python adapter yields nothing (inventory only), and this
//! counterpart records the same decision explicitly: the parse is an
//! empty input until a Takeout parser is defined, at which point both
//! implementations gain it together.

use std::path::Path;

use rusqlite::Connection;

use crate::error::Result;
use crate::session_stage::{SessionRecord, SessionStageReport};

/// The Python template yields no sessions; neither does this
/// counterpart, for any root.
pub fn parse_gemini_root(_root: &Path) -> Result<Vec<SessionRecord>> {
    Ok(Vec::new())
}

/// Ingest a Gemini root: always an empty report, matching the Python
/// adapter's inventory-only behaviour.
pub fn ingest_gemini_root(
    _conn: &mut Connection,
    _unit_id: &str,
    root: &Path,
    _now: &str,
) -> Result<SessionStageReport> {
    let _ = parse_gemini_root(root)?;
    Ok(SessionStageReport::default())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Oracle: the Python template yields nothing for any root,
    /// existing or not.
    #[test]
    fn gemini_is_inventory_only() {
        let dir = std::env::temp_dir();
        assert!(parse_gemini_root(&dir).unwrap().is_empty());
        assert!(
            parse_gemini_root(Path::new("/nonexistent-gemini-root"))
                .unwrap()
                .is_empty()
        );
        let mut conn = Connection::open_in_memory().unwrap();
        let report = ingest_gemini_root(&mut conn, "unit-1", &dir, "now").unwrap();
        assert_eq!(report, SessionStageReport::default());
    }
}
