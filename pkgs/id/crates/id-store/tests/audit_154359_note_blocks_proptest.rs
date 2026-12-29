#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for [`id_store::note_blocks`]:
//! `BlockId` / `Block` / `BlockTree` validation, postcard `to_bytes` /
//! `from_bytes` round-trips, `MAX_BLOCK_DEPTH` & `MAX_BLOCK_TREE_BYTES`
//! limits, `TombstoneSet` derivation and non-reuse, `resolve_anchor`,
//! and `BlockMove` invariants.
//!
//! Producer batch `154359` (Refs #2048, #3814, #5839, #8218, #4405, #20785).

use id_store::note_blocks::{
    AnchorResolution, Block, BlockAnchor, BlockError, BlockId, BlockKind, BlockMove, BlockTree,
    MAX_BLOCK_DEPTH, MAX_BLOCK_ID_BYTES, MAX_BLOCK_TEXT_BYTES, MAX_BLOCK_TREE_BYTES, TombstoneSet,
    resolve_anchor,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn ascii_str(min_len: usize, max_len: usize) -> impl Strategy<Value = String> {
    prop::collection::vec(b'a'..=b'z', min_len..=max_len)
        .prop_map(|bytes| String::from_utf8(bytes).unwrap())
}

fn leaf_block(id: String, text: String, kind: BlockKind) -> Block {
    Block {
        id: BlockId(id),
        kind,
        text,
        children: Vec::new(),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn valid_block_trees_round_trip_through_postcard_and_preserve_order(
        ids in prop::collection::btree_set(ascii_str(1, 16), 1..12),
        texts in prop::collection::vec(ascii_str(0, 64), 12),
        heading_level in 1_u8..=6_u8,
    ) {
        let id_list: Vec<String> = ids.into_iter().collect();
        let blocks: Vec<Block> = id_list
            .iter()
            .enumerate()
            .map(|(i, id)| {
                let kind = match i % 4 {
                    0 => BlockKind::Paragraph,
                    1 => BlockKind::Heading { level: heading_level },
                    2 => BlockKind::ToDo { checked: i % 2 == 0 },
                    _ => BlockKind::ListItem,
                };
                leaf_block(id.clone(), texts[i % texts.len()].clone(), kind)
            })
            .collect();

        let tree = BlockTree { blocks };
        prop_assert!(tree.check().is_ok());

        let bytes = tree.to_bytes().unwrap();
        let decoded = BlockTree::from_bytes(&bytes).unwrap();
        prop_assert_eq!(decoded.clone(), tree);

        let all = decoded.all_ids();
        let expected_ids: Vec<BlockId> = id_list.into_iter().map(BlockId).collect();
        prop_assert_eq!(all, expected_ids.clone());

        for id in &expected_ids {
            prop_assert!(decoded.find_block(id).is_some());
        }
    }

    #[test]
    fn block_id_text_heading_and_depth_bounds_are_enforced(
        extra in 1_usize..32_usize,
        bad_level in prop_oneof![Just(0_u8), 7_u8..=255_u8],
    ) {
        // Empty ID and oversize ID fail check.
        prop_assert!(matches!(BlockId(String::new()).check(), Err(BlockError::BlockId(_))));
        prop_assert!(matches!(
            BlockId("a".repeat(MAX_BLOCK_ID_BYTES + extra)).check(),
            Err(BlockError::BlockId(_))
        ));

        // Oversize text fails check.
        let big_text_block = leaf_block(
            "b1".to_owned(),
            "x".repeat(MAX_BLOCK_TEXT_BYTES + extra),
            BlockKind::Paragraph,
        );
        prop_assert!(matches!(big_text_block.check(), Err(BlockError::Text(_))));

        // Invalid heading level fails check.
        let bad_heading = leaf_block(
            "b2".to_owned(),
            "title".to_owned(),
            BlockKind::Heading { level: bad_level },
        );
        prop_assert!(matches!(bad_heading.check(), Err(BlockError::Text(_))));

        // Duplicate IDs fail BlockTree::check and BlockTree::from_bytes.
        let dup_tree = BlockTree {
            blocks: vec![
                leaf_block("same".to_owned(), "a".to_owned(), BlockKind::Paragraph),
                leaf_block("same".to_owned(), "b".to_owned(), BlockKind::Paragraph),
            ],
        };
        prop_assert_eq!(
            dup_tree.check().unwrap_err(),
            BlockError::DuplicateId("same".to_owned())
        );
        let dup_bytes = dup_tree.to_bytes().unwrap();
        prop_assert_eq!(
            BlockTree::from_bytes(&dup_bytes).unwrap_err(),
            BlockError::DuplicateId("same".to_owned())
        );

        // Depth MAX_BLOCK_DEPTH + 1 fails with TooDeep.
        let mut deep = leaf_block("d0".to_owned(), String::new(), BlockKind::Paragraph);
        for d in 1..=MAX_BLOCK_DEPTH {
            deep = Block {
                id: BlockId(format!("d{d}")),
                kind: BlockKind::ListItem,
                text: String::new(),
                children: vec![deep],
            };
        }
        let deep_tree = BlockTree { blocks: vec![deep] };
        prop_assert_eq!(deep_tree.check().unwrap_err(), BlockError::TooDeep);

        // Oversized wire payload refused before decoding.
        let huge = vec![0_u8; MAX_BLOCK_TREE_BYTES + 1];
        prop_assert!(matches!(BlockTree::from_bytes(&huge), Err(BlockError::Codec(_))));
    }

    #[test]
    fn tombstone_derive_retires_deleted_ids_and_blocks_reuse(
        prev_ids in prop::collection::btree_set(ascii_str(1, 10), 2..10),
        keep_count in 0_usize..5_usize,
    ) {
        let all_prev: Vec<String> = prev_ids.into_iter().collect();
        let kept_len = keep_count.min(all_prev.len());
        let kept = &all_prev[..kept_len];
        let deleted = &all_prev[kept_len..];

        let prev_tree = BlockTree {
            blocks: all_prev
                .iter()
                .map(|id| leaf_block(id.clone(), "old".to_owned(), BlockKind::Paragraph))
                .collect(),
        };
        let latest_tree = BlockTree {
            blocks: kept
                .iter()
                .map(|id| leaf_block(id.clone(), "new".to_owned(), BlockKind::Paragraph))
                .collect(),
        };

        let tombstones = TombstoneSet::derive(&[prev_tree], &latest_tree);
        prop_assert!(tombstones.check_tree(&latest_tree).is_ok());

        for id in deleted {
            let bid = BlockId(id.clone());
            prop_assert!(tombstones.contains(&bid));
            let reuse_tree = BlockTree {
                blocks: vec![leaf_block(id.clone(), "reused".to_owned(), BlockKind::Paragraph)],
            };
            prop_assert_eq!(
                tombstones.check_tree(&reuse_tree).unwrap_err(),
                BlockError::TombstonedId(id.clone())
            );
        }
        for id in kept {
            prop_assert!(!tombstones.contains(&BlockId(id.clone())));
        }
    }

    #[test]
    fn resolve_anchor_distinguishes_pinned_vs_unpinned_and_degrades_cleanly(
        note_seed in any::<u8>(),
        rev_seed in any::<u8>(),
        present_id in ascii_str(1, 12),
        missing_id in ascii_str(13, 20),
    ) {
        let note = Hash::from_bytes([note_seed; 32]);
        let rev = Hash::from_bytes([rev_seed; 32]);
        let pinned_tree = BlockTree {
            blocks: vec![leaf_block(present_id.clone(), "p".to_owned(), BlockKind::Paragraph)],
        };
        let empty_head = BlockTree { blocks: Vec::new() };

        // Pinned anchor resolves against pinned_tree even when absent from head.
        let pinned_anchor = BlockAnchor {
            note,
            revision: Some(rev),
            block: BlockId(present_id.clone()),
        };
        prop_assert_eq!(
            resolve_anchor(&pinned_anchor, Some(&pinned_tree), Some(&empty_head)),
            AnchorResolution::Block {
                block: BlockId(present_id.clone()),
                pinned: true,
            }
        );

        // Unpinned anchor resolves against head only and degrades when missing from head.
        let unpinned_anchor = BlockAnchor {
            note,
            revision: None,
            block: BlockId(present_id),
        };
        prop_assert_eq!(
            resolve_anchor(&unpinned_anchor, Some(&pinned_tree), Some(&empty_head)),
            AnchorResolution::DegradedToNote { unresolved: true }
        );

        // Missing block always degrades.
        let missing_anchor = BlockAnchor {
            note,
            revision: Some(rev),
            block: BlockId(missing_id),
        };
        prop_assert_eq!(
            resolve_anchor(&missing_anchor, Some(&pinned_tree), Some(&pinned_tree)),
            AnchorResolution::DegradedToNote { unresolved: true }
        );
    }

    #[test]
    fn block_move_requires_distinct_notes_and_distinct_block_ids(
        note_a in 1_u8..120_u8,
        note_b in 121_u8..250_u8,
        id_a in ascii_str(1, 10),
        id_b in ascii_str(11, 20),
    ) {
        let rev = Hash::from_bytes([99; 32]);
        let valid = BlockMove {
            from_note: Hash::from_bytes([note_a; 32]),
            from_block: BlockId(id_a.clone()),
            to_note: Hash::from_bytes([note_b; 32]),
            to_block: BlockId(id_b.clone()),
            revision: rev,
        };
        prop_assert!(valid.check().is_ok());

        let same_note = BlockMove {
            to_note: valid.from_note,
            ..valid.clone()
        };
        prop_assert!(matches!(same_note.check(), Err(BlockError::Anchor(_))));

        let same_block = BlockMove {
            to_block: BlockId(id_a),
            ..valid
        };
        prop_assert!(matches!(same_block.check(), Err(BlockError::Anchor(_))));
    }
}
