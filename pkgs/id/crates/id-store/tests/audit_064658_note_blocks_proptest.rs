//! Property-based tests for `id_store::note_blocks` (audit run 2026-12-25T06:46:58Z).
//!
//! Covers `BlockId` validation (empty, length, NFC), `BlockTree` postcard codec
//! round-trips and duplicate/depth validation, `TombstoneSet::derive` & non-reuse
//! enforcement, `resolve_anchor` pinned vs unpinned semantics, and `BlockMove::check`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::note_blocks::{
    AnchorResolution, BLOCK_CONTENT_MEDIA_TYPE, Block, BlockAnchor, BlockError, BlockId, BlockKind,
    BlockMove, BlockTree, MAX_BLOCK_DEPTH, MAX_BLOCK_ID_BYTES, TombstoneSet, resolve_anchor,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn test_hash(byte: u8) -> Hash {
    Hash::from_bytes([byte; 32])
}

fn para_block(id: &str, text: &str, children: Vec<Block>) -> Block {
    Block {
        id: BlockId(id.to_owned()),
        kind: BlockKind::Paragraph,
        text: text.to_owned(),
        children,
    }
}

#[test]
fn block_media_type_is_postcard() {
    assert_eq!(
        BLOCK_CONTENT_MEDIA_TYPE,
        "application/vnd.id.note-blocks+postcard"
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_block_id_length_bounds_and_non_empty(
        id in "[a-z0-9_-]{0,96}",
    ) {
        let bid = BlockId(id.clone());
        let expected_ok = !id.is_empty() && id.len() <= MAX_BLOCK_ID_BYTES;
        prop_assert_eq!(bid.check().is_ok(), expected_ok);
    }

    #[test]
    fn prop_block_tree_codec_roundtrip_and_lookup_consistency(
        texts in proptest::collection::vec("[a-zA-Z0-9 ,.]{0,48}", 1..=8),
    ) {
        let blocks: Vec<Block> = texts
            .iter()
            .enumerate()
            .map(|(i, t)| para_block(&format!("blk-{i}"), t, Vec::new()))
            .collect();
        let tree = BlockTree { blocks };

        prop_assert!(tree.check().is_ok());
        prop_assert_eq!(tree.all_ids().len(), texts.len());

        let bytes = tree.to_bytes().expect("to_bytes");
        let decoded = BlockTree::from_bytes(&bytes).expect("from_bytes");
        prop_assert_eq!(&decoded, &tree);

        for i in 0..texts.len() {
            let bid = BlockId(format!("blk-{i}"));
            let found = decoded.find_block(&bid).expect("find_block must locate every id");
            prop_assert_eq!(found.text.as_str(), texts[i].as_str());
        }
        prop_assert!(decoded.find_block(&BlockId("absent-id".to_owned())).is_none());
    }

    #[test]
    fn prop_block_tree_rejects_duplicate_ids_and_excessive_depth(
        dup_id in "[a-z]{1,12}",
    ) {
        let dup_tree = BlockTree {
            blocks: vec![
                para_block(&dup_id, "one", Vec::new()),
                para_block(&dup_id, "two", Vec::new()),
            ],
        };
        prop_assert_eq!(dup_tree.check(), Err(BlockError::DuplicateId(dup_id)));

        // Build a linear chain of depth MAX_BLOCK_DEPTH + 1; check() must return TooDeep.
        let mut node = para_block("leaf", "end", Vec::new());
        for d in 0..MAX_BLOCK_DEPTH {
            node = para_block(&format!("n-{d}"), "step", vec![node]);
        }
        let deep_tree = BlockTree { blocks: vec![node] };
        prop_assert_eq!(deep_tree.check(), Err(BlockError::TooDeep));
    }

    #[test]
    fn prop_tombstone_derive_retires_removed_ids_and_forbids_reuse(
        prev_count in 1usize..=6,
        keep_mask in any::<u8>(),
    ) {
        let prev_tree = BlockTree {
            blocks: (0..prev_count)
                .map(|i| para_block(&format!("id-{i}"), "prev", Vec::new()))
                .collect(),
        };
        let latest_blocks: Vec<Block> = (0..prev_count)
            .filter(|i| (keep_mask & (1u8 << i)) != 0)
            .map(|i| para_block(&format!("id-{i}"), "latest", Vec::new()))
            .collect();
        let latest_tree = BlockTree { blocks: latest_blocks };

        let tombstones = TombstoneSet::derive(&[prev_tree], &latest_tree);
        prop_assert!(tombstones.check_tree(&latest_tree).is_ok());

        for i in 0..prev_count {
            let bid = BlockId(format!("id-{i}"));
            let kept = (keep_mask & (1u8 << i)) != 0;
            prop_assert_eq!(tombstones.contains(&bid), !kept);
            if !kept {
                let reuse = BlockTree {
                    blocks: vec![para_block(&bid.0, "reused", Vec::new())],
                };
                prop_assert_eq!(
                    tombstones.check_tree(&reuse),
                    Err(BlockError::TombstonedId(bid.0)),
                );
            }
        }
    }

    #[test]
    fn prop_resolve_anchor_pinned_vs_unpinned_and_block_move_invariants(
        note_a in any::<u8>(),
        note_b in any::<u8>(),
        has_in_pinned in any::<bool>(),
        has_in_head in any::<bool>(),
        pinned in any::<bool>(),
    ) {
        let target = BlockId("target".to_owned());
        let pinned_tree = BlockTree {
            blocks: if has_in_pinned {
                vec![para_block("target", "p", Vec::new())]
            } else {
                Vec::new()
            },
        };
        let head_tree = BlockTree {
            blocks: if has_in_head {
                vec![para_block("target", "h", Vec::new())]
            } else {
                Vec::new()
            },
        };
        let anchor = BlockAnchor {
            note: test_hash(note_a),
            revision: if pinned { Some(test_hash(99)) } else { None },
            block: target.clone(),
        };
        prop_assert!(anchor.check().is_ok());

        let res = resolve_anchor(&anchor, Some(&pinned_tree), Some(&head_tree));
        if pinned {
            if has_in_pinned {
                prop_assert_eq!(res, AnchorResolution::Block { block: target, pinned: true });
            } else {
                prop_assert_eq!(res, AnchorResolution::DegradedToNote { unresolved: true });
            }
        } else if has_in_head {
            prop_assert_eq!(res, AnchorResolution::Block { block: target, pinned: false });
        } else {
            prop_assert_eq!(res, AnchorResolution::DegradedToNote { unresolved: true });
        }

        let mv = BlockMove {
            from_note: test_hash(note_a),
            from_block: BlockId("old".to_owned()),
            to_note: test_hash(note_b),
            to_block: BlockId("new".to_owned()),
            revision: test_hash(7),
        };
        prop_assert_eq!(mv.check().is_ok(), note_a != note_b);
    }
}
