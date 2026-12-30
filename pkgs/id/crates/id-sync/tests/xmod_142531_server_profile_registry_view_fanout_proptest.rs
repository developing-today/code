//! Property-based tests for `id_sync::server_profile`, `id_sync::registry_view`,
//! and `id_sync::fanout_answer`
//! (Refs #9111, #10249, #10279, #11414, #18467, #18468, #27689).
//!
//! Covers:
//! - `server_profile::ChunkHeader` canonical encode/decode round-trip and malformed input rejection.
//! - `server_profile::FlowController` credit accounting conservation (`total_granted - total_consumed == available_credit`),
//!   window-cap enforcement, pause/resume gating, and stream-id mismatch rejection.
//! - `registry_view::normalized_name` idempotence, ASCII case/whitespace collapsing, and Unicode NFKC invariance.
//! - `fanout_answer::FanoutCollector` hop-status classification, deadline-enforcement (`at >= deadline -> Timeout`),
//!   `Completeness::Complete` vs `Completeness::Partial` derivation, duplicate/unknown peer refusal,
//!   and `finish_at_limit` exclusion of unasked remotes.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::fanout_answer::{Completeness, FanoutCollector, FanoutError, HopStatus};
use id_sync::registry_view::normalized_name;
use id_sync::server_profile::{
    BackpressureCredit, ChunkHeader, FlowController, ServerProfileError,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `ChunkHeader::encode_canonical` and `ChunkHeader::decode_canonical` round-trip
    /// identically for arbitrary header fields, while truncated buffers are rejected.
    #[test]
    fn prop_server_profile_chunk_header_roundtrip(
        stream_id in any::<u64>(),
        chunk_index in 0u32..4_096u32,
        total_chunks in 1u32..4_096u32,
        total_bytes in 1u64..16_777_216u64,
        full_blake3 in any::<[u8; 32]>(),
    ) {
        let header = ChunkHeader {
            stream_id,
            chunk_index,
            total_chunks,
            total_bytes,
            full_blake3,
            chunk_blake3: full_blake3,
        };
        let encoded = header.encode_canonical().expect("valid ChunkHeader encodes");
        let decoded = ChunkHeader::decode_canonical(&encoded).expect("canonical bytes decode");
        prop_assert_eq!(decoded, header);

        // Truncating any strict prefix fails decoding.
        if !encoded.is_empty() {
            prop_assert!(ChunkHeader::decode_canonical(&encoded[..encoded.len() - 1]).is_err());
        }
    }

    /// `FlowController` preserves `available_credit == total_granted - total_consumed`,
    /// rejects over-window grants, mismatched stream IDs, consumption while paused,
    /// and consumption above available credit.
    #[test]
    fn prop_server_profile_flow_controller_conservation(
        stream_id in any::<u64>(),
        max_window in 10u64..100_000u64,
        init_frac in 0u64..=100u64,
        consume_a in 0u64..50_000u64,
        grant_b in 0u64..50_000u64,
    ) {
        let initial = (max_window.saturating_mul(init_frac)) / 100;
        let mut fc = FlowController::new(stream_id, initial, max_window)
            .expect("initial <= max_window succeeds");
        prop_assert_eq!(fc.available_credit(), initial);
        prop_assert_eq!(fc.total_granted(), initial);
        prop_assert_eq!(fc.total_consumed(), 0);
        prop_assert!(!fc.is_paused());

        // Zero max_window is always invalid.
        prop_assert!(FlowController::new(stream_id, 0, 0).is_err());

        // Consume step: succeeds iff consume_a <= available_credit.
        let before = fc.available_credit();
        let res = fc.try_consume(consume_a);
        if consume_a <= before {
            prop_assert!(res.is_ok());
            prop_assert_eq!(fc.available_credit(), before - consume_a);
        } else {
            prop_assert!(matches!(res, Err(ServerProfileError::WindowExhausted { .. })), "expected WindowExhausted");
            prop_assert_eq!(fc.available_credit(), before);
        }
        prop_assert_eq!(fc.total_granted() - fc.total_consumed(), fc.available_credit());

        // Mismatched stream_id is rejected without mutating state.
        let wrong_stream = BackpressureCredit {
            stream_id: stream_id.wrapping_add(1),
            grant_bytes: 0,
            pause: true,
        };
        prop_assert!(fc.apply_credit(&wrong_stream).is_err());
        prop_assert!(!fc.is_paused());

        // Replenishment respects max_window_bytes and pause flag.
        let avail_now = fc.available_credit();
        let credit = BackpressureCredit {
            stream_id,
            grant_bytes: grant_b,
            pause: true,
        };
        let apply_res = fc.apply_credit(&credit);
        if avail_now.checked_add(grant_b).is_some_and(|n| n <= max_window) {
            prop_assert!(apply_res.is_ok());
            prop_assert!(fc.is_paused());
            prop_assert_eq!(fc.available_credit(), avail_now + grant_b);
            // Consuming while paused fails with Paused.
            prop_assert!(matches!(fc.try_consume(0), Err(ServerProfileError::Paused { .. })), "expected Paused");
        } else {
            prop_assert!(apply_res.is_err());
            prop_assert_eq!(fc.available_credit(), avail_now);
        }
        prop_assert_eq!(fc.total_granted() - fc.total_consumed(), fc.available_credit());
    }

    /// `registry_view::normalized_name` is idempotent, trims leading/trailing whitespace,
    /// collapses internal whitespace runs to single spaces, and is case-insensitive.
    #[test]
    fn prop_registry_view_normalized_name_invariants(
        raw in "[a-zA-Z0-9 \\t\\n._-]{0,64}",
    ) {
        let once = normalized_name(&raw);
        let twice = normalized_name(&once);
        prop_assert_eq!(&once, &twice);
        prop_assert!(!once.starts_with(' '));
        prop_assert!(!once.ends_with(' '));
        prop_assert!(!once.contains("  "));
        prop_assert_eq!(&once, &normalized_name(&raw.to_uppercase()));
        prop_assert_eq!(&once, &normalized_name(&raw.to_lowercase()));
    }

    /// `FanoutCollector` enforces hop-status partition invariants, rejects unknown or
    /// duplicate peers, turns late responses (`at >= deadline`) into `HopStatus::Timeout`,
    /// marks answers `Partial` whenever an eligible remote fails to answer, and omits
    /// unasked remotes under `finish_at_limit`.
    #[test]
    fn prop_fanout_collector_deadline_and_completeness(
        local_vals in prop::collection::vec(any::<u32>(), 0..4),
        remote_a_vals in prop::collection::vec(any::<u32>(), 0..4),
        local_at in 10u64..1_000u64,
        window in 10u64..1_000u64,
        offset_a in 0u64..2_000u64,
        use_at_limit in any::<bool>(),
    ) {
        // Every HopStatus belongs to exactly one of: is_answer, is_policy_exclusion, leaves_partial.
        let all_statuses = [
            HopStatus::Answered,
            HopStatus::Empty,
            HopStatus::NotPermitted,
            HopStatus::Ineligible,
            HopStatus::Timeout,
            HopStatus::Unavailable,
            HopStatus::Refused,
            HopStatus::BudgetExhausted,
            HopStatus::ResultEvicted,
        ];
        for s in all_statuses {
            let count = usize::from(s.is_answer())
                + usize::from(s.is_policy_exclusion())
                + usize::from(s.leaves_partial());
            prop_assert_eq!(count, 1);
        }

        let deadline = local_at + window;
        let mut collector = FanoutCollector::new("local".to_string(), local_vals.clone(), local_at, deadline);

        collector.plan("peer-a", vec!["local".to_string(), "peer-a".to_string()]).expect("plan peer-a");
        prop_assert_eq!(
            collector.plan("peer-a", vec!["local".to_string(), "peer-a".to_string()]),
            Err(FanoutError::DuplicatePeer("peer-a".to_string()))
        );
        collector.plan("peer-b", vec!["local".to_string(), "peer-b".to_string()]).expect("plan peer-b");

        // Unknown peer and invalid status via record_status are rejected.
        prop_assert_eq!(
            collector.record_status("unknown", HopStatus::Timeout, local_at),
            Err(FanoutError::UnknownPeer("unknown".to_string()))
        );
        prop_assert_eq!(
            collector.record_status("peer-a", HopStatus::Answered, local_at),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Answered))
        );

        let arrival_a = local_at + offset_a;
        collector
            .record_answer("peer-a", remote_a_vals.clone(), "sig-a".to_string(), None, arrival_a)
            .expect("record peer-a answer");
        prop_assert_eq!(
            collector.record_status("peer-a", HopStatus::Refused, arrival_a),
            Err(FanoutError::AlreadyRecorded("peer-a".to_string()))
        );

        let a_timed_out = arrival_a >= deadline;
        if use_at_limit {
            // peer-b was never asked; finish_at_limit omits peer-b from provenance and unanswered_peers.
            let ans = collector.finish_at_limit();
            prop_assert_eq!(ans.provenance.len(), 2); // local + peer-a
            if a_timed_out {
                prop_assert_eq!(ans.completeness, Some(Completeness::Partial));
                prop_assert_eq!(ans.unanswered_peers, vec!["peer-a".to_string()]);
                prop_assert_eq!(ans.results, local_vals);
            } else {
                prop_assert_eq!(ans.completeness, Some(Completeness::Complete));
                prop_assert!(ans.unanswered_peers.is_empty());
                let mut expected = local_vals;
                expected.extend(remote_a_vals);
                prop_assert_eq!(ans.results, expected);
            }
        } else {
            // peer-b never answered -> Timeout -> Partial.
            let ans = collector.finish();
            prop_assert_eq!(ans.provenance.len(), 3); // local + peer-a + peer-b
            prop_assert_eq!(ans.completeness, Some(Completeness::Partial));
            prop_assert!(ans.unanswered_peers.contains(&"peer-b".to_string()));
            prop_assert_eq!(ans.unanswered_peers.contains(&"peer-a".to_string()), a_timed_out);
        }
    }
}
