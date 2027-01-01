//! Pass 5 property-based audit suite for `id_store::note_blocks` (run `044607`).
//!
//! Run telemetry:
//! - Active runtime model: Gemini (executing runtime only exposes the generic name `Gemini`)
//! - UTC timestamp: 2026-12-31T04:46:07Z
//! - Local timestamp: 2026-12-30T22:46:07-06:00 (America/Chicago)
//! - Selection seed: `Gemini|2026-12-31T04:46:07Z|2026-12-30T22:46:07-06:00`
//! - Refs: #8218

use id_store::note_blocks::{
    AnchorResolution, BLOCK_CONTENT_MEDIA_TYPE, Block, BlockAnchor, BlockError, BlockId, BlockKind,
    BlockMove, BlockTree, MAX_BLOCK_DEPTH, MAX_BLOCK_ID_BYTES, TombstoneSet, resolve_anchor,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn err_case(err: impl std::fmt::Debug) -> TestCaseError {
    TestCaseError::fail(format!("unexpected error: {err:?}"))
}

fn leaf_block(id: &str, kind: BlockKind, text: String) -> Block {
    Block {
        id: BlockId(id.to_owned()),
        kind,
        text,
        children: Vec::new(),
    }
}

fn kind_strategy() -> impl Strategy<Value = BlockKind> {
    prop_oneof![
        Just(BlockKind::Paragraph),
        (1u8..=6).prop_map(|level| BlockKind::Heading { level }),
        Just(BlockKind::ListItem),
        any::<bool>().prop_map(|checked| BlockKind::ToDo { checked }),
        Just(BlockKind::Quote),
        prop::option::of("[a-z]{1,8}").prop_map(|language| BlockKind::Code { language }),
        prop::option::of("[a-z]{1,8}/[a-z]{1,8}")
            .prop_map(|media_type| BlockKind::AttachmentRef { media_type }),
        Just(BlockKind::Table),
        (
            any::<[u8; 32]>(),
            prop::option::of(any::<[u8; 32]>()),
            prop::option::of("[a-z0-9]{1,8}")
        )
            .prop_map(|(n, r, b)| BlockKind::Transclusion {
                target_note: Hash::from_bytes(n),
                pinned_revision: r.map(Hash::from_bytes),
                target_block: b.map(BlockId),
            }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_block_tree_postcard_roundtrip_and_document_order_lookup(
        k0 in kind_strategy(),
        k1 in kind_strategy(),
        k2 in kind_strategy(),
        t0 in "[a-zA-Z0-9 ]{0,40}",
        t1 in "[a-zA-Z0-9 ]{0,40}",
        t2 in "[a-zA-Z0-9 ]{0,40}",
    ) {
        prop_assert_eq!(BLOCK_CONTENT_MEDIA_TYPE, "application/vnd.id.note-blocks+postcard");

        let child = leaf_block("b-child", k1, t1);
        let mut root_a = leaf_block("b-root-a", k0, t0);
        root_a.children.push(child);
        let root_b = leaf_block("b-root-b", k2, t2);
        let tree = BlockTree {
            blocks: vec![root_a, root_b],
        };

        tree.check().map_err(err_case)?;
        let expected_ids = vec![
            BlockId("b-root-a".to_owned()),
            BlockId("b-child".to_owned()),
            BlockId("b-root-b".to_owned()),
        ];
        prop_assert_eq!(tree.all_ids(), expected_ids);
        prop_assert!(tree.find_block(&BlockId("b-child".to_owned())).is_some());
        prop_assert!(tree.find_block(&BlockId("b-missing".to_owned())).is_none());

        let bytes = tree.to_bytes().map_err(err_case)?;
        let decoded = BlockTree::from_bytes(&bytes).map_err(err_case)?;
        prop_assert_eq!(decoded, tree);
    }

    #[test]
    fn prop_block_id_text_heading_depth_and_duplicate_bounds(
        extra_id in 1usize..=16,
        bad_heading in prop_oneof![Just(0u8), 7u8..=255],
    ) {
        // Empty and overlong block IDs fail; exact MAX_BLOCK_ID_BYTES passes.
        prop_assert!(matches!(BlockId(String::new()).check(), Err(BlockError::BlockId(_))));
        let exact_id = BlockId("a".repeat(MAX_BLOCK_ID_BYTES));
        exact_id.check().map_err(err_case)?;
        let overlong_id = BlockId("a".repeat(MAX_BLOCK_ID_BYTES + extra_id));
        prop_assert!(matches!(overlong_id.check(), Err(BlockError::BlockId(_))));

        // Decomposed NFD string fails NFC check on both ID and text.
        let nfd = "e\u{0301}".to_owned();
        prop_assert!(matches!(BlockId(nfd.clone()).check(), Err(BlockError::BlockId(_))));
        let nfd_block = leaf_block("valid-id", BlockKind::Paragraph, nfd);
        prop_assert!(matches!(nfd_block.check(), Err(BlockError::Text(_))));

        // Heading level outside 1..=6 fails both Block::check and from_bytes validation.
        let bad_h = leaf_block("h-bad", BlockKind::Heading { level: bad_heading }, "title".to_owned());
        prop_assert!(matches!(bad_h.check(), Err(BlockError::Text(_))));
        let bad_tree = BlockTree { blocks: vec![bad_h] };
        let encoded_bad = bad_tree.to_bytes().map_err(err_case)?;
        prop_assert!(matches!(BlockTree::from_bytes(&encoded_bad), Err(BlockError::Text(_))));

        // Duplicate IDs across parent/child fail with DuplicateId.
        let dup_tree = BlockTree {
            blocks: vec![Block {
                id: BlockId("dup".to_owned()),
                kind: BlockKind::Paragraph,
                text: String::new(),
                children: vec![leaf_block("dup", BlockKind::ListItem, String::new())],
            }],
        };
        prop_assert!(matches!(dup_tree.check(), Err(BlockError::DuplicateId(_))));

        // Exact MAX_BLOCK_DEPTH passes; MAX_BLOCK_DEPTH + 1 fails with TooDeep.
        let mut exact_deep = leaf_block("d-64", BlockKind::Paragraph, String::new());
        for d in (1..MAX_BLOCK_DEPTH).rev() {
            exact_deep = Block {
                id: BlockId(format!("d-{d}")),
                kind: BlockKind::Paragraph,
                text: String::new(),
                children: vec![exact_deep],
            };
        }
        let ok_deep_tree = BlockTree { blocks: vec![exact_deep.clone()] };
        ok_deep_tree.check().map_err(err_case)?;

        let too_deep_tree = BlockTree {
            blocks: vec![Block {
                id: BlockId("d-0".to_owned()),
                kind: BlockKind::Paragraph,
                text: String::new(),
                children: vec![exact_deep],
            }],
        };
        prop_assert_eq!(too_deep_tree.check(), Err(BlockError::TooDeep));
    }

    #[test]
    fn prop_tombstone_set_derivation_non_reuse_and_retire_idempotence(
        kept in "[a-z]{2,6}",
        removed_a in "[a-z]{2,6}",
        removed_b in "[a-z]{2,6}",
    ) {
        prop_assume!(kept != removed_a && kept != removed_b && removed_a != removed_b);

        let rev1 = BlockTree {
            blocks: vec![
                leaf_block(&kept, BlockKind::Paragraph, "k".to_owned()),
                leaf_block(&removed_a, BlockKind::Paragraph, "a".to_owned()),
            ],
        };
        let rev2 = BlockTree {
            blocks: vec![
                leaf_block(&kept, BlockKind::Paragraph, "k2".to_owned()),
                leaf_block(&removed_b, BlockKind::Paragraph, "b".to_owned()),
            ],
        };
        let latest = BlockTree {
            blocks: vec![leaf_block(&kept, BlockKind::Paragraph, "k3".to_owned())],
        };

        let mut tombs = TombstoneSet::derive(&[rev1, rev2], &latest);
        prop_assert!(!tombs.contains(&BlockId(kept.clone())));
        prop_assert!(tombs.contains(&BlockId(removed_a.clone())));
        prop_assert!(tombs.contains(&BlockId(removed_b.clone())));
        tombs.check_tree(&latest).map_err(err_case)?;

        // Reusing a tombstoned ID is rejected.
        let reusing = BlockTree {
            blocks: vec![leaf_block(&removed_a, BlockKind::Paragraph, "reused".to_owned())],
        };
        prop_assert!(matches!(tombs.check_tree(&reusing), Err(BlockError::TombstonedId(_))));

        // Retiring an already-retired ID is idempotent.
        let before = tombs.clone();
        tombs.retire(BlockId(removed_a));
        prop_assert_eq!(tombs, before);
    }

    #[test]
    fn prop_anchor_resolution_pinned_vs_unpinned_and_block_move_invariants(
        note_a in any::<[u8; 32]>(),
        note_b in any::<[u8; 32]>(),
        rev_bytes in any::<[u8; 32]>(),
        block_a in "[a-z0-9]{2,8}",
        block_b in "[a-z0-9]{2,8}",
    ) {
        prop_assume!(note_a != note_b && block_a != block_b);
        let h_a = Hash::from_bytes(note_a);
        let h_b = Hash::from_bytes(note_b);
        let rev = Hash::from_bytes(rev_bytes);

        let pinned_tree = BlockTree {
            blocks: vec![leaf_block(&block_a, BlockKind::Paragraph, "old".to_owned())],
        };
        let head_tree = BlockTree {
            blocks: vec![leaf_block(&block_b, BlockKind::Paragraph, "new".to_owned())],
        };

        let pinned_anchor = BlockAnchor {
            note: h_a,
            revision: Some(rev),
            block: BlockId(block_a.clone()),
        };
        pinned_anchor.check().map_err(err_case)?;
        prop_assert_eq!(
            resolve_anchor(&pinned_anchor, Some(&pinned_tree), Some(&head_tree)),
            AnchorResolution::Block {
                block: BlockId(block_a.clone()),
                pinned: true,
            }
        );
        // Pinned anchor never falls back to head_tree when pinned_tree is None.
        prop_assert_eq!(
            resolve_anchor(&pinned_anchor, None, Some(&pinned_tree)),
            AnchorResolution::DegradedToNote { unresolved: true }
        );

        let unpinned_anchor = BlockAnchor {
            note: h_a,
            revision: None,
            block: BlockId(block_b.clone()),
        };
        prop_assert_eq!(
            resolve_anchor(&unpinned_anchor, Some(&pinned_tree), Some(&head_tree)),
            AnchorResolution::Block {
                block: BlockId(block_b.clone()),
                pinned: false,
            }
        );
        prop_assert_eq!(
            resolve_anchor(&unpinned_anchor, Some(&head_tree), Some(&pinned_tree)),
            AnchorResolution::DegradedToNote { unresolved: true }
        );

        // BlockMove requires distinct notes AND distinct block IDs.
        let valid_move = BlockMove {
            from_note: h_a,
            from_block: BlockId(block_a.clone()),
            to_note: h_b,
            to_block: BlockId(block_b.clone()),
            revision: rev,
        };
        valid_move.check().map_err(err_case)?;

        let same_note = BlockMove {
            from_note: h_a,
            from_block: BlockId(block_a.clone()),
            to_note: h_a,
            to_block: BlockId(block_b),
            revision: rev,
        };
        prop_assert!(matches!(same_note.check(), Err(BlockError::Anchor(_))));

        let same_block = BlockMove {
            from_note: h_a,
            from_block: BlockId(block_a.clone()),
            to_note: h_b,
            to_block: BlockId(block_a),
            revision: rev,
        };
        prop_assert!(matches!(same_block.check(), Err(BlockError::Anchor(_))));
    }
}
