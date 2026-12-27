//! Property-based tests for `id_store::cold_compactor` (audit batch 185857).
//!
//! Covers `SubjectBloom` sizing, zero-false-negative membership, v2/legacy
//! wire codec round-trips and error rejection, `CompactionConfig::is_valid`
//! boundaries, and `plan` permutation invariance, duplicate idempotence,
//! conflict isolation, and tenant/graph segment boundaries.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_store::cold_compactor::{
    ColdEvent, CompactionConfig, DEFAULT_BLOOM_FP_RATE, LEGACY_BLOOM_BYTES, MAX_BLOOM_HASHES,
    MAX_BLOOM_WORDS, MAX_SEGMENT_BYTES, MIN_BLOOM_HASHES, MIN_BLOOM_WORDS, MIN_SEGMENT_BYTES,
    SubjectBloom, SubjectBloomDecodeError, plan,
};
use proptest::prelude::*;

fn arb_subject() -> impl Strategy<Value = String> {
    "[a-z0-9:/_-]{1,32}"
}

fn arb_short_id() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,8}"
}

fn arb_hash() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_valid_config() -> impl Strategy<Value = CompactionConfig> {
    (MIN_SEGMENT_BYTES..=MIN_SEGMENT_BYTES * 8).prop_flat_map(|target| {
        (target..=MAX_SEGMENT_BYTES.min(target.saturating_mul(4))).prop_map(move |max_bytes| {
            CompactionConfig {
                min_bytes: MIN_SEGMENT_BYTES,
                target_bytes: target,
                max_bytes,
            }
        })
    })
}

fn arb_event() -> impl Strategy<Value = ColdEvent> {
    (
        prop_oneof![Just("t0".to_string()), Just("t1".to_string())],
        prop_oneof![Just("g0".to_string()), Just("g1".to_string())],
        arb_short_id(),
        arb_subject(),
        0u64..16,
        1u64..=(MIN_SEGMENT_BYTES * 2),
        arb_hash(),
    )
        .prop_map(
            |(tenant, graph, predicate, subject, seq, encoded_bytes, hash)| ColdEvent {
                tenant,
                graph,
                predicate,
                subject,
                seq,
                encoded_bytes,
                hash,
            },
        )
}

proptest! {
    #[test]
    fn subject_bloom_zero_false_negatives_and_v2_roundtrip(
        subjects in prop::collection::vec(arb_subject(), 0..64),
    ) {
        let unique: BTreeSet<String> = subjects.iter().cloned().collect();
        let bloom = SubjectBloom::from_subjects(unique.iter().map(String::as_str));

        prop_assert_eq!(bloom.is_empty(), unique.is_empty());
        prop_assert!(bloom.word_len() >= MIN_BLOOM_WORDS);
        prop_assert!(bloom.word_len() <= MAX_BLOOM_WORDS);
        prop_assert_eq!(bloom.bit_len(), bloom.word_len() * 64);
        prop_assert!(bloom.hash_count() >= MIN_BLOOM_HASHES);
        prop_assert!(bloom.hash_count() <= MAX_BLOOM_HASHES);

        for subject in &unique {
            prop_assert!(bloom.may_contain(subject));
        }

        let encoded = bloom.encode();
        let decoded = SubjectBloom::decode(&encoded).expect("valid v2 bloom must decode");
        prop_assert_eq!(decoded.word_len(), bloom.word_len());
        prop_assert_eq!(decoded.hash_count(), bloom.hash_count());
        prop_assert_eq!(decoded.is_empty(), bloom.is_empty());
        prop_assert_eq!(decoded.encode(), encoded);
        for subject in &unique {
            prop_assert!(decoded.may_contain(subject));
        }
    }

    #[test]
    fn subject_bloom_invalid_fp_rate_falls_back_to_default(
        expected_items in 0usize..2048,
        bad_fp in prop_oneof![
            Just(0.0_f64),
            Just(-0.25_f64),
            Just(1.0_f64),
            Just(2.5_f64),
            Just(f64::NAN),
            Just(f64::INFINITY),
            Just(f64::NEG_INFINITY),
        ],
    ) {
        let fallback = SubjectBloom::with_expected_items_and_fp_rate(expected_items, bad_fp);
        let default_sized =
            SubjectBloom::with_expected_items_and_fp_rate(expected_items, DEFAULT_BLOOM_FP_RATE);
        prop_assert_eq!(fallback.word_len(), default_sized.word_len());
        prop_assert_eq!(fallback.hash_count(), default_sized.hash_count());
    }

    #[test]
    fn subject_bloom_decode_rejects_bad_headers(
        bad_version in any::<u8>().prop_filter("not v2", |v| *v != 2),
        bad_flags in 1u16..=u16::MAX,
        bad_hash in prop_oneof![
            Just(0u8),
            (MAX_BLOOM_HASHES + 1)..=u8::MAX,
        ],
    ) {
        let mut base = SubjectBloom::new().encode();
        prop_assert!(base.len() > 12);

        let mut wrong_ver = base.clone();
        wrong_ver[4] = bad_version;
        prop_assert_eq!(
            SubjectBloom::decode(&wrong_ver),
            Err(SubjectBloomDecodeError::UnsupportedVersion { version: bad_version })
        );

        let mut wrong_hash = base.clone();
        wrong_hash[5] = bad_hash;
        prop_assert_eq!(
            SubjectBloom::decode(&wrong_hash),
            Err(SubjectBloomDecodeError::InvalidHashCount {
                hash_count: bad_hash,
                min: MIN_BLOOM_HASHES,
                max: MAX_BLOOM_HASHES,
            })
        );

        let mut wrong_flags = base.clone();
        wrong_flags[6..8].copy_from_slice(&bad_flags.to_le_bytes());
        prop_assert_eq!(
            SubjectBloom::decode(&wrong_flags),
            Err(SubjectBloomDecodeError::InvalidFlags { flags: bad_flags })
        );

        base.pop();
        prop_assert!(matches!(
            SubjectBloom::decode(&base),
            Err(SubjectBloomDecodeError::LengthMismatch { .. })
        ), "expected SubjectBloomDecodeError::LengthMismatch");
    }

    #[test]
    fn subject_bloom_legacy_128_byte_roundtrip(raw in prop::collection::vec(any::<u8>(), LEGACY_BLOOM_BYTES)) {
        let decoded = SubjectBloom::decode(&raw).expect("128-byte legacy bloom must decode");
        prop_assert_eq!(decoded.encode(), raw);
    }

    #[test]
    fn compaction_config_validity_matches_bounds(
        min_bytes in 0u64..=(MAX_SEGMENT_BYTES.saturating_add(4096)),
        target_bytes in 0u64..=(MAX_SEGMENT_BYTES.saturating_add(4096)),
        max_bytes in 0u64..=(MAX_SEGMENT_BYTES.saturating_add(4096)),
    ) {
        let cfg = CompactionConfig {
            min_bytes,
            target_bytes,
            max_bytes,
        };
        let expected = min_bytes > 0
            && min_bytes <= target_bytes
            && target_bytes <= max_bytes;
        prop_assert_eq!(cfg.is_valid(), expected);
    }

    #[test]
    fn plan_is_permutation_invariant_and_respects_boundaries(
        events in prop::collection::vec(arb_event(), 0..32),
        config in arb_valid_config(),
    ) {
        let plan_fwd = plan(&events, &config);
        let mut reversed = events.clone();
        reversed.reverse();
        let plan_rev = plan(&reversed, &config);

        prop_assert_eq!(plan_fwd.manifest_digest(), plan_rev.manifest_digest());
        prop_assert_eq!(&plan_fwd.conflicts, &plan_rev.conflicts);
        prop_assert_eq!(plan_fwd.duplicates_dropped, plan_rev.duplicates_dropped);
        prop_assert_eq!(plan_fwd.segments.len(), plan_rev.segments.len());

        let mut total_events = 0u64;
        let mut total_bytes = 0u64;
        let mut oversize_count = 0usize;
        for (pos, seg) in plan_fwd.segments.iter().enumerate() {
            prop_assert_eq!(seg.index, pos);
            prop_assert!(seg.event_count >= 1);
            prop_assert!(seg.first_key <= seg.last_key);
            if seg.oversize {
                prop_assert_eq!(seg.event_count, 1);
                prop_assert!(seg.total_bytes > config.max_bytes);
                oversize_count += 1;
            } else {
                prop_assert!(seg.total_bytes <= config.max_bytes);
            }
            total_events = total_events.saturating_add(seg.event_count);
            total_bytes = total_bytes.saturating_add(seg.total_bytes);
        }
        prop_assert_eq!(plan_fwd.total_events(), total_events);
        prop_assert_eq!(plan_fwd.total_bytes(), total_bytes);
        prop_assert_eq!(plan_fwd.oversize_count(), oversize_count);
        prop_assert_eq!(plan_fwd.has_conflicts(), !plan_fwd.conflicts.is_empty());

        for conflict in &plan_fwd.conflicts {
            prop_assert!(conflict.hashes.len() >= 2);
            prop_assert!(conflict.hashes.windows(2).all(|w| w[0] < w[1]));
        }
    }

    #[test]
    fn plan_exact_duplicate_idempotence(
        events in prop::collection::vec(arb_event(), 1..16),
        config in arb_valid_config(),
    ) {
        // Deduplicate keys first so we know there are no hash conflicts.
        let mut seen = BTreeSet::new();
        let unique_events: Vec<ColdEvent> = events
            .into_iter()
            .filter(|e| {
                seen.insert((
                    e.tenant.clone(),
                    e.graph.clone(),
                    e.predicate.clone(),
                    e.subject.clone(),
                    e.seq,
                ))
            })
            .collect();

        let base = plan(&unique_events, &config);
        let mut doubled = unique_events.clone();
        doubled.extend(unique_events.iter().cloned());
        let dup_plan = plan(&doubled, &config);

        prop_assert_eq!(base.manifest_digest(), dup_plan.manifest_digest());
        prop_assert_eq!(&base.segments, &dup_plan.segments);
        prop_assert!(!dup_plan.has_conflicts());
        prop_assert_eq!(dup_plan.duplicates_dropped, unique_events.len() as u64);
    }

    #[test]
    fn plan_invalid_config_yields_empty_plan(
        events in prop::collection::vec(arb_event(), 0..16),
    ) {
        let invalid = CompactionConfig {
            min_bytes: MIN_SEGMENT_BYTES,
            target_bytes: MIN_SEGMENT_BYTES.saturating_sub(1),
            max_bytes: MAX_SEGMENT_BYTES,
        };
        let outcome = plan(&events, &invalid);
        prop_assert!(outcome.segments.is_empty());
        prop_assert!(outcome.conflicts.is_empty());
        prop_assert_eq!(outcome.duplicates_dropped, 0);
    }
}
