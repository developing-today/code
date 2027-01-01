//! Integration tests for [`id_store::cold_compactor`] deterministic segment
//! planning, conflict isolation, manifest digests, and dynamic/legacy
//! [`SubjectBloom`] encoding (Refs #21512, #18490).

use std::error::Error;

use id_store::cold_compactor::{
    ColdEvent, CompactionConfig, DEFAULT_BLOOM_FP_RATE, LEGACY_BLOOM_BYTES, MAX_BLOOM_HASHES,
    MAX_BLOOM_WORDS, MAX_SEGMENT_BYTES, MIN_BLOOM_HASHES, MIN_BLOOM_WORDS, MIN_SEGMENT_BYTES,
    SubjectBloom, SubjectBloomDecodeError, plan,
};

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
        tenant: String::from(tenant),
        graph: String::from(graph),
        predicate: String::from(predicate),
        subject: String::from(subject),
        seq,
        encoded_bytes,
        hash: [hash_seed; 32],
    }
}

#[test]
fn compaction_config_defaults_and_validation_bounds() {
    let default_cfg = CompactionConfig::default();
    assert!(default_cfg.is_valid());
    assert_eq!(default_cfg.min_bytes, MIN_SEGMENT_BYTES);
    assert_eq!(default_cfg.max_bytes, MAX_SEGMENT_BYTES);
    assert!(default_cfg.target_bytes >= default_cfg.min_bytes);
    assert!(default_cfg.target_bytes <= default_cfg.max_bytes);
    assert!((DEFAULT_BLOOM_FP_RATE - 0.01).abs() < f64::EPSILON);

    let zero_min = CompactionConfig {
        min_bytes: 0,
        target_bytes: 1024,
        max_bytes: 2048,
    };
    assert!(!zero_min.is_valid());

    let inverted_target = CompactionConfig {
        min_bytes: 2048,
        target_bytes: 1024,
        max_bytes: 4096,
    };
    assert!(!inverted_target.is_valid());

    let inverted_max = CompactionConfig {
        min_bytes: 1024,
        target_bytes: 4096,
        max_bytes: 2048,
    };
    assert!(!inverted_max.is_valid());
}

#[test]
fn plan_empty_input_and_permutation_invariant_manifest_digest() {
    let cfg = CompactionConfig {
        min_bytes: 64,
        target_bytes: 128,
        max_bytes: 256,
    };

    let empty_a = plan(&[], &cfg);
    let empty_b = plan(&[], &cfg);
    assert!(empty_a.segments.is_empty());
    assert!(!empty_a.has_conflicts());
    assert_eq!(empty_a.duplicates_dropped, 0);
    assert_eq!(empty_a.total_events(), 0);
    assert_eq!(empty_a.total_bytes(), 0);
    assert_eq!(empty_a.oversize_count(), 0);
    assert_eq!(empty_a.manifest_digest(), empty_b.manifest_digest());

    let ordered = vec![
        make_event("t1", "g1", "edge", "s1", 1, 50, 1),
        make_event("t1", "g1", "edge", "s2", 1, 50, 2),
        make_event("t1", "g1", "edge", "s3", 1, 50, 3),
        make_event("t2", "g1", "edge", "s1", 1, 50, 4),
    ];
    let mut reversed = ordered.clone();
    reversed.reverse();

    let plan_ordered = plan(&ordered, &cfg);
    let plan_reversed = plan(&reversed, &cfg);
    assert_eq!(plan_ordered, plan_reversed);
    assert_eq!(
        plan_ordered.manifest_digest(),
        plan_reversed.manifest_digest()
    );
    assert_ne!(plan_ordered.manifest_digest(), empty_a.manifest_digest());
}

#[test]
fn plan_seals_at_tenant_graph_boundaries_and_target_bytes() {
    let cfg = CompactionConfig {
        min_bytes: 50,
        target_bytes: 100,
        max_bytes: 200,
    };

    let events = vec![
        make_event("t1", "g1", "p", "sub-a", 1, 60, 10),
        make_event("t1", "g1", "p", "sub-b", 2, 60, 11),
        make_event("t1", "g1", "p", "sub-c", 3, 40, 12),
        make_event("t1", "g2", "p", "sub-d", 1, 30, 13),
        make_event("t2", "g1", "p", "sub-e", 1, 30, 14),
    ];

    let result = plan(&events, &cfg);
    assert_eq!(result.segments.len(), 4);
    assert_eq!(result.total_events(), 5);
    assert_eq!(result.total_bytes(), 220);
    assert_eq!(result.oversize_count(), 0);
    assert!(!result.has_conflicts());

    for (expected_idx, seg) in result.segments.iter().enumerate() {
        assert_eq!(seg.index, expected_idx);
        assert!(!seg.oversize);
    }

    // First segment seals at 120 bytes (sub-a + sub-b).
    assert_eq!(result.segments[0].tenant, "t1");
    assert_eq!(result.segments[0].graph, "g1");
    assert_eq!(result.segments[0].event_count, 2);
    assert_eq!(result.segments[0].total_bytes, 120);
    assert_eq!(
        result.segments[0].first_key,
        (String::from("p"), String::from("sub-a"), 1)
    );
    assert_eq!(
        result.segments[0].last_key,
        (String::from("p"), String::from("sub-b"), 2)
    );
    assert!(result.segments[0].subjects.may_contain("sub-a"));
    assert!(result.segments[0].subjects.may_contain("sub-b"));

    // Remaining t1/g1 event seals before t1/g2, then t2/g1.
    assert_eq!(result.segments[1].tenant, "t1");
    assert_eq!(result.segments[1].graph, "g1");
    assert_eq!(result.segments[1].event_count, 1);
    assert_eq!(result.segments[2].tenant, "t1");
    assert_eq!(result.segments[2].graph, "g2");
    assert_eq!(result.segments[3].tenant, "t2");
    assert_eq!(result.segments[3].graph, "g1");
}

#[test]
fn plan_flags_single_oversize_event_without_splitting() {
    let cfg = CompactionConfig {
        min_bytes: 50,
        target_bytes: 100,
        max_bytes: 200,
    };

    let events = vec![
        make_event("t1", "g1", "p", "a-small", 1, 40, 21),
        make_event("t1", "g1", "p", "b-huge", 1, 500, 22),
        make_event("t1", "g1", "p", "c-small", 1, 40, 23),
    ];

    let result = plan(&events, &cfg);
    assert_eq!(result.segments.len(), 3);
    assert_eq!(result.oversize_count(), 1);
    assert_eq!(result.total_events(), 3);
    assert_eq!(result.total_bytes(), 580);

    assert!(!result.segments[0].oversize);
    assert!(result.segments[1].oversize);
    assert_eq!(result.segments[1].event_count, 1);
    assert_eq!(result.segments[1].total_bytes, 500);
    assert!(result.segments[1].subjects.may_contain("b-huge"));
    assert!(!result.segments[2].oversize);
}

#[test]
fn plan_drops_exact_duplicates_and_isolates_hash_conflicts() {
    let cfg = CompactionConfig {
        min_bytes: 50,
        target_bytes: 100,
        max_bytes: 200,
    };

    let events = vec![
        // Three byte-identical copies -> 1 planned, 2 duplicates dropped.
        make_event("t1", "g1", "p", "dup-sub", 1, 30, 7),
        make_event("t1", "g1", "p", "dup-sub", 1, 30, 7),
        make_event("t1", "g1", "p", "dup-sub", 1, 30, 7),
        // Same sort key, competing hashes -> isolated as conflict, neither planned.
        make_event("t1", "g1", "p", "fork-sub", 2, 40, 99),
        make_event("t1", "g1", "p", "fork-sub", 2, 40, 42),
    ];

    let result = plan(&events, &cfg);
    assert_eq!(result.duplicates_dropped, 2);
    assert!(result.has_conflicts());
    assert_eq!(result.conflicts.len(), 1);
    assert_eq!(
        result.conflicts[0].key,
        (
            String::from("t1"),
            String::from("g1"),
            String::from("p"),
            String::from("fork-sub"),
            2,
        )
    );
    assert_eq!(result.conflicts[0].hashes, vec![[42u8; 32], [99u8; 32]]);

    assert_eq!(result.segments.len(), 1);
    assert_eq!(result.total_events(), 1);
    assert!(result.segments[0].subjects.may_contain("dup-sub"));
}

#[test]
fn subject_bloom_dynamic_sizing_roundtrip_and_zero_false_negatives() -> Result<(), Box<dyn Error>> {
    let subjects: Vec<String> = (0..500).map(|i| format!("subject-{i:04}")).collect();
    let bloom = SubjectBloom::from_subjects(subjects.iter().map(String::as_str));

    assert!(!bloom.is_empty());
    assert!((MIN_BLOOM_WORDS..=MAX_BLOOM_WORDS).contains(&bloom.word_len()));
    assert!((MIN_BLOOM_HASHES..=MAX_BLOOM_HASHES).contains(&bloom.hash_count()));
    assert_eq!(bloom.bit_len(), bloom.word_len() * 64);

    let encoded = bloom.encode();
    let decoded = SubjectBloom::decode(&encoded)?;
    assert_eq!(decoded, bloom);

    for subject in &subjects {
        assert!(decoded.may_contain(subject));
    }

    let sized = SubjectBloom::with_expected_items_and_fp_rate(1_000, DEFAULT_BLOOM_FP_RATE);
    assert!(sized.is_empty());
    assert!(sized.word_len() >= MIN_BLOOM_WORDS);
    assert!(sized.word_len() <= MAX_BLOOM_WORDS);
    Ok(())
}

#[test]
fn subject_bloom_decode_legacy_v1_and_rejects_malformed_headers() -> Result<(), Box<dyn Error>> {
    // Legacy v1: raw 128-byte [u64; 16] array decodes cleanly.
    let legacy_empty = vec![0u8; LEGACY_BLOOM_BYTES];
    let decoded_legacy = SubjectBloom::decode(&legacy_empty)?;
    assert!(decoded_legacy.is_empty());
    assert_eq!(decoded_legacy.word_len(), MIN_BLOOM_WORDS);
    assert_eq!(decoded_legacy.bit_len(), MIN_BLOOM_WORDS * 64);

    // InvalidFormat: too short / wrong magic.
    assert_eq!(
        SubjectBloom::decode(b"BAD!"),
        Err(SubjectBloomDecodeError::InvalidFormat { len: 4 })
    );

    // UnsupportedVersion: magic SBF2 with version 99.
    let mut bad_ver = vec![0u8; 12 + MIN_BLOOM_WORDS * 8];
    bad_ver[0..4].copy_from_slice(b"SBF2");
    bad_ver[4] = 99;
    bad_ver[5] = 7;
    bad_ver[8..12].copy_from_slice(&(MIN_BLOOM_WORDS as u32).to_le_bytes());
    assert_eq!(
        SubjectBloom::decode(&bad_ver),
        Err(SubjectBloomDecodeError::UnsupportedVersion { version: 99 })
    );

    // InvalidHashCount: hash_count == 0.
    let mut bad_hash = bad_ver.clone();
    bad_hash[4] = 2;
    bad_hash[5] = 0;
    assert_eq!(
        SubjectBloom::decode(&bad_hash),
        Err(SubjectBloomDecodeError::InvalidHashCount {
            hash_count: 0,
            min: MIN_BLOOM_HASHES,
            max: MAX_BLOOM_HASHES,
        })
    );

    // InvalidFlags: non-zero reserved flags.
    let mut bad_flags = bad_ver.clone();
    bad_flags[4] = 2;
    bad_flags[6] = 1;
    assert_eq!(
        SubjectBloom::decode(&bad_flags),
        Err(SubjectBloomDecodeError::InvalidFlags { flags: 1 })
    );

    // WordCountOutOfBounds: word_count == 1 (< MIN_BLOOM_WORDS).
    let mut bad_words = bad_ver.clone();
    bad_words[4] = 2;
    bad_words[8..12].copy_from_slice(&1u32.to_le_bytes());
    assert_eq!(
        SubjectBloom::decode(&bad_words),
        Err(SubjectBloomDecodeError::WordCountOutOfBounds {
            word_count: 1,
            min: MIN_BLOOM_WORDS,
            max: MAX_BLOOM_WORDS,
        })
    );

    // LengthMismatch: valid header claiming MIN_BLOOM_WORDS but truncated payload.
    let mut bad_len = vec![0u8; 12 + 8];
    bad_len[0..4].copy_from_slice(b"SBF2");
    bad_len[4] = 2;
    bad_len[5] = 7;
    bad_len[8..12].copy_from_slice(&(MIN_BLOOM_WORDS as u32).to_le_bytes());
    assert_eq!(
        SubjectBloom::decode(&bad_len),
        Err(SubjectBloomDecodeError::LengthMismatch {
            expected: 12 + MIN_BLOOM_WORDS * 8,
            actual: 20,
        })
    );
    Ok(())
}
