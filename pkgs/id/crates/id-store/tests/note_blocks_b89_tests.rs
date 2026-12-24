#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_store::note_blocks::{
    AnchorResolution, BLOCK_CONTENT_MEDIA_TYPE, Block, BlockAnchor, BlockError, BlockId, BlockKind,
    BlockMove, BlockTree, TombstoneSet, resolve_anchor,
};
use p2panda_core::Hash;

fn paragraph(id: &str, text: &str, children: Vec<Block>) -> Block {
    Block {
        id: BlockId(id.to_owned()),
        kind: BlockKind::Paragraph,
        text: text.to_owned(),
        children,
    }
}

#[test]
fn block_tree_validates_roundtrips_and_rejects_duplicate_ids() {
    assert_eq!(
        BLOCK_CONTENT_MEDIA_TYPE,
        "application/vnd.id.note-blocks+postcard"
    );
    let tree = BlockTree {
        blocks: vec![paragraph(
            "b1",
            "root",
            vec![paragraph("b2", "child", vec![])],
        )],
    };
    tree.check().unwrap();
    assert_eq!(tree.all_ids().len(), 2);
    assert!(tree.find_block(&BlockId("b2".to_owned())).is_some());

    let bytes = tree.to_bytes().unwrap();
    let decoded = BlockTree::from_bytes(&bytes).unwrap();
    assert_eq!(decoded, tree);

    let dup = BlockTree {
        blocks: vec![
            paragraph("b1", "one", vec![]),
            paragraph("b1", "two", vec![]),
        ],
    };
    assert!(matches!(dup.check(), Err(BlockError::DuplicateId(_))));
}

#[test]
fn tombstone_set_derives_removed_ids_and_blocks_reuse() {
    let old = BlockTree {
        blocks: vec![
            paragraph("b1", "keep", vec![]),
            paragraph("b2", "drop", vec![]),
        ],
    };
    let latest = BlockTree {
        blocks: vec![paragraph("b1", "keep", vec![])],
    };
    let tombs = TombstoneSet::derive(&[old], &latest);
    assert!(tombs.contains(&BlockId("b2".to_owned())));
    assert!(!tombs.contains(&BlockId("b1".to_owned())));
    tombs.check_tree(&latest).unwrap();

    let reused = BlockTree {
        blocks: vec![paragraph("b2", "reused", vec![])],
    };
    assert!(matches!(
        tombs.check_tree(&reused),
        Err(BlockError::TombstonedId(_))
    ));
}

#[test]
fn resolve_anchor_and_block_move_validation() {
    let note = Hash::digest(b"note-1");
    let rev = Hash::digest(b"rev-1");
    let tree = BlockTree {
        blocks: vec![paragraph("b1", "hello", vec![])],
    };
    let anchor = BlockAnchor {
        note,
        revision: Some(rev),
        block: BlockId("b1".to_owned()),
    };
    anchor.check().unwrap();
    assert_eq!(
        resolve_anchor(&anchor, Some(&tree), Some(&tree)),
        AnchorResolution::Block {
            block: BlockId("b1".to_owned()),
            pinned: true,
        }
    );

    let missing = BlockAnchor {
        note,
        revision: None,
        block: BlockId("ghost".to_owned()),
    };
    assert!(matches!(
        resolve_anchor(&missing, None, Some(&tree)),
        AnchorResolution::DegradedToNote { .. }
    ));

    let mv = BlockMove {
        from_note: note,
        from_block: BlockId("b1".to_owned()),
        to_note: Hash::digest(b"note-2"),
        to_block: BlockId("b9".to_owned()),
        revision: rev,
    };
    mv.check().unwrap();
}
