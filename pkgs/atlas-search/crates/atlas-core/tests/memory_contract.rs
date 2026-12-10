//! Contract tests for `atlas_core::memory`.

use atlas_core::memory::{parse_memory_export, AGENT_MEMORY_UNIT, MEMORY_CORPORA};

#[test]
fn memory_constants_and_empty_export_parse() {
    assert_eq!(AGENT_MEMORY_UNIT, "agent-memory");
    assert_eq!(MEMORY_CORPORA.len(), 5);

    let entries = parse_memory_export("[]").expect("empty array must parse");
    assert!(entries.is_empty());
    assert!(parse_memory_export("{not-valid").is_err());
}
