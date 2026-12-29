//! Integration regression tests for `id_store::cold_compactor` (Refs #21512).

use anyhow::Result;
use id_store::cold_compactor::{
    ColdEvent, CompactionConfig, MAX_SEGMENT_BYTES, MIN_SEGMENT_BYTES, SubjectBloom, plan,
};

fn ev(
    tenant: &str,
    graph: &str,
    predicate: &str,
    subject: &str,
    seq: u64,
    encoded_bytes: u64,
    hash_byte: u8,
) -> ColdEvent {
    ColdEvent {
        tenant: tenant.to_owned(),
        graph: graph.to_owned(),
        predicate: predicate.to_owned(),
        subject: subject.to_owned(),
        seq,
        encoded_bytes,
        hash: [hash_byte; 32],
    }
}

#[test]
fn config_coherence_and_tenant_graph_isolation_with_oversize_flag() {
    let default_cfg = CompactionConfig::default();
    assert!(default_cfg.is_valid());
    assert_eq!(default_cfg.min_bytes, MIN_SEGMENT_BYTES);
    assert_eq!(default_cfg.max_bytes, MAX_SEGMENT_BYTES);

    let invalid_cfg = CompactionConfig {
        min_bytes: 200,
        target_bytes: 100,
        max_bytes: 300,
    };
    assert!(!invalid_cfg.is_valid());
    assert!(
        plan(&[ev("t1", "g1", "p", "s", 1, 50, 1)], &invalid_cfg)
            .segments
            .is_empty()
    );

    let cfg = CompactionConfig {
        min_bytes: 100,
        target_bytes: 200,
        max_bytes: 300,
    };

    let events = vec![
        ev("tenant-b", "g1", "edge", "sub-2", 1, 80, 0x02),
        ev("tenant-a", "g1", "edge", "sub-1", 1, 80, 0x01),
        // Exact duplicate of tenant-a/g1/edge/sub-1/1 should be deduplicated.
        ev("tenant-a", "g1", "edge", "sub-1", 1, 80, 0x01),
        // Oversize single event in tenant-a/g2 gets its own oversize segment.
        ev("tenant-a", "g2", "blob", "sub-big", 1, 500, 0x03),
    ];

    let compacted = plan(&events, &cfg);
    assert!(!compacted.has_conflicts());
    assert_eq!(compacted.duplicates_dropped, 1);
    assert_eq!(compacted.total_events(), 3);
    assert_eq!(compacted.segments.len(), 3);
    assert_eq!(compacted.oversize_count(), 1);

    assert_eq!(compacted.segments[0].tenant, "tenant-a");
    assert_eq!(compacted.segments[0].graph, "g1");
    assert!(!compacted.segments[0].oversize);
    assert!(compacted.segments[0].subjects.may_contain("sub-1"));

    assert_eq!(compacted.segments[1].tenant, "tenant-a");
    assert_eq!(compacted.segments[1].graph, "g2");
    assert!(compacted.segments[1].oversize);
    assert!(compacted.segments[1].subjects.may_contain("sub-big"));

    assert_eq!(compacted.segments[2].tenant, "tenant-b");
    assert_eq!(compacted.segments[2].graph, "g1");
    assert!(!compacted.segments[2].oversize);
    assert_ne!(compacted.manifest_digest(), [0u8; 32]);
}

#[test]
fn planner_refuses_same_key_different_hash_conflicts() {
    let cfg = CompactionConfig {
        min_bytes: 50,
        target_bytes: 100,
        max_bytes: 200,
    };
    let events = vec![
        ev("t1", "g1", "p", "sub-fork", 7, 60, 0xAA),
        ev("t1", "g1", "p", "sub-fork", 7, 60, 0xBB),
        ev("t1", "g1", "p", "sub-clean", 8, 60, 0xCC),
    ];

    let compacted = plan(&events, &cfg);
    assert!(compacted.has_conflicts());
    assert_eq!(compacted.conflicts.len(), 1);
    assert_eq!(compacted.conflicts[0].hashes.len(), 2);
    // Neither conflicting event is planned; only the clean event lands.
    assert_eq!(compacted.total_events(), 1);
    assert_eq!(compacted.segments.len(), 1);
    assert!(compacted.segments[0].subjects.may_contain("sub-clean"));
}

#[test]
fn subject_bloom_roundtrips_and_never_false_negatives() -> Result<()> {
    let subjects = ["alpha", "beta", "gamma", "delta"];
    let bloom = SubjectBloom::from_subjects(subjects.iter().copied());
    assert!(!bloom.is_empty());

    let encoded = bloom.encode();
    let decoded = SubjectBloom::decode(&encoded)?;
    assert_eq!(decoded.word_len(), bloom.word_len());
    assert_eq!(decoded.hash_count(), bloom.hash_count());
    for s in subjects {
        assert!(decoded.may_contain(s));
    }
    Ok(())
}
