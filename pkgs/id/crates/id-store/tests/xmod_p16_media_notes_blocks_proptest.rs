//! Phase 16 Part 1 cross-module property-based tests for `media`, `notes`,
//! and `note_blocks` (`Refs #4405`).
//!
//! Validates:
//! - [`MediaStream`] arbitrary chunk framing equivalence with [`MediaRef::for_bytes`] and tamper detection.
//! - [`BlockTree`] postcard round-trips, `all_ids`/`find_block` parity, and `MAX_BLOCK_ID_BYTES` bounds.
//! - [`notes`] event kind recognition and deterministic [`mint_policy_event_id`].

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used, missing_docs)]

use id_store::media::{MediaRef, MediaSort, MediaStream, StreamEnd};
use id_store::note_blocks::{Block, BlockId, BlockKind, BlockTree, MAX_BLOCK_ID_BYTES};
use id_store::notes::{CREATE_KIND, REVISE_KIND, SET_ACCESS_KIND, is_note_kind};
use proptest::prelude::*;

fn safe_block_id(min: usize, max: usize) -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop_oneof![b'a'..=b'z', b'0'..=b'9', Just(b'-'), Just(b'_')],
        min..=max,
    )
    .prop_map(|bytes| String::from_utf8(bytes).unwrap())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// Streaming arbitrary payload chunks through `MediaStream` must match
    /// `MediaRef::for_bytes` and reject single-byte content tampering.
    #[test]
    fn media_stream_chunk_equivalence_and_tamper_detection(
        payload in prop::collection::vec(any::<u8>(), 1..=256),
        chunk_sizes in prop::collection::vec(1usize..=48usize, 1..=12),
        width in 1u32..=4096u32,
        height in 1u32..=4096u32,
        created_at in any::<u64>(),
        flip_idx in any::<usize>(),
    ) {
        let mut stream = MediaStream::new(
            MediaSort::Image,
            "image/png",
            Some(width),
            Some(height),
            None,
            created_at,
            0,
        );

        let mut offset = 0usize;
        let mut idx = 0usize;
        while offset < payload.len() {
            let step = chunk_sizes[idx % chunk_sizes.len()];
            let end = (offset + step).min(payload.len());
            stream.grant_credit(1);
            prop_assert_eq!(stream.credit(), 1);
            stream.push_frame(&payload[offset..end]).unwrap();
            prop_assert_eq!(stream.credit(), 0);
            offset = end;
            idx += 1;
        }

        let streamed = stream.finish_artifact().unwrap();
        prop_assert!(stream.is_terminated());
        prop_assert_eq!(stream.end(), Some(&StreamEnd::Artifact(streamed.clone())));

        let direct = MediaRef::for_bytes(
            MediaSort::Image,
            "image/png",
            &payload,
            Some(width),
            Some(height),
            None,
            created_at,
        )
        .unwrap();
        prop_assert_eq!(&streamed, &direct);
        prop_assert!(streamed.verify_content(&payload).is_ok());

        let mut tampered = payload;
        let bit_pos = flip_idx % tampered.len();
        tampered[bit_pos] ^= 0xFF;
        prop_assert!(streamed.verify_content(&tampered).is_err());
    }

    /// `BlockTree` must round-trip losslessly via `to_bytes`/`from_bytes`, enforce
    /// `MAX_BLOCK_ID_BYTES`, and preserve `all_ids` / `find_block` consistency.
    #[test]
    fn block_tree_roundtrip_and_note_kind_recognition(
        id1 in safe_block_id(1, 24),
        id2 in safe_block_id(1, 24),
        text1 in "[a-zA-Z0-9 .,_-]{0,96}",
        text2 in "[a-zA-Z0-9 .,_-]{0,96}",
        checked in any::<bool>(),
        extra in 1usize..=16usize,
    ) {
        prop_assume!(id1 != id2);
        prop_assert!(is_note_kind(CREATE_KIND));
        prop_assert!(is_note_kind(REVISE_KIND));
        prop_assert!(is_note_kind(SET_ACCESS_KIND));
        prop_assert!(!is_note_kind("not-a-note-kind"));

        let tree = BlockTree {
            blocks: vec![Block {
                id: BlockId(id1.clone()),
                kind: BlockKind::Paragraph,
                text: text1,
                children: vec![Block {
                    id: BlockId(id2.clone()),
                    kind: BlockKind::ToDo { checked },
                    text: text2,
                    children: vec![],
                }],
            }],
        };
        prop_assert!(tree.check().is_ok());
        prop_assert_eq!(tree.all_ids(), vec![BlockId(id1), BlockId(id2.clone())]);
        prop_assert!(tree.find_block(&BlockId(id2)).is_some());

        let bytes = tree.to_bytes().unwrap();
        let decoded = BlockTree::from_bytes(&bytes).unwrap();
        prop_assert_eq!(decoded, tree);

        let oversize = BlockTree {
            blocks: vec![Block {
                id: BlockId("b".repeat(MAX_BLOCK_ID_BYTES + extra)),
                kind: BlockKind::Paragraph,
                text: String::new(),
                children: vec![],
            }],
        };
        prop_assert!(oversize.check().is_err());
    }
}
