//! Property-based audit tests for `id_store::cold_compactor` (#21512).
//!
//! Producer batch `id-store-audit-cold-compactor-20261231-234810-v1`.
//! Verifies compaction configuration validation, shuffle determinism,
//! conflict/duplicate accounting, segment sort-order and boundary/size
//! discipline, zero-byte and saturating-byte edge cases, and `SubjectBloom`
//! sizing, v2/legacy wire round-trips, and malformed header rejection.

use std::collections::{BTreeMap, BTreeSet};

use id_store::cold_compactor::{
    ColdEvent, CompactionConfig, DEFAULT_BLOOM_FP_RATE, LEGACY_BLOOM_BYTES, MAX_BLOOM_HASHES,
    MAX_BLOOM_WORDS, MIN_BLOOM_HASHES, MIN_BLOOM_WORDS, SubjectBloom, SubjectBloomDecodeError,
    plan,
};
use proptest::prelude::*;
use proptest::test_runner::TestCaseError;

/// Canonical sort key matching `ColdEvent`'s planner ordering.
type SortKey = (String, String, String, String, u64);

fn event_sort_key(ev: &ColdEvent) -> SortKey {
    (
        ev.tenant.clone(),
        ev.graph.clone(),
        ev.predicate.clone(),
        ev.subject.clone(),
        ev.seq,
    )
}

fn arb_small_token() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(String::from("a")),
        Just(String::from("b")),
        Just(String::from("c")),
        Just(String::from("d")),
    ]
}

fn arb_valid_config() -> impl Strategy<Value = CompactionConfig> {
    (1u64..=512, 0u64..=512, 0u64..=512).prop_map(|(min_bytes, d_target, d_max)| {
        let target_bytes = min_bytes.saturating_add(d_target);
        let max_bytes = target_bytes.saturating_add(d_max);
        CompactionConfig {
            min_bytes,
            target_bytes,
            max_bytes,
        }
    })
}

fn arb_cold_event() -> impl Strategy<Value = ColdEvent> {
    (
        arb_small_token(),
        arb_small_token(),
        arb_small_token(),
        arb_small_token(),
        0u64..=6,
        0u64..=1_500,
        any::<u8>(),
    )
        .prop_map(
            |(tenant, graph, predicate, subject, seq, encoded_bytes, tag)| {
                let mut hash = [0u8; 32];
                hash[0] = tag % 4;
                hash[1] = u8::try_from(seq % 251).unwrap_or(0);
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

/// Normalize `encoded_bytes` for events that share both `SortKey` and `hash`,
/// modeling the planner precondition that byte-identical duplicates report the
/// same encoded size.
fn normalize_duplicate_sizes(events: &mut [ColdEvent]) {
    let mut canonical: BTreeMap<(SortKey, [u8; 32]), u64> = BTreeMap::new();
    for ev in events.iter_mut() {
        let key = (event_sort_key(ev), ev.hash);
        if let Some(&size) = canonical.get(&key) {
            ev.encoded_bytes = size;
        } else {
            canonical.insert(key, ev.encoded_bytes);
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn prop_compaction_config_validity_matches_spec(
        min_bytes in prop_oneof![Just(0u64), 1u64..=1_000, Just(u64::MAX)],
        target_bytes in prop_oneof![Just(0u64), 1u64..=1_000, Just(u64::MAX)],
        max_bytes in prop_oneof![Just(0u64), 1u64..=1_000, Just(u64::MAX)],
        events in prop::collection::vec(arb_cold_event(), 0..24),
    ) {
        let config = CompactionConfig {
            min_bytes,
            target_bytes,
            max_bytes,
        };
        let expected_valid = min_bytes > 0 && min_bytes <= target_bytes && target_bytes <= max_bytes;
        prop_assert_eq!(config.is_valid(), expected_valid);

        if !expected_valid {
            let outcome = plan(&events, &config);
            prop_assert!(outcome.segments.is_empty());
            prop_assert!(outcome.conflicts.is_empty());
            prop_assert_eq!(outcome.duplicates_dropped, 0);
            prop_assert_eq!(outcome.total_events(), 0);
            prop_assert_eq!(outcome.total_bytes(), 0);
            prop_assert_eq!(outcome.oversize_count(), 0);
            prop_assert!(!outcome.has_conflicts());

            let empty_digest = plan(&[], &CompactionConfig::default()).manifest_digest();
            prop_assert_eq!(outcome.manifest_digest(), empty_digest);
        }
    }

    #[test]
    fn prop_plan_shuffle_invariance_and_accounting(
        raw_events in prop::collection::vec(arb_cold_event(), 0..48),
        config in arb_valid_config(),
        rotate_by in 0usize..=64,
    ) {
        let mut events = raw_events;
        normalize_duplicate_sizes(&mut events);

        let forward = plan(&events, &config);

        let mut reversed = events.clone();
        reversed.reverse();
        let rev_plan = plan(&reversed, &config);
        prop_assert_eq!(&forward, &rev_plan);
        prop_assert_eq!(forward.manifest_digest(), rev_plan.manifest_digest());

        if !events.is_empty() {
            let mut rotated = events.clone();
            let shift = rotate_by % rotated.len();
            rotated.rotate_left(shift);
            let rot_plan = plan(&rotated, &config);
            prop_assert_eq!(&forward, &rot_plan);
            prop_assert_eq!(forward.manifest_digest(), rot_plan.manifest_digest());
        }

        // Exact accounting against a BTreeMap reference model.
        let mut by_key: BTreeMap<SortKey, Vec<[u8; 32]>> = BTreeMap::new();
        for ev in &events {
            by_key.entry(event_sort_key(ev)).or_default().push(ev.hash);
        }

        let mut expected_clean = 0u64;
        let mut expected_dups = 0u64;
        let mut expected_conflicts: Vec<(SortKey, Vec<[u8; 32]>)> = Vec::new();
        for (key, hashes) in by_key {
            let unique: BTreeSet<[u8; 32]> = hashes.iter().copied().collect();
            if unique.len() > 1 {
                expected_conflicts.push((key, unique.into_iter().collect()));
            } else {
                expected_clean = expected_clean.saturating_add(1);
                let extra = u64::try_from(hashes.len().saturating_sub(1)).unwrap_or(u64::MAX);
                expected_dups = expected_dups.saturating_add(extra);
            }
        }

        prop_assert_eq!(forward.total_events(), expected_clean);
        prop_assert_eq!(forward.duplicates_dropped, expected_dups);
        prop_assert_eq!(forward.has_conflicts(), !expected_conflicts.is_empty());
        prop_assert_eq!(forward.conflicts.len(), expected_conflicts.len());

        for (actual, (exp_key, exp_hashes)) in
            forward.conflicts.iter().zip(expected_conflicts.iter())
        {
            prop_assert_eq!(&actual.key, exp_key);
            prop_assert_eq!(&actual.hashes, exp_hashes);
            prop_assert!(actual.hashes.len() >= 2);
        }
    }

    #[test]
    fn prop_segment_ordering_boundaries_and_sizing_invariants(
        raw_events in prop::collection::vec(arb_cold_event(), 0..64),
        config in arb_valid_config(),
    ) {
        let mut events = raw_events;
        normalize_duplicate_sizes(&mut events);
        let outcome = plan(&events, &config);

        let mut sum_events = 0u64;
        let mut sum_bytes = 0u64;
        let mut oversize_seen = 0usize;

        for (expected_idx, seg) in outcome.segments.iter().enumerate() {
            prop_assert_eq!(seg.index, expected_idx);
            prop_assert!(seg.event_count >= 1);
            prop_assert!(seg.first_key <= seg.last_key);
            prop_assert!(!seg.subjects.is_empty());

            if seg.oversize {
                oversize_seen = oversize_seen.saturating_add(1);
                prop_assert_eq!(seg.event_count, 1);
                prop_assert!(seg.total_bytes > config.max_bytes);
            } else {
                prop_assert!(seg.total_bytes <= config.max_bytes);
            }

            sum_events = sum_events.saturating_add(seg.event_count);
            sum_bytes = sum_bytes.saturating_add(seg.total_bytes);
        }

        prop_assert_eq!(outcome.total_events(), sum_events);
        prop_assert_eq!(outcome.total_bytes(), sum_bytes);
        prop_assert_eq!(outcome.oversize_count(), oversize_seen);

        // Strict non-overlapping global sort order across consecutive segments.
        for pair in outcome.segments.windows(2) {
            let left = &pair[0];
            let right = &pair[1];
            let left_end = (&left.tenant, &left.graph, &left.last_key);
            let right_start = (&right.tenant, &right.graph, &right.first_key);
            prop_assert!(left_end < right_start);
        }

        // Every clean event's subject must be present in the covering segment's Bloom filter.
        let conflicted_keys: BTreeSet<SortKey> = outcome
            .conflicts
            .iter()
            .map(|c| c.key.clone())
            .collect();
        for ev in &events {
            let full_key = event_sort_key(ev);
            if conflicted_keys.contains(&full_key) {
                continue;
            }
            let local_key = (ev.predicate.clone(), ev.subject.clone(), ev.seq);
            let covering: Vec<_> = outcome
                .segments
                .iter()
                .filter(|seg| {
                    seg.tenant == ev.tenant
                        && seg.graph == ev.graph
                        && seg.first_key <= local_key
                        && local_key <= seg.last_key
                })
                .collect();
            prop_assert_eq!(covering.len(), 1);
            prop_assert!(covering[0].subjects.may_contain(&ev.subject));
        }
    }

    #[test]
    fn prop_zero_byte_and_extreme_byte_events_never_panic(
        sizes in prop::collection::vec(
            prop_oneof![
                Just(0u64),
                Just(1u64),
                Just(64u64),
                Just(u64::MAX / 2),
                Just(u64::MAX - 1),
                Just(u64::MAX),
            ],
            1..20,
        ),
        max_bytes in prop_oneof![Just(1u64), Just(100u64), Just(u64::MAX / 2), Just(u64::MAX)],
    ) {
        let config = CompactionConfig {
            min_bytes: 1,
            target_bytes: max_bytes,
            max_bytes,
        };
        let events: Vec<ColdEvent> = sizes
            .iter()
            .enumerate()
            .map(|(idx, &encoded_bytes)| {
                let seq = u64::try_from(idx).unwrap_or(u64::MAX);
                let mut hash = [0u8; 32];
                hash[0] = u8::try_from(idx % 251).unwrap_or(0);
                ColdEvent {
                    tenant: String::from("t0"),
                    graph: String::from("g0"),
                    predicate: String::from("p0"),
                    subject: format!("s-{idx}"),
                    seq,
                    encoded_bytes,
                    hash,
                }
            })
            .collect();

        let outcome = plan(&events, &config);
        prop_assert!(!outcome.has_conflicts());
        prop_assert_eq!(outcome.duplicates_dropped, 0);
        prop_assert_eq!(
            outcome.total_events(),
            u64::try_from(events.len()).unwrap_or(u64::MAX)
        );
        for seg in &outcome.segments {
            if seg.total_bytes == 0 {
                prop_assert!(!seg.oversize);
            }
            if seg.oversize {
                prop_assert_eq!(seg.event_count, 1);
                prop_assert!(seg.total_bytes > config.max_bytes);
            }
        }
    }

    #[test]
    fn prop_subject_bloom_sizing_bounds_and_invalid_fp_fallback(
        expected_items in 0usize..=50_000,
        bad_fp in prop_oneof![
            Just(0.0f64),
            Just(-0.0f64),
            Just(-1.0f64),
            Just(1.0f64),
            Just(1.5f64),
            Just(f64::NAN),
            Just(f64::INFINITY),
            Just(f64::NEG_INFINITY),
        ],
        valid_fp in 0.0001f64..0.99f64,
    ) {
        let valid_bloom = SubjectBloom::with_expected_items_and_fp_rate(expected_items, valid_fp);
        prop_assert!(valid_bloom.word_len() >= MIN_BLOOM_WORDS);
        prop_assert!(valid_bloom.word_len() <= MAX_BLOOM_WORDS);
        prop_assert_eq!(valid_bloom.bit_len(), valid_bloom.word_len().saturating_mul(64));
        prop_assert!(valid_bloom.hash_count() >= MIN_BLOOM_HASHES);
        prop_assert!(valid_bloom.hash_count() <= MAX_BLOOM_HASHES);
        prop_assert!(valid_bloom.is_empty());

        let fallback = SubjectBloom::with_expected_items_and_fp_rate(expected_items, bad_fp);
        let default_sized =
            SubjectBloom::with_expected_items_and_fp_rate(expected_items, DEFAULT_BLOOM_FP_RATE);
        prop_assert_eq!(fallback, default_sized);
    }

    #[test]
    fn prop_subject_bloom_v2_roundtrip_idempotence_and_zero_fn(
        subjects in prop::collection::vec("[a-zA-Z0-9_-]{0,24}", 0..80),
        probes in prop::collection::vec("[a-zA-Z0-9_-]{0,24}", 0..32),
    ) {
        let mut bloom = SubjectBloom::with_expected_items(subjects.len());
        for s in &subjects {
            bloom.insert(s);
        }
        let after_first = bloom.clone();
        for s in &subjects {
            bloom.insert(s);
        }
        prop_assert_eq!(&bloom, &after_first);
        prop_assert_eq!(bloom.is_empty(), subjects.is_empty());

        let encoded = bloom.encode();
        let decoded = SubjectBloom::decode(&encoded)
            .map_err(|err| TestCaseError::fail(format!("valid v2 bloom decode failed: {err}")))?;
        prop_assert_eq!(&decoded, &bloom);
        prop_assert_eq!(decoded.encode(), encoded);

        for s in &subjects {
            prop_assert!(bloom.may_contain(s));
            prop_assert!(decoded.may_contain(s));
        }
        for p in &probes {
            prop_assert_eq!(decoded.may_contain(p), bloom.may_contain(p));
        }
    }

    #[test]
    fn prop_subject_bloom_decode_rejects_corrupted_v2_headers(
        subjects in prop::collection::vec("[a-z0-9]{1,12}", 0..40),
        bad_version in any::<u8>().prop_filter("non-v2 version", |&v| v != 2),
        bad_flags in 1u16..=u16::MAX,
        bad_hash in prop_oneof![Just(0u8), (MAX_BLOOM_HASHES + 1)..=u8::MAX],
        bad_words in prop_oneof![
            0u32..u32::try_from(MIN_BLOOM_WORDS).unwrap_or(16),
            (u32::try_from(MAX_BLOOM_WORDS).unwrap_or(262_144) + 1)..=u32::MAX,
        ],
    ) {
        let base = SubjectBloom::from_subjects(subjects.iter().map(String::as_str)).encode();

        // Bad magic byte.
        let mut bad_magic = base.clone();
        bad_magic[0] ^= 0xFF;
        prop_assert_eq!(
            SubjectBloom::decode(&bad_magic),
            Err(SubjectBloomDecodeError::InvalidFormat { len: bad_magic.len() })
        );

        // Unsupported version.
        let mut version_buf = base.clone();
        version_buf[4] = bad_version;
        prop_assert_eq!(
            SubjectBloom::decode(&version_buf),
            Err(SubjectBloomDecodeError::UnsupportedVersion { version: bad_version })
        );

        // Out-of-bounds hash count.
        let mut hash_buf = base.clone();
        hash_buf[5] = bad_hash;
        prop_assert_eq!(
            SubjectBloom::decode(&hash_buf),
            Err(SubjectBloomDecodeError::InvalidHashCount {
                hash_count: bad_hash,
                min: MIN_BLOOM_HASHES,
                max: MAX_BLOOM_HASHES,
            })
        );

        // Non-zero reserved flags.
        let mut flags_buf = base.clone();
        flags_buf[6..8].copy_from_slice(&bad_flags.to_le_bytes());
        prop_assert_eq!(
            SubjectBloom::decode(&flags_buf),
            Err(SubjectBloomDecodeError::InvalidFlags { flags: bad_flags })
        );

        // Out-of-bounds word count (rejected before allocation).
        let mut words_buf = base.clone();
        words_buf[8..12].copy_from_slice(&bad_words.to_le_bytes());
        let bad_words_usize = usize::try_from(bad_words).unwrap_or(usize::MAX);
        prop_assert_eq!(
            SubjectBloom::decode(&words_buf),
            Err(SubjectBloomDecodeError::WordCountOutOfBounds {
                word_count: bad_words_usize,
                min: MIN_BLOOM_WORDS,
                max: MAX_BLOOM_WORDS,
            })
        );

        // Trailing byte triggers LengthMismatch.
        let mut trailing = base.clone();
        trailing.push(0xAA);
        prop_assert_eq!(
            SubjectBloom::decode(&trailing),
            Err(SubjectBloomDecodeError::LengthMismatch {
                expected: base.len(),
                actual: trailing.len(),
            })
        );
    }

    #[test]
    fn prop_subject_bloom_legacy_128_byte_roundtrip_and_insert(
        raw in prop::collection::vec(any::<u8>(), LEGACY_BLOOM_BYTES),
        extra_subjects in prop::collection::vec("[a-z0-9]{1,16}", 0..24),
    ) {
        let mut decoded = SubjectBloom::decode(&raw)
            .map_err(|err| TestCaseError::fail(format!("legacy 128-byte decode failed: {err}")))?;
        prop_assert_eq!(decoded.word_len(), 16);
        prop_assert_eq!(decoded.bit_len(), 1_024);
        prop_assert_eq!(decoded.hash_count(), 3);
        prop_assert_eq!(decoded.encode(), raw);

        for s in &extra_subjects {
            decoded.insert(s);
        }
        prop_assert_eq!(decoded.encode().len(), LEGACY_BLOOM_BYTES);
        for s in &extra_subjects {
            prop_assert!(decoded.may_contain(s));
        }
    }
}
