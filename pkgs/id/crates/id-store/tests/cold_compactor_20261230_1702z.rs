//! Integration tests for `id_store::cold_compactor` covering compaction
//! configuration boundaries, `SubjectBloom` encode/decode validation,
//! deterministic planning, deduplication, conflict detection, tenant/graph
//! partitioning, and oversize segment isolation.
//!
//! Refs #21512.

use id_store::cold_compactor::{
    ColdEvent, CompactionConfig, DEFAULT_BLOOM_FP_RATE, LEGACY_BLOOM_BYTES, MAX_BLOOM_HASHES,
    MAX_BLOOM_WORDS, MAX_SEGMENT_BYTES, MIN_BLOOM_HASHES, MIN_BLOOM_WORDS, MIN_SEGMENT_BYTES,
    SubjectBloom, SubjectBloomDecodeError, plan,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn make_event(
    tenant: &str,
    graph: &str,
    predicate: &str,
    subject: &str,
    seq: u64,
    encoded_bytes: u64,
    hash_seed: u8,
) -> ColdEvent {
    ColdEvent {
        tenant: tenant.to_owned(),
        graph: graph.to_owned(),
        predicate: predicate.to_owned(),
        subject: subject.to_owned(),
        seq,
        encoded_bytes,
        hash: [hash_seed; 32],
    }
}

#[test]
fn compaction_config_defaults_and_validation_boundaries() {
    let default_cfg = CompactionConfig::default();
    assert_eq!(default_cfg.min_bytes, MIN_SEGMENT_BYTES);
    assert_eq!(default_cfg.max_bytes, MAX_SEGMENT_BYTES);
    assert!(default_cfg.is_valid());

    let tight_valid = CompactionConfig {
        min_bytes: 64,
        target_bytes: 64,
        max_bytes: 64,
    };
    assert!(tight_valid.is_valid());

    let zero_min = CompactionConfig {
        min_bytes: 0,
        target_bytes: 64,
        max_bytes: 128,
    };
    assert!(!zero_min.is_valid());

    let target_below_min = CompactionConfig {
        min_bytes: 128,
        target_bytes: 64,
        max_bytes: 256,
    };
    assert!(!target_below_min.is_valid());

    let max_below_target = CompactionConfig {
        min_bytes: 64,
        target_bytes: 256,
        max_bytes: 128,
    };
    assert!(!max_below_target.is_valid());
}

#[test]
fn subject_bloom_roundtrip_legacy_and_decode_errors() -> TestResult {
    let empty = SubjectBloom::new();
    assert!(empty.is_empty());
    assert!(empty.word_len() >= MIN_BLOOM_WORDS);
    assert_eq!(empty.bit_len(), empty.word_len() * 64);
    assert!(empty.hash_count() >= MIN_BLOOM_HASHES);
    assert!(empty.hash_count() <= MAX_BLOOM_HASHES);

    let sized = SubjectBloom::with_expected_items(256);
    assert!(sized.word_len() >= MIN_BLOOM_WORDS);
    assert!(sized.word_len() <= MAX_BLOOM_WORDS);
    let custom = SubjectBloom::with_expected_items_and_fp_rate(256, DEFAULT_BLOOM_FP_RATE);
    assert_eq!(custom.word_len(), sized.word_len());

    let subjects = ["sub:alpha", "sub:beta", "sub:gamma", "sub:delta"];
    let bloom = SubjectBloom::from_subjects(subjects.into_iter());
    assert!(!bloom.is_empty());
    for subject in subjects {
        assert!(bloom.may_contain(subject));
    }

    let encoded = bloom.encode();
    let decoded = SubjectBloom::decode(&encoded)?;
    assert_eq!(decoded.word_len(), bloom.word_len());
    assert_eq!(decoded.bit_len(), bloom.bit_len());
    assert_eq!(decoded.hash_count(), bloom.hash_count());
    for subject in subjects {
        assert!(decoded.may_contain(subject));
    }

    // Legacy 128-byte raw bitmap decodes cleanly.
    let legacy = vec![0u8; LEGACY_BLOOM_BYTES];
    let decoded_legacy = SubjectBloom::decode(&legacy)?;
    assert!(decoded_legacy.is_empty());

    // Short / invalid magic.
    assert_eq!(
        SubjectBloom::decode(&[0u8; 4]),
        Err(SubjectBloomDecodeError::InvalidFormat { len: 4 })
    );

    // Unsupported version byte at offset 4.
    let mut bad_ver = encoded.clone();
    bad_ver[4] = 99;
    assert_eq!(
        SubjectBloom::decode(&bad_ver),
        Err(SubjectBloomDecodeError::UnsupportedVersion { version: 99 })
    );

    // Invalid hash count at offset 5.
    let mut bad_k = encoded.clone();
    bad_k[5] = 0;
    assert_eq!(
        SubjectBloom::decode(&bad_k),
        Err(SubjectBloomDecodeError::InvalidHashCount {
            hash_count: 0,
            min: MIN_BLOOM_HASHES,
            max: MAX_BLOOM_HASHES,
        })
    );

    // Non-zero reserved flags at offsets 6..8.
    let mut bad_flags = encoded.clone();
    bad_flags[6..8].copy_from_slice(&7u16.to_le_bytes());
    assert_eq!(
        SubjectBloom::decode(&bad_flags),
        Err(SubjectBloomDecodeError::InvalidFlags { flags: 7 })
    );

    // Out-of-bounds word count at offsets 8..12.
    let mut bad_words = encoded.clone();
    bad_words[8..12].copy_from_slice(&1u32.to_le_bytes());
    assert_eq!(
        SubjectBloom::decode(&bad_words),
        Err(SubjectBloomDecodeError::WordCountOutOfBounds {
            word_count: 1,
            min: MIN_BLOOM_WORDS,
            max: MAX_BLOOM_WORDS,
        })
    );

    // Truncated payload produces LengthMismatch.
    let truncated = &encoded[..encoded.len() - 8];
    assert!(matches!(
        SubjectBloom::decode(truncated),
        Err(SubjectBloomDecodeError::LengthMismatch { .. })
    ));
    Ok(())
}

#[test]
fn plan_empty_and_permutation_determinism() {
    let cfg = CompactionConfig {
        min_bytes: 100,
        target_bytes: 200,
        max_bytes: 400,
    };

    let empty_plan = plan(&[], &cfg);
    assert!(empty_plan.segments.is_empty());
    assert!(empty_plan.conflicts.is_empty());
    assert_eq!(empty_plan.duplicates_dropped, 0);
    assert_eq!(empty_plan.total_events(), 0);
    assert_eq!(empty_plan.total_bytes(), 0);
    assert_eq!(empty_plan.oversize_count(), 0);
    assert!(!empty_plan.has_conflicts());

    let ordered = vec![
        make_event("t1", "g1", "p1", "s1", 1, 80, 1),
        make_event("t1", "g1", "p1", "s2", 2, 90, 2),
        make_event("t1", "g1", "p2", "s3", 3, 70, 3),
    ];
    let reversed = vec![ordered[2].clone(), ordered[0].clone(), ordered[1].clone()];

    let p1 = plan(&ordered, &cfg);
    let p2 = plan(&reversed, &cfg);
    assert_eq!(p1.manifest_digest(), p2.manifest_digest());
    assert_eq!(p1.total_events(), 3);
    assert_eq!(p1.total_bytes(), 240);
    assert_eq!(p1.segments.len(), p2.segments.len());
}

#[test]
fn plan_deduplication_and_conflict_detection() {
    let cfg = CompactionConfig {
        min_bytes: 100,
        target_bytes: 200,
        max_bytes: 400,
    };

    // Exact duplicate (same key + same hash) drops cleanly without conflict.
    let dup_events = vec![
        make_event("t1", "g1", "p1", "s1", 1, 50, 0xaa),
        make_event("t1", "g1", "p1", "s1", 1, 50, 0xaa),
    ];
    let dup_plan = plan(&dup_events, &cfg);
    assert_eq!(dup_plan.duplicates_dropped, 1);
    assert!(!dup_plan.has_conflicts());
    assert_eq!(dup_plan.total_events(), 1);

    // Same key with distinct hashes records a conflict.
    let conflict_events = vec![
        make_event("t1", "g1", "p1", "s1", 1, 50, 0xaa),
        make_event("t1", "g1", "p1", "s1", 1, 50, 0xbb),
    ];
    let conflict_plan = plan(&conflict_events, &cfg);
    assert!(conflict_plan.has_conflicts());
    assert_eq!(conflict_plan.conflicts.len(), 1);
    assert_eq!(conflict_plan.conflicts[0].hashes.len(), 2);
}

#[test]
fn plan_partitions_by_tenant_and_isolates_oversize_events() {
    let cfg = CompactionConfig {
        min_bytes: 100,
        target_bytes: 200,
        max_bytes: 300,
    };

    let events = vec![
        make_event("t1", "g1", "p1", "sub-a", 1, 120, 1),
        make_event("t1", "g1", "p1", "sub-b", 2, 120, 2),
        make_event("t1", "g1", "p1", "sub-huge", 3, 500, 3),
        make_event("t2", "g1", "p1", "sub-c", 1, 110, 4),
    ];

    let out = plan(&events, &cfg);
    assert!(!out.has_conflicts());
    assert_eq!(out.total_events(), 4);
    assert_eq!(out.total_bytes(), 850);
    assert_eq!(out.oversize_count(), 1);

    let mut saw_t1 = false;
    let mut saw_t2 = false;
    let mut saw_oversize = false;
    for (idx, seg) in out.segments.iter().enumerate() {
        assert_eq!(seg.index, idx);
        if seg.tenant == "t1" {
            saw_t1 = true;
            if seg.oversize {
                saw_oversize = true;
                assert_eq!(seg.event_count, 1);
                assert_eq!(seg.total_bytes, 500);
                assert!(seg.subjects.may_contain("sub-huge"));
            }
        } else if seg.tenant == "t2" {
            saw_t2 = true;
            assert!(!seg.oversize);
            assert!(seg.subjects.may_contain("sub-c"));
        }
    }
    assert!(saw_t1);
    assert!(saw_t2);
    assert!(saw_oversize);
}
