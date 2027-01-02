//! Property-based audit suite for `id_store::cold_compactor` (Pass 5 Batch 13, 2026-12-31T14:50:50Z).
//!
//! Covers:
//! - `SubjectBloom` sizing bounds, zero false negatives, and v2 encode/decode round-trip.
//! - Legacy 128-byte Bloom round-trip and malformed v2 header rejection without panics.
//! - `plan()` permutation invariance, duplicate-event accounting, and manifest digest determinism.
//! - Segment boundary, size cap, single-event oversize, and Bloom coverage invariants.
//! - Sort-key conflict refusal and invalid `CompactionConfig` empty-plan safety.

use std::collections::{BTreeMap, BTreeSet};

use id_store::cold_compactor::{
    ColdEvent, CompactionConfig, DEFAULT_BLOOM_FP_RATE, LEGACY_BLOOM_BYTES, MAX_BLOOM_HASHES,
    MAX_BLOOM_WORDS, MIN_BLOOM_HASHES, MIN_BLOOM_WORDS, SubjectBloom, SubjectBloomDecodeError,
    plan,
};
use proptest::prelude::*;

fn arb_subject() -> impl Strategy<Value = String> {
    prop_oneof![
        "[a-zA-Z0-9:._/-]{0,24}",
        Just(String::new()),
        Just("subject/αβγ/🚀".to_owned()),
    ]
}

fn arb_valid_config() -> impl Strategy<Value = CompactionConfig> {
    (1u64..=256u64, 0u64..=256u64, 0u64..=512u64).prop_map(|(min_b, d_target, d_max)| {
        let target_b = min_b.saturating_add(d_target);
        let max_b = target_b.saturating_add(d_max);
        CompactionConfig {
            min_bytes: min_b,
            target_bytes: target_b,
            max_bytes: max_b,
        }
    })
}

fn arb_event() -> impl Strategy<Value = ColdEvent> {
    (
        prop_oneof![Just("t0".to_owned()), Just("t1".to_owned())],
        prop_oneof![Just("g0".to_owned()), Just("g1".to_owned())],
        prop_oneof![Just("p0".to_owned()), Just("p1".to_owned())],
        prop_oneof![
            Just("s0".to_owned()),
            Just("s1".to_owned()),
            Just("s2".to_owned()),
            Just("s3".to_owned()),
        ],
        0u64..=12u64,
        0u64..=1200u64,
        any::<u8>(),
    )
        .prop_map(
            |(tenant, graph, predicate, subject, seq, encoded_bytes, tag)| {
                let mut hash = [0u8; 32];
                hash[0] = tag;
                hash[1] = (seq & 0xff) as u8;
                ColdEvent {
                    tenant,
                    graph,
                    predicate,
                    subject,
                    seq,
                    encoded_bytes,
                    hash,
                }
            },
        )
}

proptest! {
    #[test]
    fn subject_bloom_zero_false_negatives_and_v2_roundtrip(
        subjects in prop::collection::vec(arb_subject(), 0..40),
        fp_rate in prop_oneof![
            Just(DEFAULT_BLOOM_FP_RATE),
            Just(0.001f64),
            Just(0.25f64),
            Just(0.0f64),
            Just(1.0f64),
            Just(-0.5f64),
            Just(f64::NAN),
            Just(f64::INFINITY),
        ],
    ) {
        let mut bloom = SubjectBloom::with_expected_items_and_fp_rate(subjects.len(), fp_rate);
        prop_assert!(bloom.word_len() >= MIN_BLOOM_WORDS);
        prop_assert!(bloom.word_len() <= MAX_BLOOM_WORDS);
        prop_assert_eq!(bloom.bit_len(), bloom.word_len() * 64);
        prop_assert!(bloom.hash_count() >= MIN_BLOOM_HASHES);
        prop_assert!(bloom.hash_count() <= MAX_BLOOM_HASHES);
        prop_assert!(bloom.is_empty());

        for subject in &subjects {
            bloom.insert(subject);
        }

        if subjects.is_empty() {
            prop_assert!(bloom.is_empty());
        } else {
            prop_assert!(!bloom.is_empty());
            for subject in &subjects {
                prop_assert!(bloom.may_contain(subject));
            }
        }

        let encoded = bloom.encode();
        let decoded = SubjectBloom::decode(&encoded)
            .map_err(|err| TestCaseError::fail(format!("v2 decode failed: {err}")))?;
        prop_assert_eq!(decoded.word_len(), bloom.word_len());
        prop_assert_eq!(decoded.hash_count(), bloom.hash_count());
        prop_assert_eq!(decoded.encode(), encoded);
        for subject in &subjects {
            prop_assert!(decoded.may_contain(subject));
        }

        let from_iter = SubjectBloom::from_subjects(subjects.iter().map(String::as_str));
        for subject in &subjects {
            prop_assert!(from_iter.may_contain(subject));
        }
    }

    #[test]
    fn subject_bloom_legacy_roundtrip_and_v2_header_rejection(
        legacy_bytes in prop::collection::vec(any::<u8>(), LEGACY_BLOOM_BYTES..=LEGACY_BLOOM_BYTES),
        subjects in prop::collection::vec(arb_subject(), 1..8),
        bad_version in (0u8..=255u8).prop_filter("non-v2", |v| *v != 2),
        bad_flags in 1u16..=u16::MAX,
    ) {
        let legacy = SubjectBloom::decode(&legacy_bytes)
            .map_err(|err| TestCaseError::fail(format!("legacy decode failed: {err}")))?;
        prop_assert_eq!(legacy.encode(), legacy_bytes);

        let bloom = SubjectBloom::from_subjects(subjects.iter().map(String::as_str));
        let valid = bloom.encode();

        // Bad magic
        let mut wrong_magic = valid.clone();
        wrong_magic[0] ^= 0xff;
        prop_assert!(matches!(
            SubjectBloom::decode(&wrong_magic),
            Err(SubjectBloomDecodeError::InvalidFormat { .. })
        ), "assertion failed");

        // Bad version
        let mut wrong_version = valid.clone();
        wrong_version[4] = bad_version;
        prop_assert_eq!(
            SubjectBloom::decode(&wrong_version),
            Err(SubjectBloomDecodeError::UnsupportedVersion { version: bad_version })
        );

        // Bad hash count (0 and MAX + 1)
        let mut zero_hash = valid.clone();
        zero_hash[5] = 0;
        prop_assert!(matches!(
            SubjectBloom::decode(&zero_hash),
            Err(SubjectBloomDecodeError::InvalidHashCount { hash_count: 0, .. })
        ), "assertion failed");
        let mut high_hash = valid.clone();
        high_hash[5] = MAX_BLOOM_HASHES.saturating_add(1);
        prop_assert!(matches!(
            SubjectBloom::decode(&high_hash),
            Err(SubjectBloomDecodeError::InvalidHashCount { .. })
        ), "assertion failed");

        // Non-zero flags
        let mut wrong_flags = valid.clone();
        let flag_bytes = bad_flags.to_le_bytes();
        wrong_flags[6] = flag_bytes[0];
        wrong_flags[7] = flag_bytes[1];
        prop_assert_eq!(
            SubjectBloom::decode(&wrong_flags),
            Err(SubjectBloomDecodeError::InvalidFlags { flags: bad_flags })
        );

        // Word count out of bounds
        let mut too_few_words = valid.clone();
        let low_words = u32::try_from(MIN_BLOOM_WORDS - 1).unwrap_or(0).to_le_bytes();
        too_few_words[8..12].copy_from_slice(&low_words);
        prop_assert!(matches!(
            SubjectBloom::decode(&too_few_words),
            Err(SubjectBloomDecodeError::WordCountOutOfBounds { .. })
        ), "assertion failed");

        // Truncated payload
        let truncated = &valid[..valid.len() - 1];
        if truncated.len() != LEGACY_BLOOM_BYTES {
            prop_assert!(matches!(
                SubjectBloom::decode(truncated),
                Err(SubjectBloomDecodeError::LengthMismatch { .. })
            ), "assertion failed");
        }
    }

    #[test]
    fn plan_is_permutation_invariant_and_respects_boundaries(
        events in prop::collection::vec(arb_event(), 0..32),
        config in arb_valid_config(),
        shift in 0usize..64usize,
    ) {
        let mut permuted = events.clone();
        if !permuted.is_empty() {
            let rot = shift % permuted.len();
            permuted.rotate_left(rot);
            permuted.reverse();
        }

        let plan_a = plan(&events, &config);
        let plan_b = plan(&permuted, &config);

        prop_assert_eq!(plan_a.manifest_digest(), plan_b.manifest_digest());
        prop_assert_eq!(&plan_a, &plan_b);

        // Verify segment invariants
        let mut oversize_seen = 0usize;
        for (idx, seg) in plan_a.segments.iter().enumerate() {
            prop_assert_eq!(seg.index, idx);
            prop_assert!(seg.event_count >= 1);
            prop_assert!(seg.first_key <= seg.last_key);
            if seg.oversize {
                oversize_seen += 1;
                prop_assert_eq!(seg.event_count, 1);
                prop_assert!(seg.total_bytes > config.max_bytes);
            } else {
                prop_assert!(seg.total_bytes <= config.max_bytes);
            }
        }
        prop_assert_eq!(plan_a.oversize_count(), oversize_seen);
        prop_assert_eq!(plan_a.has_conflicts(), !plan_a.conflicts.is_empty());

        // Check conflict and dedup accounting against a reference map
        let mut by_key: BTreeMap<(String, String, String, String, u64), Vec<[u8; 32]>> =
            BTreeMap::new();
        for ev in &events {
            by_key
                .entry((
                    ev.tenant.clone(),
                    ev.graph.clone(),
                    ev.predicate.clone(),
                    ev.subject.clone(),
                    ev.seq,
                ))
                .or_default()
                .push(ev.hash);
        }

        let mut expected_clean = 0u64;
        let mut expected_dups = 0u64;
        let mut expected_conflicts = 0usize;
        let mut clean_subjects_by_tg: BTreeMap<(String, String), BTreeSet<String>> =
            BTreeMap::new();

        for (key, hashes) in &by_key {
            let unique: BTreeSet<[u8; 32]> = hashes.iter().copied().collect();
            if unique.len() > 1 {
                expected_conflicts += 1;
            } else {
                expected_clean += 1;
                expected_dups += u64::try_from(hashes.len().saturating_sub(1)).unwrap_or(0);
                clean_subjects_by_tg
                    .entry((key.0.clone(), key.1.clone()))
                    .or_default()
                    .insert(key.3.clone());
            }
        }

        prop_assert_eq!(plan_a.total_events(), expected_clean);
        prop_assert_eq!(plan_a.duplicates_dropped, expected_dups);
        prop_assert_eq!(plan_a.conflicts.len(), expected_conflicts);

        // Every conflict's hashes are strictly sorted and deduplicated
        for conflict in &plan_a.conflicts {
            prop_assert!(conflict.hashes.len() >= 2);
            prop_assert!(conflict.hashes.windows(2).all(|pair| pair[0] < pair[1]));
        }

        // Every clean subject appears in at least one segment bloom for its (tenant, graph)
        for ((tenant, graph), subjects) in &clean_subjects_by_tg {
            for subject in subjects {
                let hit = plan_a
                    .segments
                    .iter()
                    .any(|seg| seg.tenant == *tenant && seg.graph == *graph && seg.subjects.may_contain(subject));
                prop_assert!(hit, "subject {subject} missing from segment blooms");
            }
        }
    }

    #[test]
    fn invalid_config_always_yields_empty_plan(
        events in prop::collection::vec(arb_event(), 1..12),
        mode in 0u8..3u8,
        a in 1u64..1000u64,
        b in 1u64..1000u64,
    ) {
        let config = match mode {
            0 => CompactionConfig {
                min_bytes: 0,
                target_bytes: a,
                max_bytes: a.saturating_add(b),
            },
            1 => CompactionConfig {
                min_bytes: a.saturating_add(1),
                target_bytes: a,
                max_bytes: a.saturating_add(b).saturating_add(2),
            },
            _ => CompactionConfig {
                min_bytes: a,
                target_bytes: a.saturating_add(b).saturating_add(1),
                max_bytes: a.saturating_add(b),
            },
        };
        prop_assert!(!config.is_valid());
        let outcome = plan(&events, &config);
        prop_assert!(outcome.segments.is_empty());
        prop_assert!(outcome.conflicts.is_empty());
        prop_assert_eq!(outcome.duplicates_dropped, 0);
        prop_assert_eq!(outcome.total_events(), 0);
        prop_assert_eq!(outcome.total_bytes(), 0);
    }
}

#[test]
fn plan_tiebreaks_same_key_and_hash_deterministically_across_permutations() {
    let mut hash = [0u8; 32];
    hash[0] = 95;
    hash[1] = 9;

    let small = ColdEvent {
        tenant: "t0".to_owned(),
        graph: "g0".to_owned(),
        predicate: "p1".to_owned(),
        subject: "s1".to_owned(),
        seq: 9,
        encoded_bytes: 0,
        hash,
    };
    let large = ColdEvent {
        encoded_bytes: 1,
        ..small.clone()
    };
    let config = CompactionConfig {
        min_bytes: 1,
        target_bytes: 1,
        max_bytes: 1,
    };

    let forward = plan(&[small.clone(), large.clone()], &config);
    let reversed = plan(&[large, small], &config);

    assert_eq!(forward.manifest_digest(), reversed.manifest_digest());
    assert_eq!(forward, reversed);
    assert_eq!(forward.duplicates_dropped, 1);
    assert_eq!(forward.total_events(), 1);
    assert_eq!(forward.total_bytes(), 0);
}
