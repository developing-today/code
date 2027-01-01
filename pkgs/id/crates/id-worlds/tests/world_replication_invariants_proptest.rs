//! Property-based invariant tests for world replication.
//!
//! Covers `ReplicationCursor` base/ahead-of invariants,
//! `chain_base_cursor` determinism and domain sensitivity,
//! `advance_cursor` ordinal progression and entry-split sensitivity,
//! `frame_digest` determinism, `split_entry_payload` boundary checks, and
//! `ReplicationKind` mutually exclusive predicates. The `replication`
//! module itself is private; these use its public re-exports at
//! `id_worlds::world`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_worlds::world::{
    MAX_REPLICATION_PAYLOAD_BYTES, ReplicationError, ReplicationKind, advance_cursor,
    chain_base_cursor, frame_digest, split_entry_payload,
};
use proptest::prelude::*;

fn arb_kind() -> impl Strategy<Value = ReplicationKind> {
    prop_oneof![
        Just(ReplicationKind::Snapshot),
        Just(ReplicationKind::Tail),
        Just(ReplicationKind::Directory),
        Just(ReplicationKind::Module),
        Just(ReplicationKind::Terminal),
    ]
}

proptest! {
    #[test]
    fn chain_base_cursor_is_deterministic_and_at_base(
        world_id in "[a-zA-Z0-9_-]{0,32}",
        source in any::<[u8; 32]>(),
        header_version in any::<u32>(),
    ) {
        let a = chain_base_cursor(&world_id, &source, header_version);
        let b = chain_base_cursor(&world_id, &source, header_version);
        prop_assert_eq!(a, b);
        prop_assert!(a.is_base());
        prop_assert_eq!(a.ordinal, 0);
        prop_assert_eq!(a.entries_ahead_of(&b), Some(0));
    }

    #[test]
    fn chain_base_cursor_changes_when_header_version_changes(
        world_id in "[a-zA-Z0-9_-]{1,24}",
        source in any::<[u8; 32]>(),
        v1 in any::<u32>(),
    ) {
        let v2 = v1.wrapping_add(1);
        let c1 = chain_base_cursor(&world_id, &source, v1);
        let c2 = chain_base_cursor(&world_id, &source, v2);
        prop_assert_ne!(c1.digest, c2.digest);
    }

    #[test]
    fn advance_cursor_increments_ordinal_and_tracks_entries_ahead(
        world_id in "[a-zA-Z0-9_-]{1,16}",
        source in any::<[u8; 32]>(),
        header_version in any::<u32>(),
        entries in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..32), 0..16),
    ) {
        let base = chain_base_cursor(&world_id, &source, header_version);
        let mut cur = base;
        for entry in &entries {
            let prev = cur;
            cur = advance_cursor(cur, entry);
            prop_assert!(!cur.is_base());
            prop_assert_eq!(cur.entries_ahead_of(&prev), Some(1));
            prop_assert_eq!(prev.entries_ahead_of(&cur), None);
        }
        let expected_len = u64::try_from(entries.len()).unwrap_or(u64::MAX);
        prop_assert_eq!(cur.ordinal, expected_len);
        prop_assert_eq!(cur.entries_ahead_of(&base), Some(expected_len));
    }

    #[test]
    fn frame_digest_is_deterministic_and_input_sensitive(
        a in prop::collection::vec(any::<u8>(), 0..64),
        b in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        prop_assert_eq!(frame_digest(&a), frame_digest(&a));
        if a != b {
            prop_assert_ne!(frame_digest(&a), frame_digest(&b));
        }
    }

    #[test]
    fn split_entry_payload_rejects_unterminated_non_empty_payload(
        mut bytes in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        if bytes.ends_with(b"\n") {
            bytes.push(b'x');
        }
        prop_assert_eq!(
            split_entry_payload(&bytes),
            Err(ReplicationError::MalformedPayload),
        );
    }

    #[test]
    fn split_entry_payload_round_trips_small_jsonl_lines(
        lines in prop::collection::vec("[a-zA-Z0-9 _:-]{0,32}", 0..24),
    ) {
        let mut payload = Vec::new();
        for line in &lines {
            payload.extend_from_slice(line.as_bytes());
            payload.push(b'\n');
        }
        let chunks = split_entry_payload(&payload);
        prop_assert!(chunks.is_ok());
        if let Ok(chunks) = chunks {
            let mut joined = Vec::new();
            for chunk in chunks {
                prop_assert!(chunk.len() <= MAX_REPLICATION_PAYLOAD_BYTES);
                prop_assert!(chunk.ends_with(b"\n"));
                joined.extend_from_slice(&chunk);
            }
            prop_assert_eq!(joined, payload);
        }
    }

    #[test]
    fn replication_kind_predicates_partition_variants(kind in arb_kind()) {
        let flags = [
            kind.carries_journal_entries(),
            kind.is_sidecar_chunk(),
            kind.is_terminal(),
        ];
        let count = flags.iter().filter(|f| **f).count();
        prop_assert_eq!(count, 1);
    }
}
