//! Integration tests for `id_store::cold_compactor` covering tenant/graph
//! segment sealing, duplicate deduplication vs fork conflict refusal,
//! oversize single-event segments, and `SubjectBloom` round-trips.
//!
//! Refs #21512, Refs #18490.

use id_store::cold_compactor::{
    ColdEvent, CompactionConfig, MAX_BLOOM_WORDS, MIN_BLOOM_WORDS, SubjectBloom, plan,
};

fn ev(
    tenant: &str,
    graph: &str,
    predicate: &str,
    subject: &str,
    seq: u64,
    encoded_bytes: u64,
    hash_tag: u8,
) -> ColdEvent {
    ColdEvent {
        tenant: String::from(tenant),
        graph: String::from(graph),
        predicate: String::from(predicate),
        subject: String::from(subject),
        seq,
        encoded_bytes,
        hash: [hash_tag; 32],
    }
}

#[test]
fn invalid_or_empty_inputs_produce_empty_plan() {
    let invalid_zero = CompactionConfig {
        min_bytes: 0,
        target_bytes: 100,
        max_bytes: 200,
    };
    assert!(!invalid_zero.is_valid());

    let invalid_order = CompactionConfig {
        min_bytes: 300,
        target_bytes: 200,
        max_bytes: 400,
    };
    assert!(!invalid_order.is_valid());

    let sample = vec![ev("t1", "g1", "p", "s1", 1, 64, 0x01)];
    let empty_from_bad_cfg = plan(&sample, &invalid_order);
    assert!(empty_from_bad_cfg.segments.is_empty());
    assert!(empty_from_bad_cfg.conflicts.is_empty());
    assert_eq!(empty_from_bad_cfg.total_events(), 0);

    let default_cfg = CompactionConfig::default();
    assert!(default_cfg.is_valid());
    let empty_from_no_events = plan(&[], &default_cfg);
    assert!(empty_from_no_events.segments.is_empty());
    assert_eq!(empty_from_no_events.total_events(), 0);
}

#[test]
fn segments_never_cross_tenant_or_graph_boundaries_and_dedup_identical_events() {
    let cfg = CompactionConfig {
        min_bytes: 100,
        target_bytes: 1_000,
        max_bytes: 2_000,
    };

    // Unsorted input across two tenants and two graphs plus one byte-identical duplicate.
    let events = vec![
        ev("tenant-b", "g1", "rel", "sub-2", 2, 120, 0x22),
        ev("tenant-a", "g2", "rel", "sub-1", 1, 100, 0x33),
        ev("tenant-a", "g1", "rel", "sub-1", 1, 100, 0x11),
        ev("tenant-a", "g1", "rel", "sub-1", 1, 100, 0x11),
        ev("tenant-a", "g1", "rel", "sub-1", 2, 100, 0x12),
    ];

    let outcome = plan(&events, &cfg);
    assert!(outcome.conflicts.is_empty());
    assert_eq!(outcome.duplicates_dropped, 1);
    assert_eq!(outcome.total_events(), 4);
    assert_eq!(outcome.segments.len(), 3);

    // Segments are ordered by (tenant, graph) and never mix namespaces.
    assert_eq!(outcome.segments[0].tenant, "tenant-a");
    assert_eq!(outcome.segments[0].graph, "g1");
    assert_eq!(outcome.segments[0].event_count, 2);
    assert!(outcome.segments[0].subjects.may_contain("sub-1"));

    assert_eq!(outcome.segments[1].tenant, "tenant-a");
    assert_eq!(outcome.segments[1].graph, "g2");
    assert_eq!(outcome.segments[1].event_count, 1);

    assert_eq!(outcome.segments[2].tenant, "tenant-b");
    assert_eq!(outcome.segments[2].graph, "g1");
    assert_eq!(outcome.segments[2].event_count, 1);

    // Reversed input order produces the exact same manifest digest.
    let mut reversed = events;
    reversed.reverse();
    let reversed_outcome = plan(&reversed, &cfg);
    assert_eq!(
        outcome.manifest_digest(),
        reversed_outcome.manifest_digest()
    );
}

#[test]
fn fork_conflicts_are_refused_and_oversize_events_seal_solo_segments() {
    let cfg = CompactionConfig {
        min_bytes: 50,
        target_bytes: 100,
        max_bytes: 200,
    };

    let events = vec![
        // Same sort key, different content hashes -> PlanConflict, neither planned.
        ev("t1", "g1", "edge", "fork-sub", 1, 60, 0xAA),
        ev("t1", "g1", "edge", "fork-sub", 1, 60, 0xBB),
        // Normal event.
        ev("t1", "g1", "edge", "ok-sub", 1, 60, 0x01),
        // Oversize single event (> max_bytes=200) -> solo segment with oversize == true.
        ev("t1", "g1", "edge", "huge-sub", 2, 500, 0x02),
    ];

    let outcome = plan(&events, &cfg);
    assert_eq!(outcome.conflicts.len(), 1);
    assert_eq!(outcome.conflicts[0].hashes.len(), 2);
    assert_eq!(outcome.total_events(), 2);
    assert_eq!(outcome.segments.len(), 2);

    // Segments come out in production's sort-key order (tenant, graph,
    // predicate, subject, seq — cold_compactor.rs:113), NOT input order:
    // "huge-sub" sorts before "ok-sub", so the oversize solo segment is
    // first. The oversize event still seals solo (500 > target 100 on add),
    // and the normal event forms the second segment.
    assert!(outcome.segments[0].oversize);
    assert_eq!(outcome.segments[0].total_bytes, 500);
    assert_eq!(outcome.segments[0].event_count, 1);
    assert!(outcome.segments[0].subjects.may_contain("huge-sub"));
    assert!(!outcome.segments[1].oversize);
    assert_eq!(outcome.segments[1].total_bytes, 60);
}

#[test]
fn subject_bloom_encode_decode_round_trips_and_never_has_false_negatives() -> Result<(), String> {
    let subjects = ["sub-alpha", "sub-beta", "sub-gamma", "sub-delta"];
    let bloom = SubjectBloom::from_subjects(subjects.iter().copied());
    assert!(!bloom.is_empty());
    assert!(bloom.word_len() >= MIN_BLOOM_WORDS);
    assert!(bloom.word_len() <= MAX_BLOOM_WORDS);
    assert_eq!(bloom.bit_len(), bloom.word_len() * 64);

    let encoded = bloom.encode();
    let decoded = SubjectBloom::decode(&encoded)
        .map_err(|err| format!("SubjectBloom::decode failed: {err:?}"))?;
    assert_eq!(decoded.word_len(), bloom.word_len());
    assert_eq!(decoded.hash_count(), bloom.hash_count());
    for s in subjects {
        assert!(decoded.may_contain(s));
    }

    // Truncated / malformed bytes must return Err.
    assert!(SubjectBloom::decode(&[0_u8; 4]).is_err());

    Ok(())
}
