//! Property-based tests for `id_worlds::world` replica status, lag accounting,
//! promotion policy fail-closed parsing, and replica cursor inspection.

use id_worlds::world::{
    JournalEntry, MAX_JOURNAL_VERSION, PROMOTION_POLICY_NEVER_PROMOTE, PromotionPolicy,
    ReplicaCursor, ReplicaLagState, ReplicaStatus, WriterHead, inspect_replica_cursor,
    parse_replica_journal,
};
use proptest::prelude::*;

fn valid_world_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,24}"
}

fn valid_hex64() -> impl Strategy<Value = String> {
    "[0-9a-f]{64}"
}

proptest! {
    #[test]
    fn prop_promotion_policy_fail_closed_deserialization(raw in "[a-z0-9_-]{0,32}") {
        prop_assume!(raw != PROMOTION_POLICY_NEVER_PROMOTE);
        let Ok(quoted) = serde_json::to_string(&raw) else {
            return Err(TestCaseError::fail("failed to serialize candidate string"));
        };
        let parsed: Result<PromotionPolicy, _> = serde_json::from_str(&quoted);
        prop_assert!(parsed.is_err());

        let policy = PromotionPolicy::NeverPromote;
        prop_assert_eq!(policy.as_str(), PROMOTION_POLICY_NEVER_PROMOTE);
        prop_assert_eq!(policy.to_string(), PROMOTION_POLICY_NEVER_PROMOTE);
        let Ok(wire) = serde_json::to_string(&policy) else {
            return Err(TestCaseError::fail("failed to serialize PromotionPolicy"));
        };
        let Ok(roundtripped): Result<PromotionPolicy, _> = serde_json::from_str(&wire) else {
            return Err(TestCaseError::fail("failed to deserialize valid PromotionPolicy"));
        };
        prop_assert_eq!(roundtripped, PromotionPolicy::NeverPromote);
    }

    #[test]
    fn prop_replica_status_valid_and_invalid_bounds(
        world_id in valid_world_id(),
        entries in 1u64..=10_000u64,
        sequence in 0u64..=10_000u64,
        header_version in 1u32..=MAX_JOURNAL_VERSION,
        source_key in valid_hex64(),
        digest in valid_hex64(),
        verified_at in 1u64..=2_000_000_000u64,
    ) {
        let cursor = ReplicaCursor {
            entries,
            sequence,
            header_version,
        };
        let status = ReplicaStatus::new(world_id.clone(), cursor)
            .with_source_key_hex(source_key)
            .with_verified_at_unix_secs(verified_at)
            .with_journal_digest(digest);

        prop_assert!(status.validate().is_ok());

        let Ok(encoded) = serde_json::to_string(&status) else {
            return Err(TestCaseError::fail("failed to serialize ReplicaStatus"));
        };
        let Ok(decoded): Result<ReplicaStatus, _> = serde_json::from_str(&encoded) else {
            return Err(TestCaseError::fail("failed to deserialize ReplicaStatus"));
        };
        prop_assert_eq!(decoded, status.clone());

        let mut empty_world = status.clone();
        empty_world.world_id.clear();
        prop_assert!(empty_world.validate().is_err());

        let mut not_replica = status.clone();
        not_replica.is_replica = false;
        prop_assert!(not_replica.validate().is_err());

        let mut zero_entries = status.clone();
        zero_entries.cursor.entries = 0;
        prop_assert!(zero_entries.validate().is_err());

        let mut zero_ver = status.clone();
        zero_ver.cursor.header_version = 0;
        prop_assert!(zero_ver.validate().is_err());

        let mut too_high_ver = status.clone();
        too_high_ver.cursor.header_version = MAX_JOURNAL_VERSION.saturating_add(1);
        prop_assert!(too_high_ver.validate().is_err());

        let bad_hex = ReplicaStatus::new(world_id, cursor).with_source_key_hex("ABCDEF");
        prop_assert!(bad_hex.validate().is_err());
    }

    #[test]
    fn prop_compute_lag_state_and_arithmetic_invariants(
        world_id in valid_world_id(),
        replica_entries in 1u64..=5_000u64,
        replica_seq in 0u64..=5_000u64,
        writer_entries in 1u64..=5_000u64,
        writer_seq in proptest::option::of(0u64..=5_000u64),
    ) {
        let cursor = ReplicaCursor {
            entries: replica_entries,
            sequence: replica_seq,
            header_version: MAX_JOURNAL_VERSION,
        };
        let status = ReplicaStatus::new(world_id, cursor);

        // Against its own cursor head, lag must always be CaughtUp with zeros.
        let self_head = WriterHead::from_cursor(cursor);
        let self_lag = status.compute_lag(&self_head);
        prop_assert_eq!(self_lag.state, ReplicaLagState::CaughtUp);
        prop_assert_eq!(self_lag.state.as_str(), "caught_up");
        prop_assert_eq!(self_lag.lag_entries, 0);
        prop_assert_eq!(self_lag.ahead_entries, 0);
        prop_assert_eq!(self_lag.behind_sequence, Some(0));

        let head = WriterHead::new(writer_entries, writer_seq);
        let lag = status.compute_lag(&head);
        prop_assert_eq!(lag.writer_entries, writer_entries);
        prop_assert_eq!(lag.writer_sequence, writer_seq);
        prop_assert_eq!(lag.lag_entries, writer_entries.saturating_sub(replica_entries));
        prop_assert_eq!(lag.ahead_entries, replica_entries.saturating_sub(writer_entries));
        // `behind_sequence` is now a checked difference: it is `None`
        // when the writer's sequence is behind the replica's, where no
        // meaningful "behind" amount exists.
        prop_assert_eq!(
            lag.behind_sequence,
            writer_seq.and_then(|w_seq| w_seq.checked_sub(replica_seq))
        );

        // The current lag state machine cross-checks entries and
        // sequence: a sequence running against the entry comparison is
        // divergence, whichever side has more entries.
        let expected_state = match replica_entries.cmp(&writer_entries) {
            std::cmp::Ordering::Greater => {
                if writer_seq.is_some_and(|w_seq| replica_seq < w_seq) {
                    ReplicaLagState::SequenceDiverged
                } else {
                    ReplicaLagState::AheadOrDiverged
                }
            }
            std::cmp::Ordering::Less => {
                if writer_seq.is_some_and(|w_seq| replica_seq > w_seq) {
                    ReplicaLagState::SequenceDiverged
                } else {
                    ReplicaLagState::Behind
                }
            }
            std::cmp::Ordering::Equal => {
                match writer_seq {
                    Some(w_seq) if w_seq != replica_seq => ReplicaLagState::SequenceDiverged,
                    _ => ReplicaLagState::CaughtUp,
                }
            }
        };
        prop_assert_eq!(lag.state, expected_state);
        prop_assert_eq!(lag.state.to_string(), lag.state.as_str());

        let staleness = status.staleness_against(&head);
        prop_assert_eq!(staleness.status, status);
        prop_assert_eq!(staleness.lag, Some(lag));
    }

    #[test]
    fn prop_parse_and_inspect_replica_cursor_header_and_rejection(
        world_id in valid_world_id(),
        other_world_id in valid_world_id(),
        version in 1u32..=MAX_JOURNAL_VERSION,
    ) {
        let header = JournalEntry::Created {
            world_id: world_id.clone(),
            version,
        };
        let Ok(mut line) = serde_json::to_string(&header) else {
            return Err(TestCaseError::fail("failed to serialize Created header"));
        };
        line.push('\n');

        let Ok(parsed) = parse_replica_journal(line.as_bytes(), &world_id) else {
            return Err(TestCaseError::fail("valid Created journal line should parse"));
        };
        prop_assert_eq!(parsed.len(), 1);

        let Ok(cursor) = inspect_replica_cursor(&world_id, line.as_bytes()) else {
            return Err(TestCaseError::fail("valid Created journal line should yield cursor"));
        };
        prop_assert_eq!(
            cursor,
            ReplicaCursor {
                entries: 1,
                sequence: 0,
                header_version: version,
            }
        );

        // Wrong world ID must fail closed.
        if other_world_id != world_id {
            prop_assert!(parse_replica_journal(line.as_bytes(), &other_world_id).is_err());
            prop_assert!(inspect_replica_cursor(&other_world_id, line.as_bytes()).is_err());
        }

        // Duplicate Created header must fail closed.
        let mut duplicated = line.clone();
        duplicated.push_str(&line);
        prop_assert!(parse_replica_journal(duplicated.as_bytes(), &world_id).is_err());

        // Unsupported version (0 or > MAX_JOURNAL_VERSION) must fail closed.
        let bad_ver_header = JournalEntry::Created {
            world_id: world_id.clone(),
            version: MAX_JOURNAL_VERSION.saturating_add(1),
        };
        let Ok(mut bad_line) = serde_json::to_string(&bad_ver_header) else {
            return Err(TestCaseError::fail("failed to serialize out-of-range version header"));
        };
        bad_line.push('\n');
        prop_assert!(parse_replica_journal(bad_line.as_bytes(), &world_id).is_err());
    }
}
