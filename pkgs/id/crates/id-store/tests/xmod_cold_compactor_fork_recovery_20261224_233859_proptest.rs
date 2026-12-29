//! Cross-module property-based tests for `id_store::cold_compactor` and
//! `id_store::fork_recovery` (2026-12-24T23:38:59Z audit batch).
//!
//! Covers:
//! 1. `ForkRecovery` state machine ordering (`AwaitingRemoval` ->
//!    `AwaitingReenrolment` -> `Recovered`), `ChainState::event_decision`
//!    freeze boundary (`seq <= fork_seq` vs. `seq > fork_seq`),
//!    `ReenrolmentError` refusal paths, and JSON persistence round-trips.
//! 2. `SubjectBloom` zero-false-negative invariant, parameter bounds
//!    (`MIN_BLOOM_WORDS..=MAX_BLOOM_WORDS`, `MIN_BLOOM_HASHES..=MAX_BLOOM_HASHES`),
//!    `encode`/`decode` round-trips, and malformed-length rejection.
//! 3. `cold_compactor::plan` permutation invariance, `manifest_digest`
//!    determinism, byte-identical deduplication, `CompactionConfig::is_valid`,
//!    segment sizing/oversize flags, and per-segment `SubjectBloom` coverage.
//! 4. Cross-module bridge: a `PlanConflict` emitted by `cold_compactor::plan`
//!    constructs a `ForkProof` and `ForkRecovery`, whose `ChainState` freeze
//!    gating filters post-fork `ColdEvent`s cleanly into a conflict-free plan.

use std::collections::BTreeSet;

use id_store::cold_compactor::{
    ColdEvent, CompactionConfig, MAX_BLOOM_HASHES, MAX_BLOOM_WORDS, MIN_BLOOM_HASHES,
    MIN_BLOOM_WORDS, SubjectBloom, SubjectBloomDecodeError, plan,
};
use id_store::fork_recovery::{
    ApplyDecision, ChainState, ForkProof, ForkRecovery, ManagerRemoval, RecoveryStep,
    ReenrolmentError,
};
use proptest::prelude::*;

fn cold_event_strategy() -> impl Strategy<Value = ColdEvent> {
    (
        prop_oneof![Just("t-alpha".to_owned()), Just("t-beta".to_owned())],
        prop_oneof![Just("g-1".to_owned()), Just("g-2".to_owned())],
        prop_oneof![Just("p-link".to_owned()), Just("p-tag".to_owned())],
        "[a-z]{1,6}",
        0_u64..100_u64,
        1_u64..10_000_u64,
        prop::array::uniform32(any::<u8>()),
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
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn fork_recovery_state_machine_freeze_boundary_and_json_roundtrip(
        author in "[a-z0-9_-]{1,12}",
        chain_id in "[a-z0-9_-]{1,12}",
        forked_key in "[a-z0-9_-]{1,12}",
        new_key_suffix in "[a-z0-9]{1,8}",
        fork_seq in 0_u64..1_000_u64,
        probe_seq in 0_u64..2_000_u64,
    ) {
        let proof = ForkProof {
            chain_id,
            device_key_id: forked_key.clone(),
            fork_seq,
            first_head: "head-a".to_owned(),
            second_head: "head-b".to_owned(),
        };

        prop_assert!(!ChainState::Active.is_frozen());
        prop_assert_eq!(ChainState::Active.event_decision(probe_seq), ApplyDecision::Applied);

        let mut recovery = ForkRecovery::new(author, proof);
        let frozen_state = recovery.chain_state();
        prop_assert!(frozen_state.is_frozen());
        if probe_seq <= fork_seq {
            prop_assert_eq!(frozen_state.event_decision(probe_seq), ApplyDecision::Applied);
        } else {
            prop_assert_eq!(
                frozen_state.event_decision(probe_seq),
                ApplyDecision::NotAppliedFrozen { fork_seq }
            );
        }

        let new_key = format!("{forked_key}-new-{new_key_suffix}");
        prop_assert_eq!(recovery.step(), RecoveryStep::AwaitingRemoval);
        prop_assert_eq!(
            recovery.record_reenrolment(new_key.clone()),
            Err(ReenrolmentError::NotRemoved)
        );

        recovery.record_removal(ManagerRemoval {
            issued_by: "mgr-1".to_owned(),
            reason: "fork detected".to_owned(),
        });
        prop_assert_eq!(recovery.step(), RecoveryStep::AwaitingReenrolment);

        prop_assert_eq!(
            recovery.record_reenrolment(forked_key),
            Err(ReenrolmentError::ForkedKey)
        );
        prop_assert_eq!(recovery.step(), RecoveryStep::AwaitingReenrolment);

        prop_assert_eq!(recovery.record_reenrolment(new_key.clone()), Ok(()));
        prop_assert_eq!(recovery.step(), RecoveryStep::Recovered);
        prop_assert_eq!(
            recovery.record_reenrolment(format!("{new_key}-again")),
            Err(ReenrolmentError::AlreadyRecovered)
        );

        let encoded = serde_json::to_string(&recovery)
            .map_err(|err| TestCaseError::fail(format!("json encode failed: {err}")))?;
        let decoded: ForkRecovery = serde_json::from_str(&encoded)
            .map_err(|err| TestCaseError::fail(format!("json decode failed: {err}")))?;
        prop_assert_eq!(decoded.clone(), recovery);
        prop_assert_eq!(decoded.step(), RecoveryStep::Recovered);
    }

    #[test]
    fn subject_bloom_zero_false_negatives_bounds_and_codec_roundtrip(
        subjects in prop::collection::vec("[a-z0-9:/_-]{1,20}", 0..=40),
        bad_len in 1_usize..15_usize,
    ) {
        let refs: Vec<&str> = subjects.iter().map(String::as_str).collect();
        let bloom = SubjectBloom::from_subjects(refs.iter().copied());

        prop_assert!((MIN_BLOOM_WORDS..=MAX_BLOOM_WORDS).contains(&bloom.word_len()));
        prop_assert_eq!(bloom.bit_len(), bloom.word_len() * 64);
        prop_assert!((MIN_BLOOM_HASHES..=MAX_BLOOM_HASHES).contains(&bloom.hash_count()));
        prop_assert_eq!(bloom.is_empty(), subjects.is_empty());

        for s in &subjects {
            prop_assert!(bloom.may_contain(s));
        }

        let bytes = bloom.encode();
        let decoded = SubjectBloom::decode(&bytes)
            .map_err(|err| TestCaseError::fail(format!("bloom decode failed: {err}")))?;
        prop_assert_eq!(decoded.clone(), bloom);
        for s in &subjects {
            prop_assert!(decoded.may_contain(s));
        }

        let bad_bytes = vec![0xAA_u8; bad_len];
        prop_assert_eq!(
            SubjectBloom::decode(&bad_bytes),
            Err(SubjectBloomDecodeError::InvalidFormat { len: bad_len })
        );
    }

    #[test]
    fn compaction_plan_permutation_invariance_dedup_and_segment_bounds(
        raw_events in prop::collection::vec(cold_event_strategy(), 0..=24),
        min_bytes in 100_u64..2_000_u64,
        target_delta in 0_u64..4_000_u64,
        max_delta in 0_u64..4_000_u64,
        dup_first in any::<bool>(),
    ) {
        let config = CompactionConfig {
            min_bytes,
            target_bytes: min_bytes.saturating_add(target_delta),
            max_bytes: min_bytes.saturating_add(target_delta).saturating_add(max_delta),
        };
        prop_assert!(config.is_valid());

        let invalid_config = CompactionConfig {
            min_bytes: 0,
            target_bytes: 100,
            max_bytes: 200,
        };
        prop_assert!(!invalid_config.is_valid());
        let empty_plan = plan(&raw_events, &invalid_config);
        prop_assert!(empty_plan.segments.is_empty());
        prop_assert!(!empty_plan.has_conflicts());

        // Deduplicate by sort key so this test isolates permutation + byte-identical dedup.
        let mut seen_keys = BTreeSet::new();
        let mut unique_events = Vec::new();
        for ev in raw_events {
            let key = (
                ev.tenant.clone(),
                ev.graph.clone(),
                ev.predicate.clone(),
                ev.subject.clone(),
                ev.seq,
            );
            if seen_keys.insert(key) {
                unique_events.push(ev);
            }
        }

        let mut with_dups = unique_events.clone();
        let expected_dups = if dup_first && !unique_events.is_empty() {
            with_dups.push(unique_events[0].clone());
            1_u64
        } else {
            0_u64
        };

        let p1 = plan(&with_dups, &config);
        let mut reversed = with_dups;
        reversed.reverse();
        let p2 = plan(&reversed, &config);

        prop_assert_eq!(p1.clone(), p2.clone());
        prop_assert_eq!(p1.manifest_digest(), p2.manifest_digest());
        prop_assert!(!p1.has_conflicts());
        prop_assert_eq!(p1.duplicates_dropped, expected_dups);
        prop_assert_eq!(
            p1.total_events(),
            u64::try_from(unique_events.len()).unwrap_or(u64::MAX)
        );

        let expected_total_bytes: u64 = unique_events
            .iter()
            .fold(0_u64, |acc, e| acc.saturating_add(e.encoded_bytes));
        prop_assert_eq!(p1.total_bytes(), expected_total_bytes);

        let mut expected_oversize = 0_usize;
        for (idx, seg) in p1.segments.iter().enumerate() {
            prop_assert_eq!(seg.index, idx);
            prop_assert!(seg.event_count >= 1);
            prop_assert!(seg.first_key <= seg.last_key);
            if seg.oversize {
                expected_oversize += 1;
                prop_assert_eq!(seg.event_count, 1);
                prop_assert!(seg.total_bytes > config.max_bytes);
            } else {
                prop_assert!(seg.total_bytes <= config.max_bytes);
            }
        }
        prop_assert_eq!(p1.oversize_count(), expected_oversize);

        for ev in &unique_events {
            let ev_key = (ev.predicate.clone(), ev.subject.clone(), ev.seq);
            let containing = p1.segments.iter().find(|seg| {
                seg.tenant == ev.tenant
                    && seg.graph == ev.graph
                    && seg.first_key <= ev_key
                    && ev_key <= seg.last_key
            });
            prop_assert!(containing.is_some());
            if let Some(seg) = containing {
                prop_assert!(seg.subjects.may_contain(&ev.subject));
            }
        }
    }

    #[test]
    fn cross_module_plan_conflict_drives_fork_recovery_freeze_filtering(
        prefix_count in 1_u64..6_u64,
        post_count in 1_u64..6_u64,
        hash_a_byte in 1_u8..120_u8,
        hash_b_byte in 121_u8..250_u8,
    ) {
        let fork_seq = prefix_count;
        let config = CompactionConfig {
            min_bytes: 64,
            target_bytes: 512,
            max_bytes: 1_024,
        };

        let mut events = Vec::new();
        for seq in 0..prefix_count {
            events.push(ColdEvent {
                tenant: "tenant-x".to_owned(),
                graph: "graph-main".to_owned(),
                predicate: "pred-doc".to_owned(),
                subject: "subj-chain".to_owned(),
                seq,
                encoded_bytes: 128,
                hash: [u8::try_from(seq + 1).unwrap_or(1); 32],
            });
        }

        // Inject fork at `fork_seq` with two distinct content hashes.
        let fork_ev_a = ColdEvent {
            tenant: "tenant-x".to_owned(),
            graph: "graph-main".to_owned(),
            predicate: "pred-doc".to_owned(),
            subject: "subj-chain".to_owned(),
            seq: fork_seq,
            encoded_bytes: 128,
            hash: [hash_a_byte; 32],
        };
        let fork_ev_b = ColdEvent {
            tenant: "tenant-x".to_owned(),
            graph: "graph-main".to_owned(),
            predicate: "pred-doc".to_owned(),
            subject: "subj-chain".to_owned(),
            seq: fork_seq,
            encoded_bytes: 128,
            hash: [hash_b_byte; 32],
        };
        events.push(fork_ev_a.clone());
        events.push(fork_ev_b);

        for offset in 1..=post_count {
            let seq = fork_seq.saturating_add(offset);
            events.push(ColdEvent {
                tenant: "tenant-x".to_owned(),
                graph: "graph-main".to_owned(),
                predicate: "pred-doc".to_owned(),
                subject: "subj-chain".to_owned(),
                seq,
                encoded_bytes: 128,
                hash: [u8::try_from(seq + 50).unwrap_or(200); 32],
            });
        }

        let conflicted = plan(&events, &config);
        prop_assert!(conflicted.has_conflicts());
        prop_assert_eq!(conflicted.conflicts.len(), 1);
        let conflict = &conflicted.conflicts[0];
        prop_assert_eq!(conflict.key.4, fork_seq);
        prop_assert_eq!(conflict.hashes.len(), 2);

        let proof = ForkProof {
            chain_id: format!("{}:{}", conflict.key.0, conflict.key.1),
            device_key_id: "dev-key-forked".to_owned(),
            fork_seq: conflict.key.4,
            first_head: hex::encode(conflict.hashes[0]),
            second_head: hex::encode(conflict.hashes[1]),
        };
        let recovery = ForkRecovery::new("author-x", proof);
        let frozen = recovery.chain_state();

        // Filter events through the frozen chain state (retaining only one settled head at fork_seq).
        let mut filtered: Vec<ColdEvent> = events
            .into_iter()
            .filter(|ev| {
                frozen.event_decision(ev.seq) == ApplyDecision::Applied && ev.seq < fork_seq
            })
            .collect();
        filtered.push(fork_ev_a);

        let settled = plan(&filtered, &config);
        prop_assert!(!settled.has_conflicts());
        prop_assert_eq!(settled.total_events(), prefix_count.saturating_add(1));
        for seg in &settled.segments {
            prop_assert!(seg.last_key.2 <= fork_seq);
            prop_assert!(seg.subjects.may_contain("subj-chain"));
        }
    }
}
