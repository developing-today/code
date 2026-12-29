//! Property-based tests for `id_store::note_blocks` (audit run 235326).

use id_store::note_blocks::{
    AnchorResolution, Block, BlockAnchor, BlockError, BlockId, BlockKind, BlockMove, BlockTree,
    MAX_BLOCK_DEPTH, MAX_BLOCK_ID_BYTES, MAX_BLOCK_TREE_BYTES, TombstoneSet, resolve_anchor,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn hash(byte: u8) -> Hash {
    Hash::from_bytes([byte; 32])
}

fn kind_strategy() -> impl Strategy<Value = BlockKind> {
    prop_oneof![
        Just(BlockKind::Paragraph),
        (1u8..=6u8).prop_map(|level| BlockKind::Heading { level }),
        Just(BlockKind::ListItem),
        any::<bool>().prop_map(|checked| BlockKind::ToDo { checked }),
        Just(BlockKind::Quote),
        proptest::option::of("[a-z]{1,8}").prop_map(|language| BlockKind::Code { language }),
        proptest::option::of("[a-z]+/[a-z]+")
            .prop_map(|media_type| BlockKind::AttachmentRef { media_type }),
        Just(BlockKind::Table),
        (1u8..=8u8, proptest::option::of(1u8..=8u8)).prop_map(|(n, rev)| {
            BlockKind::Transclusion {
                target_note: hash(n),
                pinned_revision: rev.map(hash),
                target_block: Some(BlockId(format!("tb-{n}"))),
            }
        }),
    ]
}

fn valid_tree_strategy() -> impl Strategy<Value = BlockTree> {
    prop::collection::vec((kind_strategy(), "[a-zA-Z0-9 .,_-]{0,40}"), 0..10).prop_map(|items| {
        let blocks = items
            .into_iter()
            .enumerate()
            .map(|(idx, (kind, text))| Block {
                id: BlockId(format!("blk-{idx}")),
                kind,
                text,
                children: Vec::new(),
            })
            .collect();
        BlockTree { blocks }
    })
}

proptest! {
    #[test]
    fn prop_block_tree_postcard_roundtrip_and_check_invariants(
        tree in valid_tree_strategy(),
    ) {
        prop_assert_eq!(tree.check(), Ok(()));

        let Ok(bytes) = tree.to_bytes() else {
            return Err(TestCaseError::fail("BlockTree::to_bytes failed"));
        };
        prop_assert!(bytes.len() <= MAX_BLOCK_TREE_BYTES);

        let Ok(decoded) = BlockTree::from_bytes(&bytes) else {
            return Err(TestCaseError::fail("BlockTree::from_bytes failed"));
        };
        prop_assert_eq!(&decoded, &tree);

        for id in decoded.all_ids() {
            let Some(found) = decoded.find_block(&id) else {
                return Err(TestCaseError::fail("find_block missed id from all_ids"));
            };
            prop_assert_eq!(&found.id, &id);
        }
        prop_assert!(decoded.find_block(&BlockId("missing-id".to_owned())).is_none());
    }

    #[test]
    fn prop_validation_rejects_bad_ids_headings_duplicates_and_oversized(
        bad_level in prop_oneof![Just(0u8), 7u8..=255u8],
        extra_len in 1usize..=32usize,
    ) {
        // Empty, overlong, and non-NFC block IDs.
        prop_assert!(matches!(BlockId(String::new()).check(), Err(BlockError::BlockId(_))));
        prop_assert!(matches!(
            BlockId("a".repeat(MAX_BLOCK_ID_BYTES + extra_len)).check(),
            Err(BlockError::BlockId(_))
        ));
        prop_assert!(matches!(
            BlockId("e\u{0301}".to_owned()).check(),
            Err(BlockError::BlockId(_))
        ), "expected Err");

        // Bad heading level.
        let bad_heading = Block {
            id: BlockId("h1".to_owned()),
            kind: BlockKind::Heading { level: bad_level },
            text: "heading".to_owned(),
            children: Vec::new(),
        };
        prop_assert!(matches!(bad_heading.check(), Err(BlockError::Text(_))));

        // Duplicate block IDs across parent/child.
        let dup_tree = BlockTree {
            blocks: vec![Block {
                id: BlockId("dup".to_owned()),
                kind: BlockKind::Paragraph,
                text: "outer".to_owned(),
                children: vec![Block {
                    id: BlockId("dup".to_owned()),
                    kind: BlockKind::Paragraph,
                    text: "inner".to_owned(),
                    children: Vec::new(),
                }],
            }],
        };
        prop_assert!(matches!(dup_tree.check(), Err(BlockError::DuplicateId(_))));

        // Depth exceeding MAX_BLOCK_DEPTH.
        let mut node = Block {
            id: BlockId("d-leaf".to_owned()),
            kind: BlockKind::Paragraph,
            text: String::new(),
            children: Vec::new(),
        };
        for d in 0..MAX_BLOCK_DEPTH {
            node = Block {
                id: BlockId(format!("d-{d}")),
                kind: BlockKind::ListItem,
                text: String::new(),
                children: vec![node],
            };
        }
        let too_deep = BlockTree { blocks: vec![node] };
        prop_assert_eq!(too_deep.check(), Err(BlockError::TooDeep));
    }

    #[test]
    fn prop_tombstone_derive_and_non_reuse_invariant(
        prev_ids in prop::collection::btree_set(1u8..=12u8, 0..8),
        latest_ids in prop::collection::btree_set(1u8..=12u8, 0..8),
    ) {
        let make_tree = |ids: &std::collections::BTreeSet<u8>| BlockTree {
            blocks: ids
                .iter()
                .map(|n| Block {
                    id: BlockId(format!("b-{n}")),
                    kind: BlockKind::Paragraph,
                    text: String::new(),
                    children: Vec::new(),
                })
                .collect(),
        };
        let prev_tree = make_tree(&prev_ids);
        let latest_tree = make_tree(&latest_ids);

        let tombstones = TombstoneSet::derive(&[prev_tree], &latest_tree);
        prop_assert_eq!(tombstones.check_tree(&latest_tree), Ok(()));

        for n in &prev_ids {
            let bid = BlockId(format!("b-{n}"));
            let should_retire = !latest_ids.contains(n);
            prop_assert_eq!(tombstones.contains(&bid), should_retire);
            if should_retire {
                let reused = BlockTree {
                    blocks: vec![Block {
                        id: bid,
                        kind: BlockKind::Paragraph,
                        text: String::new(),
                        children: Vec::new(),
                    }],
                };
                prop_assert!(matches!(
                    tombstones.check_tree(&reused),
                    Err(BlockError::TombstonedId(_))
                ));
            }
        }
    }

    #[test]
    fn prop_resolve_anchor_and_block_move_invariants(
        in_pinned in any::<bool>(),
        in_head in any::<bool>(),
        is_pinned_anchor in any::<bool>(),
        from_note in 1u8..=4u8,
        to_note in 1u8..=4u8,
        from_blk in 1u8..=4u8,
        to_blk in 1u8..=4u8,
    ) {
        let target_id = BlockId("target".to_owned());
        let tree_with = BlockTree {
            blocks: vec![Block {
                id: target_id.clone(),
                kind: BlockKind::Paragraph,
                text: "body".to_owned(),
                children: Vec::new(),
            }],
        };
        let tree_without = BlockTree::default();
        let pinned_tree = if in_pinned { &tree_with } else { &tree_without };
        let head_tree = if in_head { &tree_with } else { &tree_without };

        let anchor = BlockAnchor {
            note: hash(1),
            revision: is_pinned_anchor.then(|| hash(2)),
            block: target_id.clone(),
        };
        prop_assert_eq!(anchor.check(), Ok(()));

        let res = resolve_anchor(&anchor, Some(pinned_tree), Some(head_tree));
        if is_pinned_anchor {
            if in_pinned {
                prop_assert_eq!(
                    res,
                    AnchorResolution::Block {
                        block: target_id,
                        pinned: true,
                    }
                );
            } else {
                prop_assert_eq!(res, AnchorResolution::DegradedToNote { unresolved: true });
            }
        } else if in_head {
            prop_assert_eq!(
                res,
                AnchorResolution::Block {
                    block: target_id,
                    pinned: false,
                }
            );
        } else {
            prop_assert_eq!(res, AnchorResolution::DegradedToNote { unresolved: true });
        }

        let mv = BlockMove {
            from_note: hash(from_note),
            from_block: BlockId(format!("m-{from_blk}")),
            to_note: hash(to_note),
            to_block: BlockId(format!("m-{to_blk}")),
            revision: hash(99),
        };
        if from_note == to_note || from_blk == to_blk {
            prop_assert!(matches!(mv.check(), Err(BlockError::Anchor(_))));
        } else {
            prop_assert_eq!(mv.check(), Ok(()));
        }
    }
}
