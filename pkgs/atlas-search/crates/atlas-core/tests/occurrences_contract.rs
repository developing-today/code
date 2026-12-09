//! Contract tests for `atlas_core::occurrences`.

use atlas_core::classification::Tier;
use atlas_core::occurrences::ChunkOccurrence;

#[test]
fn chunk_occurrence_to_json_includes_root_id_only_when_present() {
    let without_root = ChunkOccurrence {
        shard: "s1".to_string(),
        tier: Tier::Internal,
        canonical_hash: "a".repeat(64),
        source: "repo@abc:README.md".to_string(),
        span_start: 0,
        span_end: 42,
        observed_at: "2026-12-09T00:00:00Z".to_string(),
        root_id: None,
    };
    let j1 = without_root.to_json();
    assert_eq!(j1["shard"], "s1");
    assert!(j1.get("root_id").is_none());

    let mut with_root = without_root;
    with_root.root_id = Some("root-9".to_string());
    let j2 = with_root.to_json();
    assert_eq!(j2["root_id"], "root-9");
}
