//! Property-based tests for `id_store::note_blocks` (Pass 4 audit, run 164918).
//!
//! Refs #3814, Refs #5839, Refs #8218.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_store::note_blocks::{
    AnchorResolution, Block, BlockAnchor, BlockError, BlockId, BlockKind, BlockMove, BlockTree,
    MAX_BLOCK_DEPTH, MAX_BLOCK_ID_BYTES, TombstoneSet, resolve_anchor,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn arb_block_id_str() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_-]{1,24}"
}

fn arb_block_text() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9 .,!?_-]{0,64}"
}

fn arb_block_kind() -> impl Strategy<Value = BlockKind> {
    prop_oneof![
        Just(BlockKind::Paragraph),
        (1u8..=6u8).prop_map(|level| BlockKind::Heading { level }),
        Just(BlockKind::ListItem),
        any::<bool>().prop_map(|checked| BlockKind::ToDo { checked }),
        Just(BlockKind::Quote),
        proptest::option::of("[a-z]{1,12}").prop_map(|language| BlockKind::Code { language }),
        proptest::option::of("[a-z]{1,10}/[a-z]{1,10}")
            .prop_map(|media_type| BlockKind::AttachmentRef { media_type }),
        Just(BlockKind::Table),
    ]
}

fn arb_unique_tree() -> impl Strategy<Value = BlockTree> {
    prop::collection::btree_map(arb_block_id_str(), (arb_block_kind(), arb_block_text()), 1..8)
        .prop_map(|entries| {
            let mut blocks: Vec<Block> = Vec::new();
            for (idx, (id_str, (kind, text))) in entries.into_iter().enumerate() {
                let block = Block {
                    id: BlockId(id_str),
                    kind,
                    text,
                    children: Vec::new(),
                };
                // Nest every third block under the first block to exercise tree traversal
                if idx > 0 && idx % 3 == 0 && !blocks.is_empty() {
                    blocks[0].children.push(block);
                } else {
                    blocks.push(block);
                }
            }
            BlockTree { blocks }
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_block_tree_postcard_roundtrip_and_ids(tree in arb_unique_tree()) {
        prop_assert!(tree.check().is_ok());
        let encoded = tree.to_bytes().unwrap();
        let decoded = BlockTree::from_bytes(&encoded).unwrap();
        prop_assert_eq!(&decoded, &tree);

        let ids = decoded.all_ids();
        prop_assert!(!ids.is_empty());
        for id in &ids {
            let found = decoded.find_block(id);
            prop_assert!(found.is_some());
            prop_assert_eq!(&found.unwrap().id, id);
        }
    }

    #[test]
    fn prop_block_validation_boundaries(
        extra in 1usize..32,
        bad_level in prop_oneof![Just(0u8), 7u8..=255u8],
    ) {
        // Empty BlockId rejected
        prop_assert!(matches!(
            BlockId(String::new()).check(),
            Err(BlockError::BlockId(_))
        ));

        // Exact MAX_BLOCK_ID_BYTES accepted, overlong rejected
        let exact = BlockId("a".repeat(MAX_BLOCK_ID_BYTES));
        prop_assert!(exact.check().is_ok());
        let overlong = BlockId("a".repeat(MAX_BLOCK_ID_BYTES + extra));
        prop_assert!(matches!(overlong.check(), Err(BlockError::BlockId(_))));

        // NFD non-NFC BlockId and text rejected
        let nfd_id = BlockId("cafe\u{0301}".to_owned());
        prop_assert!(matches!(nfd_id.check(), Err(BlockError::BlockId(_))));

        let bad_text_block = Block {
            id: BlockId("b1".to_owned()),
            kind: BlockKind::Paragraph,
            text: "cafe\u{0301}".to_owned(),
            children: Vec::new(),
        };
        prop_assert!(matches!(bad_text_block.check(), Err(BlockError::Text(_))));

        // Invalid heading level rejected
        let bad_heading = Block {
            id: BlockId("h1".to_owned()),
            kind: BlockKind::Heading { level: bad_level },
            text: "Title".to_owned(),
            children: Vec::new(),
        };
        prop_assert!(matches!(bad_heading.check(), Err(BlockError::Text(_))));

        // Duplicate block ID in tree rejected
        let dup_tree = BlockTree {
            blocks: vec![
                Block {
                    id: BlockId("dup".to_owned()),
                    kind: BlockKind::Paragraph,
                    text: "a".to_owned(),
                    children: Vec::new(),
                },
                Block {
                    id: BlockId("dup".to_owned()),
                    kind: BlockKind::Paragraph,
                    text: "b".to_owned(),
                    children: Vec::new(),
                },
            ],
        };
        prop_assert_eq!(
            dup_tree.check(),
            Err(BlockError::DuplicateId("dup".to_owned()))
        );

        // Nesting depth > MAX_BLOCK_DEPTH rejected
        let mut deep = Block {
            id: BlockId(format!("d{MAX_BLOCK_DEPTH}")),
            kind: BlockKind::Paragraph,
            text: String::new(),
            children: Vec::new(),
        };
        for depth in (0..MAX_BLOCK_DEPTH).rev() {
            deep = Block {
                id: BlockId(format!("d{depth}")),
                kind: BlockKind::Paragraph,
                text: String::new(),
                children: vec![deep],
            };
        }
        let deep_tree = BlockTree { blocks: vec![deep] };
        prop_assert_eq!(deep_tree.check(), Err(BlockError::TooDeep));
    }

    #[test]
    fn prop_tombstone_set_derive_and_reuse_rejection(
        prev in arb_unique_tree(),
        latest in arb_unique_tree(),
    ) {
        let tombstones = TombstoneSet::derive(&[prev.clone()], &latest);
        let prev_ids: BTreeSet<BlockId> = prev.all_ids().into_iter().collect();
        let latest_ids: BTreeSet<BlockId> = latest.all_ids().into_iter().collect();
        let expected_retired: BTreeSet<BlockId> =
            prev_ids.difference(&latest_ids).cloned().collect();

        prop_assert_eq!(&tombstones.retired, &expected_retired);
        prop_assert!(tombstones.check_tree(&latest).is_ok());

        if let Some(retired_id) = expected_retired.iter().next() {
            prop_assert!(tombstones.contains(retired_id));
            let reuse_tree = BlockTree {
                blocks: vec![Block {
                    id: retired_id.clone(),
                    kind: BlockKind::Paragraph,
                    text: "reused".to_owned(),
                    children: Vec::new(),
                }],
            };
            prop_assert_eq!(
                tombstones.check_tree(&reuse_tree),
                Err(BlockError::TombstonedId(retired_id.to_string()))
            );
        }
    }

    #[test]
    fn prop_resolve_anchor_pinned_vs_unpinned(
        note_bytes in any::<[u8; 32]>(),
        rev_bytes in any::<[u8; 32]>(),
        pinned_tree in arb_unique_tree(),
        head_tree in arb_unique_tree(),
    ) {
        let note = Hash::from_bytes(note_bytes);
        let rev = Hash::from_bytes(rev_bytes);
        let pinned_id = pinned_tree.all_ids()[0].clone();
        let head_id = head_tree.all_ids()[0].clone();

        let pinned_anchor = BlockAnchor {
            note,
            revision: Some(rev),
            block: pinned_id.clone(),
        };
        prop_assert!(pinned_anchor.check().is_ok());
        prop_assert_eq!(
            resolve_anchor(&pinned_anchor, Some(&pinned_tree), Some(&head_tree)),
            AnchorResolution::Block {
                block: pinned_id,
                pinned: true,
            }
        );
        prop_assert_eq!(
            resolve_anchor(&pinned_anchor, None, Some(&head_tree)),
            AnchorResolution::DegradedToNote { unresolved: true }
        );

        let unpinned_anchor = BlockAnchor {
            note,
            revision: None,
            block: head_id.clone(),
        };
        prop_assert_eq!(
            resolve_anchor(&unpinned_anchor, Some(&pinned_tree), Some(&head_tree)),
            AnchorResolution::Block {
                block: head_id,
                pinned: false,
            }
        );
        prop_assert_eq!(
            resolve_anchor(&unpinned_anchor, Some(&pinned_tree), None),
            AnchorResolution::DegradedToNote { unresolved: true }
        );
    }

    #[test]
    fn prop_block_move_invariants(
        from_note_b in any::<[u8; 32]>(),
        to_note_b in any::<[u8; 32]>(),
        rev_b in any::<[u8; 32]>(),
        from_id in arb_block_id_str(),
        to_id in arb_block_id_str(),
    ) {
        let from_note = Hash::from_bytes(from_note_b);
        let to_note = Hash::from_bytes(to_note_b);
        let revision = Hash::from_bytes(rev_b);

        let mv = BlockMove {
            from_note,
            from_block: BlockId(from_id.clone()),
            to_note,
            to_block: BlockId(to_id.clone()),
            revision,
        };
        if from_note == to_note || from_id == to_id {
            prop_assert!(matches!(mv.check(), Err(BlockError::Anchor(_))));
        } else {
            prop_assert!(mv.check().is_ok());
        }
    }
}
