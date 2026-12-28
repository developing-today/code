//! Property-based tests for `id_store::cold_compactor` (audit run 2026-12-25T07:53:44Z).
//!
//! Covers `SubjectBloom` zero-false-negative membership and encode/decode round-trips,
//! `CompactionConfig::is_valid` coherence, `plan` input-permutation invariance,
//! tenant/graph segment isolation, duplicate dropping, oversize flagging, and
//! sort-key fork conflict refusal.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::cold_compactor::{
    ColdEvent, CompactionConfig, MAX_BLOOM_HASHES, MAX_BLOOM_WORDS, MAX_SEGMENT_BYTES,
    MIN_BLOOM_HASHES, MIN_BLOOM_WORDS, MIN_SEGMENT_BYTES, SubjectBloom, plan,
};
use proptest::prelude::*;

#[test]
fn compaction_constants_and_default_config_are_coherent() {
    assert!(MIN_SEGMENT_BYTES < MAX_SEGMENT_BYTES);
    assert!(MIN_BLOOM_WORDS <= MAX_BLOOM_WORDS);
    assert!(MIN_BLOOM_HASHES <= MAX_BLOOM_HASHES);
    assert!(CompactionConfig::default().is_valid());
}

fn event_strategy() -> impl Strategy<Value = ColdEvent> {
    (
        prop_oneof![Just("t1".to_owned()), Just("t2".to_owned())],
        prop_oneof![Just("g1".to_owned()), Just("g2".to_owned())],
        prop_oneof![Just("p1".to_owned()), Just("p2".to_owned())],
        "[a-z]{1,6}",
        0u64..8u64,
        10u64..200u64,
        any::<u8>(),
    )
        .prop_map(
            |(tenant, graph, predicate, subject, seq, encoded_bytes, h)| ColdEvent {
                tenant,
                graph,
                predicate,
                subject,
                seq,
                encoded_bytes,
                hash: [h; 32],
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_subject_bloom_zero_false_negatives_and_codec_roundtrip(
        subjects in proptest::collection::vec("[a-z0-9:/_-]{1,24}", 0..=40),
    ) {
        let refs: Vec<&str> = subjects.iter().map(String::as_str).collect();
        let bloom = SubjectBloom::from_subjects(refs.iter().copied());

        prop_assert_eq!(bloom.is_empty(), subjects.is_empty());
        prop_assert_eq!(bloom.bit_len(), bloom.word_len() * 64);
        prop_assert!(bloom.hash_count() >= MIN_BLOOM_HASHES);
        prop_assert!(bloom.hash_count() <= MAX_BLOOM_HASHES);

        for s in &subjects {
            prop_assert!(bloom.may_contain(s), "bloom must never false-negative on inserted subject");
        }

        let encoded = bloom.encode();
        let decoded = SubjectBloom::decode(&encoded).expect("decode encoded bloom");
        prop_assert_eq!(&decoded, &bloom);
        for s in &subjects {
            prop_assert!(decoded.may_contain(s));
        }
    }

    #[test]
    fn prop_compaction_config_validity_matches_ordering_invariants(
        min_bytes in 0u64..=1000u64,
        target_bytes in 0u64..=1000u64,
        max_bytes in 0u64..=1000u64,
    ) {
        let cfg = CompactionConfig {
            min_bytes,
            target_bytes,
            max_bytes,
        };
        let expected = min_bytes > 0 && min_bytes <= target_bytes && target_bytes <= max_bytes;
        prop_assert_eq!(cfg.is_valid(), expected);

        if !expected {
            let ev = ColdEvent {
                tenant: "t".to_owned(),
                graph: "g".to_owned(),
                predicate: "p".to_owned(),
                subject: "s".to_owned(),
                seq: 1,
                encoded_bytes: 10,
                hash: [1u8; 32],
            };
            let p = plan(&[ev], &cfg);
            prop_assert!(p.segments.is_empty());
            prop_assert!(!p.has_conflicts());
        }
    }

    #[test]
    fn prop_plan_is_permutation_invariant_and_respects_tenant_graph_boundaries(
        events in proptest::collection::vec(event_strategy(), 0..=25),
    ) {
        let cfg = CompactionConfig {
            min_bytes: 50,
            target_bytes: 120,
            max_bytes: 150,
        };
        let p_forward = plan(&events, &cfg);

        let mut reversed = events.clone();
        reversed.reverse();
        let p_reversed = plan(&reversed, &cfg);

        prop_assert_eq!(p_forward.manifest_digest(), p_reversed.manifest_digest());
        prop_assert_eq!(&p_forward.segments, &p_reversed.segments);
        prop_assert_eq!(p_forward.conflicts, p_reversed.conflicts);
        prop_assert_eq!(p_forward.duplicates_dropped, p_reversed.duplicates_dropped);

        for (idx, seg) in p_forward.segments.iter().enumerate() {
            prop_assert_eq!(seg.index, idx);
            prop_assert!(seg.event_count >= 1);
            prop_assert!(seg.first_key <= seg.last_key);
            if seg.oversize {
                prop_assert_eq!(seg.event_count, 1);
                prop_assert!(seg.total_bytes > cfg.max_bytes);
            } else {
                prop_assert!(seg.total_bytes <= cfg.max_bytes);
            }
        }

        // Segment ordering must be non-decreasing across (tenant, graph, first_key).
        for pair in p_forward.segments.windows(2) {
            let left = (&pair[0].tenant, &pair[0].graph, &pair[0].last_key);
            let right = (&pair[1].tenant, &pair[1].graph, &pair[1].first_key);
            prop_assert!(left < right);
        }
    }

    #[test]
    fn prop_plan_drops_exact_duplicates_and_refuses_hash_conflicts(
        h1 in any::<u8>(),
        h2 in any::<u8>(),
        bytes in 10u64..100u64,
    ) {
        let cfg = CompactionConfig {
            min_bytes: 50,
            target_bytes: 200,
            max_bytes: 500,
        };
        let e1 = ColdEvent {
            tenant: "t1".to_owned(),
            graph: "g1".to_owned(),
            predicate: "p1".to_owned(),
            subject: "s1".to_owned(),
            seq: 1,
            encoded_bytes: bytes,
            hash: [h1; 32],
        };
        let mut e2 = e1.clone();
        e2.hash = [h2; 32];

        let p = plan(&[e1, e2], &cfg);
        if h1 == h2 {
            prop_assert!(!p.has_conflicts());
            prop_assert_eq!(p.duplicates_dropped, 1);
            prop_assert_eq!(p.total_events(), 1);
            prop_assert_eq!(p.total_bytes(), bytes);
        } else {
            prop_assert!(p.has_conflicts());
            prop_assert_eq!(p.conflicts.len(), 1);
            prop_assert_eq!(p.conflicts[0].hashes.len(), 2);
            prop_assert_eq!(p.total_events(), 0);
        }
    }
}
