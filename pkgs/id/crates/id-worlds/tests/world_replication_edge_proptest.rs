//! Property-based edge-case tests for `id_worlds::world::replication`
//! cursor chaining, payload splitting, and digest invariants.

use id_worlds::world::{
    MAX_REPLICATION_PAYLOAD_BYTES, ReplicationCursor, ReplicationError, ReplicationKind,
    advance_cursor, chain_base_cursor, chain_payload, frame_digest, payload_digest,
    split_entry_payload,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn chain_base_cursor_domain_separation_and_entries_ahead(
        world_id in "[a-z0-9_-]{1,24}",
        source in any::<[u8; 32]>(),
        header_version in any::<u32>(),
        flip_idx in 0usize..32usize,
        entries in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..48), 1..8),
    ) {
        let base = chain_base_cursor(&world_id, &source, header_version);
        prop_assert!(base.is_base());
        prop_assert_eq!(base.ordinal, 0);
        prop_assert_eq!(base.entries_ahead_of(&base), Some(0));

        let next_ver_base = chain_base_cursor(&world_id, &source, header_version.wrapping_add(1));
        prop_assert_ne!(base.digest, next_ver_base.digest);

        let mut flipped_source = source;
        if let Some(slot) = flipped_source.get_mut(flip_idx) {
            *slot ^= 0x01;
        }
        let flipped_base = chain_base_cursor(&world_id, &flipped_source, header_version);
        prop_assert_ne!(base.digest, flipped_base.digest);

        let mut cur = base;
        for entry in &entries {
            cur = advance_cursor(cur, entry);
        }
        let count = u64::try_from(entries.len()).unwrap_or(0);
        prop_assert!(!cur.is_base());
        prop_assert_eq!(cur.ordinal, count);
        prop_assert_eq!(cur.entries_ahead_of(&base), Some(count));
        prop_assert_eq!(base.entries_ahead_of(&cur), None);

        let encoded = serde_json::to_string(&cur);
        prop_assert!(encoded.is_ok());
        if let Ok(json) = encoded {
            let decoded: Result<ReplicationCursor, _> = serde_json::from_str(&json);
            prop_assert!(decoded.is_ok());
            if let Ok(round_tripped) = decoded {
                prop_assert_eq!(round_tripped, cur);
            }
        }
    }

    #[test]
    fn advance_cursor_is_boundary_sensitive(
        world_id in "[a-z0-9_-]{1,16}",
        source in any::<[u8; 32]>(),
        header_version in any::<u32>(),
        a in prop::collection::vec(any::<u8>(), 1..32),
        b in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        let base = chain_base_cursor(&world_id, &source, header_version);
        let two_step = advance_cursor(advance_cursor(base, &a), &b);
        let mut concat = Vec::with_capacity(a.len() + b.len());
        concat.extend_from_slice(&a);
        concat.extend_from_slice(&b);
        let one_step = advance_cursor(base, &concat);

        prop_assert_eq!(two_step.ordinal, 2);
        prop_assert_eq!(one_step.ordinal, 1);
        prop_assert_ne!(two_step.digest, one_step.digest);
    }

    #[test]
    fn split_entry_payload_preserves_exact_concatenation_and_bounds(
        lines in prop::collection::vec("[a-zA-Z0-9_:, ]{1,64}", 1..16),
    ) {
        let empty = split_entry_payload(&[]);
        prop_assert!(empty.is_ok());
        if let Ok(chunks) = empty {
            prop_assert!(chunks.is_empty());
        }

        let mut joined = Vec::new();
        for line in &lines {
            joined.extend_from_slice(line.as_bytes());
            joined.push(b'\n');
        }

        let split = split_entry_payload(&joined);
        prop_assert!(split.is_ok());
        if let Ok(chunks) = split {
            prop_assert!(!chunks.is_empty());
            let mut reassembled = Vec::with_capacity(joined.len());
            for chunk in &chunks {
                prop_assert!(chunk.ends_with(b"\n"));
                prop_assert!(chunk.len() <= MAX_REPLICATION_PAYLOAD_BYTES);
                reassembled.extend_from_slice(chunk);
            }
            prop_assert_eq!(reassembled.as_slice(), joined.as_slice());
        }

        if let Some(without_newline) = joined.strip_suffix(b"\n") {
            let err = split_entry_payload(without_newline);
            prop_assert!(matches!(err, Err(ReplicationError::MalformedPayload)));
        }
    }

    #[test]
    fn chain_payload_and_digests_reject_malformed_and_are_deterministic(
        world_id in "[a-z0-9_-]{1,16}",
        source in any::<[u8; 32]>(),
        header_version in any::<u32>(),
        raw in prop::collection::vec(any::<u8>(), 1..64),
        flip_idx in 0usize..64usize,
    ) {
        let base = chain_base_cursor(&world_id, &source, header_version);
        let empty_chain = chain_payload(base, &[]);
        prop_assert!(empty_chain.is_ok());
        if let Ok(unchanged) = empty_chain {
            prop_assert_eq!(unchanged, base);
        }

        let mut no_nl = raw.clone();
        if no_nl.ends_with(b"\n") {
            no_nl.push(b'x');
        }
        let err = chain_payload(base, &no_nl);
        prop_assert!(matches!(err, Err(ReplicationError::MalformedPayload)));

        let fd1 = frame_digest(&raw);
        let fd2 = frame_digest(&raw);
        let pd1 = payload_digest(&raw);
        let pd2 = payload_digest(&raw);
        prop_assert_eq!(fd1, fd2);
        prop_assert_eq!(pd1, pd2);

        let mut flipped = raw;
        let idx = flip_idx % flipped.len();
        if let Some(slot) = flipped.get_mut(idx) {
            *slot ^= 0x80;
        }
        prop_assert_ne!(fd1, frame_digest(&flipped));
        prop_assert_ne!(pd1, payload_digest(&flipped));

        prop_assert!(ReplicationKind::Snapshot.carries_journal_entries());
        prop_assert!(ReplicationKind::Tail.carries_journal_entries());
        prop_assert!(!ReplicationKind::Snapshot.is_sidecar_chunk());
        prop_assert!(!ReplicationKind::Tail.is_terminal());
    }
}
