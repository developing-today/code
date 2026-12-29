#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for `id_store::cold_compactor` (audit batch 2026-12-26T14:41:41Z).
//!
//! Covers:
//! - `CompactionConfig::is_valid` and empty-plan safety on invalid configs
//! - `SubjectBloom` zero-false-negative invariant, v2 encode/decode roundtrip, and header rejection
//! - `plan()` permutation invariance, duplicate dropping vs. fork conflict refusal
//! - Segment size/oversize invariants, key monotonicity, and per-segment Bloom membership

use id_store::cold_compactor::{
    ColdEvent, CompactionConfig, MAX_BLOOM_HASHES, MAX_BLOOM_WORDS, MIN_BLOOM_HASHES,
    MIN_BLOOM_WORDS, SubjectBloom, SubjectBloomDecodeError, plan,
};
use proptest::prelude::*;

fn event_strategy() -> impl Strategy<Value = ColdEvent> {
    (
        prop_oneof![Just("t1".to_owned()), Just("t2".to_owned())],
        prop_oneof![Just("g1".to_owned()), Just("g2".to_owned())],
        prop_oneof![Just("p1".to_owned()), Just("p2".to_owned())],
        "[a-z]{1,8}",
        0u64..16u64,
        1u64..4096u64,
        any::<[u8; 32]>(),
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
    fn subject_bloom_has_zero_false_negatives_and_roundtrips(
        subjects in prop::collection::vec("[a-z0-9_-]{1,20}", 0..=40),
    ) {
        let bloom = SubjectBloom::from_subjects(subjects.iter().map(String::as_str));
        prop_assert!(bloom.word_len() >= MIN_BLOOM_WORDS);
        prop_assert!(bloom.word_len() <= MAX_BLOOM_WORDS);
        prop_assert!(bloom.hash_count() >= MIN_BLOOM_HASHES);
        prop_assert!(bloom.hash_count() <= MAX_BLOOM_HASHES);

        for s in &subjects {
            prop_assert!(bloom.may_contain(s));
        }

        let encoded = bloom.encode();
        let decoded = SubjectBloom::decode(&encoded).unwrap();
        prop_assert_eq!(&decoded, &bloom);
        for s in &subjects {
            prop_assert!(decoded.may_contain(s));
        }
    }

    #[test]
    fn subject_bloom_decode_rejects_corrupt_v2_headers(
        bad_version in prop_oneof![Just(0u8), Just(1u8), 3u8..=255u8],
        bad_flags in 1u16..=u16::MAX,
        bad_hashes in prop_oneof![Just(0u8), (MAX_BLOOM_HASHES + 1)..=255u8],
    ) {
        let base = SubjectBloom::new().encode();

        let mut v_bad = base.clone();
        v_bad[4] = bad_version;
        prop_assert_eq!(
            SubjectBloom::decode(&v_bad),
            Err(SubjectBloomDecodeError::UnsupportedVersion {
                version: bad_version,
            })
        );

        let mut f_bad = base.clone();
        f_bad[6..8].copy_from_slice(&bad_flags.to_le_bytes());
        prop_assert_eq!(
            SubjectBloom::decode(&f_bad),
            Err(SubjectBloomDecodeError::InvalidFlags { flags: bad_flags })
        );

        let mut h_bad = base.clone();
        h_bad[5] = bad_hashes;
        prop_assert!(matches!(
            SubjectBloom::decode(&h_bad),
            Err(SubjectBloomDecodeError::InvalidHashCount { .. })
        ), "expected SubjectBloomDecodeError::InvalidHashCount");

        let truncated = &base[..base.len() - 1];
        prop_assert!(matches!(
            SubjectBloom::decode(truncated),
            Err(SubjectBloomDecodeError::LengthMismatch { .. })
        ), "expected SubjectBloomDecodeError::LengthMismatch");
    }

    #[test]
    fn invalid_compaction_config_plans_nothing(
        events in prop::collection::vec(event_strategy(), 1..=8),
        a in 1u64..1000u64,
        b in 1u64..1000u64,
    ) {
        let zero_min = CompactionConfig {
            min_bytes: 0,
            target_bytes: a,
            max_bytes: a.saturating_add(b),
        };
        prop_assert!(!zero_min.is_valid());
        let p0 = plan(&events, &zero_min);
        prop_assert!(p0.segments.is_empty());
        prop_assert!(p0.conflicts.is_empty());

        let bad_order = CompactionConfig {
            min_bytes: a.saturating_add(b),
            target_bytes: a,
            max_bytes: a.saturating_add(b),
        };
        prop_assert!(!bad_order.is_valid());
        let p1 = plan(&events, &bad_order);
        prop_assert!(p1.segments.is_empty());
        prop_assert!(p1.conflicts.is_empty());
    }

    #[test]
    fn plan_is_permutation_invariant_and_preserves_segment_invariants(
        events in prop::collection::vec(event_strategy(), 0..=24),
        min_bytes in 256u64..=1024u64,
        target_delta in 0u64..=2048u64,
        max_delta in 0u64..=2048u64,
    ) {
        let target_bytes = min_bytes + target_delta;
        let max_bytes = target_bytes + max_delta;
        let cfg = CompactionConfig {
            min_bytes,
            target_bytes,
            max_bytes,
        };
        prop_assert!(cfg.is_valid());

        let mut reversed = events.clone();
        reversed.reverse();

        let p_fwd = plan(&events, &cfg);
        let p_rev = plan(&reversed, &cfg);

        prop_assert_eq!(p_fwd.clone(), p_rev.clone());
        prop_assert_eq!(p_fwd.manifest_digest(), p_rev.manifest_digest());

        for (idx, seg) in p_fwd.segments.iter().enumerate() {
            prop_assert_eq!(seg.index, idx);
            prop_assert!(seg.event_count >= 1);
            prop_assert!(seg.first_key <= seg.last_key);
            if seg.oversize {
                prop_assert_eq!(seg.event_count, 1);
                prop_assert!(seg.total_bytes > cfg.max_bytes);
            } else {
                prop_assert!(seg.total_bytes <= cfg.max_bytes);
            }
            prop_assert!(seg.subjects.may_contain(&seg.first_key.1));
            prop_assert!(seg.subjects.may_contain(&seg.last_key.1));
        }
    }

    #[test]
    fn duplicate_events_drop_while_forking_hashes_conflict(
        ev in event_strategy(),
        other_hash in any::<[u8; 32]>(),
    ) {
        let cfg = CompactionConfig {
            min_bytes: 128,
            target_bytes: 512,
            max_bytes: 8192,
        };

        let dup_plan = plan(&[ev.clone(), ev.clone()], &cfg);
        prop_assert_eq!(dup_plan.duplicates_dropped, 1);
        prop_assert!(!dup_plan.has_conflicts());
        prop_assert_eq!(dup_plan.total_events(), 1);

        prop_assume!(other_hash != ev.hash);
        let mut fork = ev.clone();
        fork.hash = other_hash;
        let conflict_plan = plan(&[ev, fork], &cfg);
        prop_assert!(conflict_plan.has_conflicts());
        prop_assert_eq!(conflict_plan.conflicts.len(), 1);
        prop_assert_eq!(conflict_plan.total_events(), 0);
    }
}
