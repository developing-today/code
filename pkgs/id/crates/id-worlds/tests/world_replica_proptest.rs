#![allow(missing_docs)]

use id_worlds::world::{
    MAX_JOURNAL_VERSION, PROMOTION_POLICY_NEVER_PROMOTE, PromotionPolicy, ReplicaCursor,
    ReplicaFreshness, ReplicaLagState, ReplicaStaleness, ReplicaStatus, WriterHead,
    inspect_replica_cursor, parse_replica_journal,
};
use proptest::prelude::*;

fn lower_hex_64() -> impl Strategy<Value = String> {
    proptest::collection::vec(prop_oneof![b'0'..=b'9', b'a'..=b'f'], 64)
        .prop_map(|bytes| String::from_utf8(bytes).unwrap_or_default())
}

fn non_empty_world_id() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._-]{1,48}"
}

fn valid_cursor() -> impl Strategy<Value = ReplicaCursor> {
    (1_u64..=100_000, any::<u64>(), 1_u32..=MAX_JOURNAL_VERSION).prop_map(
        |(entries, sequence, header_version)| ReplicaCursor {
            entries,
            sequence,
            header_version,
        },
    )
}

fn arb_lag_state() -> impl Strategy<Value = ReplicaLagState> {
    prop_oneof![
        Just(ReplicaLagState::CaughtUp),
        Just(ReplicaLagState::Behind),
        Just(ReplicaLagState::AheadOrDiverged),
        Just(ReplicaLagState::SequenceDiverged),
    ]
}

proptest! {
    #[test]
    fn promotion_policy_is_always_never_promote_and_rejects_other_values(
        bad in "[a-z_]{1,32}".prop_filter("must not be never_promote", |s| s != PROMOTION_POLICY_NEVER_PROMOTE)
    ) {
        let policy = PromotionPolicy::default();
        prop_assert_eq!(policy, PromotionPolicy::NeverPromote);
        prop_assert_eq!(policy.as_str(), PROMOTION_POLICY_NEVER_PROMOTE);
        prop_assert_eq!(format!("{policy}"), PROMOTION_POLICY_NEVER_PROMOTE);

        let encoded = serde_json::to_string(&policy);
        prop_assert!(encoded.is_ok());
        if let Ok(json_str) = encoded {
            prop_assert_eq!(json_str.as_str(), "\"never_promote\"");
            let decoded: Result<PromotionPolicy, _> = serde_json::from_str(&json_str);
            prop_assert_eq!(decoded.ok(), Some(PromotionPolicy::NeverPromote));
        }

        let bad_json = serde_json::to_string(&bad);
        if let Ok(raw) = bad_json {
            let parsed: Result<PromotionPolicy, _> = serde_json::from_str(&raw);
            prop_assert!(parsed.is_err());
        }
    }

    #[test]
    fn replica_lag_state_display_and_serde_roundtrip(state in arb_lag_state()) {
        let expected = match state {
            ReplicaLagState::CaughtUp => "caught_up",
            ReplicaLagState::Behind => "behind",
            ReplicaLagState::AheadOrDiverged => "ahead_or_diverged",
            ReplicaLagState::SequenceDiverged => "sequence_diverged",
        };
        prop_assert_eq!(state.as_str(), expected);
        prop_assert_eq!(format!("{state}"), expected);

        let encoded = serde_json::to_string(&state);
        prop_assert!(encoded.is_ok());
        if let Ok(json_str) = encoded {
            let decoded: Result<ReplicaLagState, _> = serde_json::from_str(&json_str);
            prop_assert_eq!(decoded.ok(), Some(state));
        }
    }

    #[test]
    fn replica_status_validate_accepts_well_formed_and_roundtrips(
        world_id in non_empty_world_id(),
        cursor in valid_cursor(),
        source_key in proptest::option::of(lower_hex_64()),
        verified_at in proptest::option::of(any::<u64>()),
        digest in proptest::option::of(lower_hex_64()),
    ) {
        let mut status = ReplicaStatus::new(world_id.clone(), cursor);
        if let Some(ref key) = source_key {
            status = status.with_source_key_hex(key.clone());
        }
        if let Some(ts) = verified_at {
            status = status.with_verified_at_unix_secs(ts);
        }
        if let Some(ref d) = digest {
            status = status.with_journal_digest(d.clone());
        }

        prop_assert!(status.is_replica);
        prop_assert_eq!(status.promotion_policy, PromotionPolicy::NeverPromote);
        prop_assert!(status.validate().is_ok());

        let encoded = serde_json::to_string(&status);
        prop_assert!(encoded.is_ok());
        if let Ok(json_str) = encoded {
            let decoded: Result<ReplicaStatus, _> = serde_json::from_str(&json_str);
            prop_assert_eq!(decoded.ok(), Some(status));
        }

        let freshness = ReplicaFreshness {
            verified_through_sequence: cursor.sequence,
        };
        prop_assert_eq!(freshness.verified_through_sequence, cursor.sequence);
    }

    #[test]
    fn replica_status_validate_rejects_invalid_fields(
        cursor in valid_cursor(),
        bad_version_high in (MAX_JOURNAL_VERSION + 1)..=u32::MAX,
        bad_hex_len in (0_usize..128).prop_filter("not 64", |&n| n != 64),
    ) {
        let empty_world = ReplicaStatus::new("", cursor);
        prop_assert!(empty_world.validate().is_err());

        let mut not_replica = ReplicaStatus::new("world-a", cursor);
        not_replica.is_replica = false;
        prop_assert!(not_replica.validate().is_err());

        let zero_entries = ReplicaStatus::new(
            "world-a",
            ReplicaCursor {
                entries: 0,
                ..cursor
            },
        );
        prop_assert!(zero_entries.validate().is_err());

        let version_zero = ReplicaStatus::new(
            "world-a",
            ReplicaCursor {
                header_version: 0,
                ..cursor
            },
        );
        prop_assert!(version_zero.validate().is_err());

        let version_too_high = ReplicaStatus::new(
            "world-a",
            ReplicaCursor {
                header_version: bad_version_high,
                ..cursor
            },
        );
        prop_assert!(version_too_high.validate().is_err());

        let bad_hex = "a".repeat(bad_hex_len);
        let bad_key = ReplicaStatus::new("world-a", cursor).with_source_key_hex(bad_hex.clone());
        prop_assert!(bad_key.validate().is_err());

        let bad_digest = ReplicaStatus::new("world-a", cursor).with_journal_digest(bad_hex);
        prop_assert!(bad_digest.validate().is_err());

        let uppercase_hex = "A".repeat(64);
        let upper_key = ReplicaStatus::new("world-a", cursor).with_source_key_hex(uppercase_hex);
        prop_assert!(upper_key.validate().is_err());
    }

    #[test]
    fn compute_lag_is_underflow_free_and_matches_classification_rules(
        cursor in valid_cursor(),
        writer_entries in any::<u64>(),
        writer_seq in proptest::option::of(any::<u64>()),
        replica_digest in proptest::option::of(lower_hex_64()),
        writer_digest in proptest::option::of(lower_hex_64()),
    ) {
        let mut status = ReplicaStatus::new("world-lag", cursor);
        if let Some(ref rd) = replica_digest {
            status = status.with_journal_digest(rd.clone());
        }
        let mut head = WriterHead::new(writer_entries, writer_seq);
        if let Some(ref wd) = writer_digest {
            head = head.with_journal_digest(wd.clone());
        }

        let lag = status.compute_lag(&head);
        prop_assert_eq!(lag.writer_entries, writer_entries);
        prop_assert_eq!(lag.writer_sequence, writer_seq);
        prop_assert_eq!(lag.lag_entries, writer_entries.saturating_sub(cursor.entries));
        prop_assert_eq!(lag.ahead_entries, cursor.entries.saturating_sub(writer_entries));
        prop_assert_eq!(
            lag.behind_sequence,
            writer_seq.and_then(|ws| ws.checked_sub(cursor.sequence))
        );
        prop_assert!(lag.lag_entries == 0 || lag.ahead_entries == 0);

        let digest_mismatch = matches!(
            (replica_digest.as_deref(), writer_digest.as_deref()),
            (Some(r), Some(w)) if r != w
        );
        let expected_state = match cursor.entries.cmp(&writer_entries) {
            std::cmp::Ordering::Equal => {
                if writer_seq.is_some_and(|ws| ws != cursor.sequence) {
                    ReplicaLagState::SequenceDiverged
                } else if digest_mismatch {
                    ReplicaLagState::AheadOrDiverged
                } else {
                    ReplicaLagState::CaughtUp
                }
            }
            std::cmp::Ordering::Less => {
                if writer_seq.is_some_and(|ws| cursor.sequence > ws) {
                    ReplicaLagState::SequenceDiverged
                } else {
                    ReplicaLagState::Behind
                }
            }
            std::cmp::Ordering::Greater => {
                if writer_seq.is_some_and(|ws| cursor.sequence < ws) {
                    ReplicaLagState::SequenceDiverged
                } else {
                    ReplicaLagState::AheadOrDiverged
                }
            }
        };
        prop_assert_eq!(lag.state, expected_state);
    }

    #[test]
    fn writer_head_from_cursor_is_caught_up_and_staleness_roundtrips(
        world_id in non_empty_world_id(),
        cursor in valid_cursor(),
        digest in proptest::option::of(lower_hex_64()),
    ) {
        let mut status = ReplicaStatus::new(world_id, cursor);
        let mut head = WriterHead::from_cursor(cursor);
        if let Some(ref d) = digest {
            status = status.with_journal_digest(d.clone());
            head = head.with_journal_digest(d.clone());
        }

        let staleness = status.staleness_against(&head);
        prop_assert_eq!(&staleness.status, &status);
        prop_assert!(staleness.lag.is_some());
        if let Some(ref lag) = staleness.lag {
            prop_assert_eq!(lag.state, ReplicaLagState::CaughtUp);
            prop_assert_eq!(lag.lag_entries, 0);
            prop_assert_eq!(lag.ahead_entries, 0);
            prop_assert_eq!(lag.behind_sequence, Some(0));
        }

        let encoded = serde_json::to_string(&staleness);
        prop_assert!(encoded.is_ok());
        if let Ok(json_str) = encoded {
            let decoded: Result<ReplicaStaleness, _> = serde_json::from_str(&json_str);
            prop_assert_eq!(decoded.ok(), Some(staleness));
        }
    }

    #[test]
    fn parse_and_inspect_replica_journal_reject_arbitrary_corrupt_bytes(
        world_id in non_empty_world_id(),
        bytes in proptest::collection::vec(any::<u8>(), 0..256),
    ) {
        prop_assert!(parse_replica_journal(&bytes, &world_id).is_err());
        prop_assert!(inspect_replica_cursor(&world_id, &bytes).is_err());
    }
}
