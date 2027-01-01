//! Property-based tests for [`id_store::note_blocks`]:
//! Unicode NFC normalization enforcement across `BlockId`, `Block`,
//! `BlockAnchor`, and `BlockMove`; exact upper-bound acceptance at
//! `MAX_BLOCK_ID_BYTES`, `MAX_BLOCK_TEXT_BYTES`, and `MAX_BLOCK_DEPTH`;
//! nested round-trips for all `BlockKind` variants (`Quote`, `Code`,
//! `AttachmentRef`, `Table`, `Transclusion`); nested duplicate-ID detection
//! and multi-revision `TombstoneSet::derive`; deeply nested `resolve_anchor`
//! and missing-tree degradation; and fail-closed corrupt postcard decoding.
//!
//! Producer batch `id-store-audit-note-blocks-20261227-214706-v1`
//! (Refs #8218, #5839, #4405, #20785).

use std::fmt::Display;

use id_store::note_blocks::{
    AnchorResolution, BLOCK_CONTENT_MEDIA_TYPE, Block, BlockAnchor, BlockError, BlockId, BlockKind,
    BlockMove, BlockTree, MAX_BLOCK_DEPTH, MAX_BLOCK_ID_BYTES, MAX_BLOCK_TEXT_BYTES, TombstoneSet,
    resolve_anchor,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn fail_err<E: Display>(context: &str, err: E) -> TestCaseError {
    TestCaseError::fail(format!("{context}: {err}"))
}

fn leaf(id: String, kind: BlockKind, text: String) -> Block {
    Block {
        id: BlockId(id),
        kind,
        text,
        children: Vec::new(),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn nfc_normalization_enforcement_on_block_id_text_anchor_and_move(
        prefix in "[a-z]{1,8}",
        suffix in "[a-z]{1,8}",
        note_a in 1_u8..120_u8,
        note_b in 121_u8..250_u8,
    ) {
        // U+00E9 (NFC) vs 'e' + U+0301 (NFD).
        let nfc_id = format!("{prefix}\u{00E9}{suffix}");
        let nfd_id = format!("{prefix}e\u{0301}{suffix}");
        let nfc_text = format!("hello \u{00E9} {suffix}");
        let nfd_text = format!("hello e\u{0301} {suffix}");

        prop_assert!(BlockId(nfc_id.clone()).check().is_ok());
        prop_assert!(matches!(
            BlockId(nfd_id.clone()).check(),
            Err(BlockError::BlockId(_))
        ));

        // Non-NFC block text is rejected; NFC and empty text are accepted.
        let ok_block = leaf(nfc_id.clone(), BlockKind::Paragraph, nfc_text);
        prop_assert!(ok_block.check().is_ok());

        let empty_text_block = leaf(nfc_id.clone(), BlockKind::Paragraph, String::new());
        prop_assert!(empty_text_block.check().is_ok());

        let bad_text_block = leaf(nfc_id.clone(), BlockKind::Paragraph, nfd_text);
        prop_assert!(matches!(bad_text_block.check(), Err(BlockError::Text(_))));

        // BlockAnchor enforces NFC on its block ID.
        let good_anchor = BlockAnchor {
            note: Hash::from_bytes([note_a; 32]),
            revision: None,
            block: BlockId(nfc_id.clone()),
        };
        prop_assert!(good_anchor.check().is_ok());

        let bad_anchor = BlockAnchor {
            note: Hash::from_bytes([note_a; 32]),
            revision: None,
            block: BlockId(nfd_id.clone()),
        };
        prop_assert!(matches!(bad_anchor.check(), Err(BlockError::BlockId(_))));

        // BlockMove enforces NFC on both from_block and to_block.
        let bad_move_from = BlockMove {
            from_note: Hash::from_bytes([note_a; 32]),
            from_block: BlockId(nfd_id.clone()),
            to_note: Hash::from_bytes([note_b; 32]),
            to_block: BlockId(nfc_id.clone()),
            revision: Hash::from_bytes([7; 32]),
        };
        prop_assert!(matches!(
            bad_move_from.check(),
            Err(BlockError::BlockId(_))
        ));

        let bad_move_to = BlockMove {
            from_note: Hash::from_bytes([note_a; 32]),
            from_block: BlockId(nfc_id),
            to_note: Hash::from_bytes([note_b; 32]),
            to_block: BlockId(nfd_id),
            revision: Hash::from_bytes([7; 32]),
        };
        prop_assert!(matches!(bad_move_to.check(), Err(BlockError::BlockId(_))));
    }

    #[test]
    fn exact_boundary_lengths_and_max_depth_acceptance_and_roundtrip(
        id_char in prop::sample::select(vec!['a', 'b', 'k', 'z']),
        text_char in prop::sample::select(vec!['x', 'y', '0', '9']),
    ) {
        prop_assert_eq!(
            BLOCK_CONTENT_MEDIA_TYPE,
            "application/vnd.id.note-blocks+postcard"
        );

        // Exact MAX_BLOCK_ID_BYTES and MAX_BLOCK_TEXT_BYTES must pass and round-trip.
        let max_id = std::iter::repeat_n(id_char, MAX_BLOCK_ID_BYTES).collect::<String>();
        let max_text = std::iter::repeat_n(text_char, MAX_BLOCK_TEXT_BYTES).collect::<String>();
        let boundary_tree = BlockTree {
            blocks: vec![leaf(max_id.clone(), BlockKind::Paragraph, max_text)],
        };
        prop_assert!(boundary_tree.check().is_ok());
        let encoded = boundary_tree
            .to_bytes()
            .map_err(|err| fail_err("encode boundary_tree", err))?;
        let decoded = BlockTree::from_bytes(&encoded)
            .map_err(|err| fail_err("decode boundary_tree", err))?;
        prop_assert_eq!(decoded, boundary_tree);

        // Exact MAX_BLOCK_DEPTH nesting must pass and round-trip.
        let mut node = leaf("d64".to_owned(), BlockKind::Paragraph, "leaf".to_owned());
        for d in (1..MAX_BLOCK_DEPTH).rev() {
            node = Block {
                id: BlockId(format!("d{d}")),
                kind: BlockKind::ListItem,
                text: String::new(),
                children: vec![node],
            };
        }
        let exact_depth_tree = BlockTree { blocks: vec![node] };
        prop_assert!(exact_depth_tree.check().is_ok());
        prop_assert_eq!(exact_depth_tree.all_ids().len(), MAX_BLOCK_DEPTH);

        let depth_bytes = exact_depth_tree
            .to_bytes()
            .map_err(|err| fail_err("encode exact_depth_tree", err))?;
        let depth_decoded = BlockTree::from_bytes(&depth_bytes)
            .map_err(|err| fail_err("decode exact_depth_tree", err))?;
        prop_assert_eq!(depth_decoded, exact_depth_tree);
    }

    #[test]
    fn all_block_kind_variants_nested_roundtrip_and_document_order(
        lang in prop::option::of("[a-z]{2,8}"),
        media_type in prop::option::of("[a-z]{3,8}/[a-z]{3,8}"),
        target_note_seed in any::<u8>(),
        pinned_rev_seed in prop::option::of(any::<u8>()),
        target_block_name in prop::option::of("[a-z0-9]{1,8}"),
    ) {
        let transclusion = leaf(
            "b-trans".to_owned(),
            BlockKind::Transclusion {
                target_note: Hash::from_bytes([target_note_seed; 32]),
                pinned_revision: pinned_rev_seed.map(|b| Hash::from_bytes([b; 32])),
                target_block: target_block_name.map(BlockId),
            },
            String::new(),
        );
        let code = Block {
            id: BlockId("b-code".to_owned()),
            kind: BlockKind::Code { language: lang },
            text: "fn main() {}".to_owned(),
            children: vec![transclusion],
        };
        let quote = Block {
            id: BlockId("b-quote".to_owned()),
            kind: BlockKind::Quote,
            text: "quoted".to_owned(),
            children: vec![code],
        };
        let attachment = leaf(
            "b-att".to_owned(),
            BlockKind::AttachmentRef { media_type },
            "diagram".to_owned(),
        );
        let table = Block {
            id: BlockId("b-table".to_owned()),
            kind: BlockKind::Table,
            text: "col1 | col2".to_owned(),
            children: vec![attachment],
        };

        let tree = BlockTree {
            blocks: vec![quote, table],
        };
        prop_assert!(tree.check().is_ok());

        // Pre-order document traversal.
        let expected_order = vec![
            BlockId("b-quote".to_owned()),
            BlockId("b-code".to_owned()),
            BlockId("b-trans".to_owned()),
            BlockId("b-table".to_owned()),
            BlockId("b-att".to_owned()),
        ];
        prop_assert_eq!(tree.all_ids(), expected_order);
        prop_assert!(tree.find_block(&BlockId("b-trans".to_owned())).is_some());
        prop_assert!(tree.find_block(&BlockId("nonexistent".to_owned())).is_none());

        let bytes = tree
            .to_bytes()
            .map_err(|err| fail_err("encode rich tree", err))?;
        let decoded =
            BlockTree::from_bytes(&bytes).map_err(|err| fail_err("decode rich tree", err))?;
        prop_assert_eq!(decoded, tree);
    }

    #[test]
    fn nested_duplicate_id_detection_and_multi_revision_tombstone_derivation(
        dup_id in "[a-z]{2,8}",
        extra_id in "[0-9]{2,8}",
    ) {
        // Duplicate ID nested across parent and grandchild is rejected by check and from_bytes.
        let dup_tree = BlockTree {
            blocks: vec![Block {
                id: BlockId(dup_id.clone()),
                kind: BlockKind::Quote,
                text: "outer".to_owned(),
                children: vec![Block {
                    id: BlockId("middle".to_owned()),
                    kind: BlockKind::ListItem,
                    text: "mid".to_owned(),
                    children: vec![leaf(dup_id.clone(), BlockKind::Paragraph, "inner".to_owned())],
                }],
            }],
        };
        prop_assert_eq!(dup_tree.check(), Err(BlockError::DuplicateId(dup_id.clone())));
        let raw_bytes = dup_tree
            .to_bytes()
            .map_err(|err| fail_err("encode dup_tree", err))?;
        prop_assert_eq!(
            BlockTree::from_bytes(&raw_bytes),
            Err(BlockError::DuplicateId(dup_id.clone()))
        );

        // Multi-revision TombstoneSet::derive retires IDs absent from latest across all prior trees.
        let rev1 = BlockTree {
            blocks: vec![leaf("keep".to_owned(), BlockKind::Paragraph, "v1".to_owned())],
        };
        let rev2 = BlockTree {
            blocks: vec![Block {
                id: BlockId("keep".to_owned()),
                kind: BlockKind::Paragraph,
                text: "v2".to_owned(),
                children: vec![leaf(extra_id.clone(), BlockKind::Paragraph, "temp".to_owned())],
            }],
        };
        let latest = BlockTree {
            blocks: vec![leaf("keep".to_owned(), BlockKind::Paragraph, "v3".to_owned())],
        };

        let mut tombstones = TombstoneSet::derive(&[rev1, rev2], &latest);
        prop_assert!(tombstones.contains(&BlockId(extra_id.clone())));
        prop_assert!(!tombstones.contains(&BlockId("keep".to_owned())));
        prop_assert!(tombstones.check_tree(&latest).is_ok());

        // Retiring an already-retired ID is idempotent.
        let count_before = tombstones.retired.len();
        tombstones.retire(BlockId(extra_id.clone()));
        prop_assert_eq!(tombstones.retired.len(), count_before);

        // Reusing a retired ID in a nested child is rejected.
        let reuse_nested = BlockTree {
            blocks: vec![Block {
                id: BlockId("keep".to_owned()),
                kind: BlockKind::Paragraph,
                text: "v4".to_owned(),
                children: vec![leaf(extra_id.clone(), BlockKind::Paragraph, "back".to_owned())],
            }],
        };
        prop_assert_eq!(
            tombstones.check_tree(&reuse_nested),
            Err(BlockError::TombstonedId(extra_id))
        );
    }

    #[test]
    fn resolve_anchor_finds_deeply_nested_blocks_and_handles_missing_trees(
        note_seed in any::<u8>(),
        rev_seed in any::<u8>(),
        leaf_id in "[a-z]{3,10}",
    ) {
        let note = Hash::from_bytes([note_seed; 32]);
        let rev = Hash::from_bytes([rev_seed; 32]);
        let deep_tree = BlockTree {
            blocks: vec![Block {
                id: BlockId("root".to_owned()),
                kind: BlockKind::Heading { level: 1 },
                text: "h1".to_owned(),
                children: vec![Block {
                    id: BlockId("mid".to_owned()),
                    kind: BlockKind::Quote,
                    text: "q".to_owned(),
                    children: vec![leaf(leaf_id.clone(), BlockKind::Paragraph, "target".to_owned())],
                }],
            }],
        };

        let pinned_anchor = BlockAnchor {
            note,
            revision: Some(rev),
            block: BlockId(leaf_id.clone()),
        };
        let unpinned_anchor = BlockAnchor {
            note,
            revision: None,
            block: BlockId(leaf_id.clone()),
        };

        // Deeply nested resolution succeeds for pinned when pinned_tree has it.
        prop_assert_eq!(
            resolve_anchor(&pinned_anchor, Some(&deep_tree), None),
            AnchorResolution::Block {
                block: BlockId(leaf_id.clone()),
                pinned: true,
            }
        );

        // Pinned anchor must NOT fall back to head_tree when pinned_tree is None.
        prop_assert_eq!(
            resolve_anchor(&pinned_anchor, None, Some(&deep_tree)),
            AnchorResolution::DegradedToNote { unresolved: true }
        );

        // Unpinned anchor resolves against head_tree and ignores pinned_tree.
        prop_assert_eq!(
            resolve_anchor(&unpinned_anchor, None, Some(&deep_tree)),
            AnchorResolution::Block {
                block: BlockId(leaf_id),
                pinned: false,
            }
        );
        prop_assert_eq!(
            resolve_anchor(&unpinned_anchor, Some(&deep_tree), None),
            AnchorResolution::DegradedToNote { unresolved: true }
        );
    }

    #[test]
    fn corrupt_postcard_bytes_fail_closed_with_codec_error(
        garbage in prop::collection::vec(0x80_u8..=0xFF_u8, 1..64),
    ) {
        // High-bit-only bytes are invalid varint sequences in postcard and must fail cleanly.
        prop_assert!(matches!(
            BlockTree::from_bytes(&garbage),
            Err(BlockError::Codec(_))
        ));
    }
}
